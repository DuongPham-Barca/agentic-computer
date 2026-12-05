use std::{error::Error, future::Future, io, time::Duration};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::time::{Instant, sleep, timeout, timeout_at};

use crate::workflow::BoundWorkflow;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ApprovalRequest {
    pub destination: String,
    pub request_id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<ApprovalField>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ApprovalField {
    pub name: String,
    pub label: String,
    pub value: String,
    pub hidden: bool,
}

#[derive(Debug, Deserialize)]
pub struct Receipt {
    pub receipt_id: String,
    pub request_id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub fields: Vec<ApprovalField>,
}

impl Receipt {
    fn matches(&self, approval: &ApprovalRequest) -> bool {
        let prefix = if approval.fields.is_empty() {
            "REQ-"
        } else {
            "WEB-"
        };
        self.receipt_id
            .strip_prefix(prefix)
            .and_then(|number| number.parse::<u128>().ok())
            .is_some_and(|number| number > 0)
            && self.request_id == approval.request_id
            && self.name == approval.name
            && self.description == approval.description
            && self.fields == approval.fields
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approve,
    Reject,
}

pub enum SubmitResult {
    Dispatched,
    Changed,
    ValidationRejected(Vec<String>),
}

pub trait ReplayBrowser {
    type Error: Error + Send + Sync + 'static;

    fn navigate_form(&mut self) -> impl Future<Output = Result<(), Self::Error>>;
    fn fill(&mut self, field: &str, value: &str) -> impl Future<Output = Result<(), Self::Error>>;
    fn prepare_submit(&mut self) -> impl Future<Output = Result<ApprovalRequest, Self::Error>>;
    fn submit(
        &mut self,
        approval: &ApprovalRequest,
    ) -> impl Future<Output = Result<SubmitResult, Self::Error>>;
    fn read_receipt(&mut self) -> impl Future<Output = Result<Option<Receipt>, Self::Error>>;
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReplayEvent<'a> {
    Started {
        workflow_id: &'a str,
        workflow_version: u32,
    },
    Navigated,
    Filled {
        field: &'a str,
    },
    WaitingApproval,
    ApprovalAccepted,
    ApprovalInvalidated,
    SubmissionStarted,
    SubmissionDispatched,
    SubmissionRejected,
    SubmissionUnconfirmed,
    Completed {
        receipt_id: &'a str,
        model_calls: u8,
    },
    Stopped {
        code: &'static str,
        model_calls: u8,
    },
}

pub struct ReplayOptions {
    pub approval_timeout: Duration,
    pub receipt_timeout: Duration,
}

impl Default for ReplayOptions {
    fn default() -> Self {
        Self {
            approval_timeout: Duration::from_secs(120),
            receipt_timeout: Duration::from_secs(10),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ReplayReport {
    pub status: &'static str,
    pub receipt_id: String,
    pub request_id: String,
    pub model_calls: u8,
    pub llm_calls: u8,
    pub vision_calls: u8,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Error)]
pub enum ReplayError {
    #[error("APPROVAL_REJECTED: submission declined")]
    Rejected,
    #[error("APPROVAL_TIMEOUT: approval expired")]
    ApprovalTimeout,
    #[error("APPROVAL_IO: {0}")]
    ApprovalIo(io::Error),
    #[error("CANCELLED: replay stopped before submission")]
    Cancelled,
    #[error("OUTCOME_UNKNOWN: submission may have happened but its receipt was not verified")]
    OutcomeUnknown,
    #[error("FORM_VALIDATION_REJECTED: website rejected the submitted data")]
    ValidationRejected { reasons: Vec<String> },
    #[error("BROWSER_ERROR at {step}: {source}")]
    Browser {
        step: &'static str,
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("AUDIT_IO: {0}")]
    Audit(#[from] io::Error),
}

impl ReplayError {
    fn code(&self) -> &'static str {
        match self {
            Self::Rejected => "APPROVAL_REJECTED",
            Self::ApprovalTimeout => "APPROVAL_TIMEOUT",
            Self::ApprovalIo(_) => "APPROVAL_IO",
            Self::Cancelled => "CANCELLED",
            Self::OutcomeUnknown => "OUTCOME_UNKNOWN",
            Self::ValidationRejected { .. } => "FORM_VALIDATION_REJECTED",
            Self::Browser { .. } => "BROWSER_ERROR",
            Self::Audit(_) => "AUDIT_IO",
        }
    }

    fn browser(step: &'static str, source: impl Error + Send + Sync + 'static) -> Self {
        Self::Browser {
            step,
            source: Box::new(source),
        }
    }
}

pub struct ReplayInput<'a> {
    pub id: &'a str,
    pub version: u32,
    pub fields: Vec<(&'a str, &'a str)>,
}

impl<'a> From<&'a BoundWorkflow> for ReplayInput<'a> {
    fn from(workflow: &'a BoundWorkflow) -> Self {
        Self {
            id: &workflow.id,
            version: workflow.version,
            fields: workflow
                .fields
                .iter()
                .map(|(field, value)| (field.id(), value.as_str()))
                .collect(),
        }
    }
}

pub async fn replay<'w, B, A>(
    workflow: impl Into<ReplayInput<'w>>,
    browser: &mut B,
    mut approve: impl FnMut(ApprovalRequest) -> A,
    options: ReplayOptions,
    cancel: impl Future<Output = ()>,
    mut emit: impl FnMut(ReplayEvent<'_>) -> io::Result<()>,
) -> Result<ReplayReport, ReplayError>
where
    B: ReplayBrowser,
    A: Future<Output = io::Result<ApprovalDecision>>,
{
    let started = Instant::now();
    let workflow = workflow.into();
    let mut submission_started = false;
    let mut run = ReplayRun {
        browser,
        emit: &mut emit,
        options,
        submission_started: &mut submission_started,
    };
    let result = tokio::select! {
        biased;
        () = cancel => Err(ReplayError::Cancelled),
        result = run.execute(&workflow, &mut approve) => result,
    };
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match result {
        Ok(receipt) => {
            emit(ReplayEvent::Completed {
                receipt_id: &receipt.receipt_id,
                model_calls: 0,
            })?;
            Ok(ReplayReport {
                status: "COMPLETED",
                receipt_id: receipt.receipt_id,
                request_id: receipt.request_id,
                model_calls: 0,
                llm_calls: 0,
                vision_calls: 0,
                input_tokens: 0,
                output_tokens: 0,
                duration_ms,
            })
        }
        Err(error) => {
            let error = if submission_started {
                ReplayError::OutcomeUnknown
            } else {
                error
            };
            let _ = emit(ReplayEvent::Stopped {
                code: error.code(),
                model_calls: 0,
            });
            Err(error)
        }
    }
}

struct ReplayRun<'a, B, E> {
    browser: &'a mut B,
    emit: &'a mut E,
    options: ReplayOptions,
    submission_started: &'a mut bool,
}

impl<B: ReplayBrowser, E: FnMut(ReplayEvent<'_>) -> io::Result<()>> ReplayRun<'_, B, E> {
    async fn execute<A>(
        &mut self,
        workflow: &ReplayInput<'_>,
        approve: &mut impl FnMut(ApprovalRequest) -> A,
    ) -> Result<Receipt, ReplayError>
    where
        A: Future<Output = io::Result<ApprovalDecision>>,
    {
        (self.emit)(ReplayEvent::Started {
            workflow_id: workflow.id,
            workflow_version: workflow.version,
        })?;
        self.browser
            .navigate_form()
            .await
            .map_err(|error| ReplayError::browser("navigate", error))?;
        (self.emit)(ReplayEvent::Navigated)?;

        for (field, value) in &workflow.fields {
            self.browser
                .fill(field, value)
                .await
                .map_err(|error| ReplayError::browser("fill", error))?;
            (self.emit)(ReplayEvent::Filled { field })?;
        }

        let deadline = Instant::now() + self.options.approval_timeout;
        let approval = loop {
            let approval = timeout_at(deadline, self.browser.prepare_submit())
                .await
                .map_err(|_| ReplayError::ApprovalTimeout)?
                .map_err(|error| ReplayError::browser("prepare_submit", error))?;
            (self.emit)(ReplayEvent::WaitingApproval)?;
            let decision = timeout_at(deadline, approve(approval.clone()))
                .await
                .map_err(|_| ReplayError::ApprovalTimeout)?
                .map_err(ReplayError::ApprovalIo)?;
            if decision == ApprovalDecision::Reject {
                return Err(ReplayError::Rejected);
            }
            (self.emit)(ReplayEvent::ApprovalAccepted)?;
            (self.emit)(ReplayEvent::SubmissionStarted)?;
            *self.submission_started = true;
            match self.browser.submit(&approval).await {
                Ok(SubmitResult::Changed) => {
                    *self.submission_started = false;
                    (self.emit)(ReplayEvent::ApprovalInvalidated)?;
                }
                Ok(SubmitResult::ValidationRejected(reasons)) => {
                    *self.submission_started = false;
                    (self.emit)(ReplayEvent::SubmissionRejected)?;
                    return Err(ReplayError::ValidationRejected { reasons });
                }
                Ok(SubmitResult::Dispatched) => {
                    (self.emit)(ReplayEvent::SubmissionDispatched)?;
                    break approval;
                }
                Err(_) => {
                    (self.emit)(ReplayEvent::SubmissionUnconfirmed)?;
                    break approval;
                }
            }
        };

        timeout(self.options.receipt_timeout, async {
            loop {
                if let Ok(Some(receipt)) = self.browser.read_receipt().await
                    && receipt.matches(&approval)
                {
                    return receipt;
                }
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .map_err(|_| ReplayError::OutcomeUnknown)
    }
}
