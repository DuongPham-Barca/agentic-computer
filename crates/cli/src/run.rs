use std::{
    future::{self, Future},
    io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use agentic_browser_cdp::BrowserSession;
use agentic_core::{
    replay::{
        ApprovalDecision, ApprovalRequest, ReplayBrowser, ReplayError, ReplayInput, ReplayOptions,
        ReplayReport,
    },
    workflow::BoundWorkflow,
};
use agentic_engine::{
    audit::RunSession,
    journal::{DUPLICATE, Journal, Reservation},
};
use agentic_planner::TokenUsage;
use serde::Serialize;
use tokio::sync::oneshot;

pub(crate) struct Run(RunSession);

#[derive(Serialize)]
struct Output<'a> {
    run_id: &'a str,
    audit_path: &'a Path,
    #[serde(skip_serializing_if = "Option::is_none")]
    workflow_path: Option<&'a Path>,
    #[serde(flatten)]
    report: ReplayReport,
}

impl Run {
    pub(crate) fn open(path: Option<PathBuf>) -> io::Result<Self> {
        Ok(Self(RunSession::open(path)?))
    }

    pub(crate) fn inner_mut(&mut self) -> &mut RunSession {
        &mut self.0
    }

    pub(crate) fn event(&mut self, event: impl Serialize) -> io::Result<()> {
        self.0.event(event)
    }

    pub(crate) fn model_request(&mut self) -> io::Result<()> {
        self.0.model_request()
    }

    pub(crate) fn record_usage(&mut self, usage: TokenUsage) -> io::Result<()> {
        self.0.record_usage(usage)
    }

    pub(crate) fn stopped(&mut self, code: &'static str) -> io::Result<()> {
        self.0.stopped(code)
    }

    pub(crate) fn id(&self) -> &str {
        self.0.id()
    }

    pub(crate) fn model_calls(&self) -> u8 {
        self.0.model_calls()
    }

    pub(crate) async fn execute(
        &mut self,
        workflow: &BoundWorkflow,
        browser: &mut BrowserSession,
        options: ReplayOptions,
    ) -> Result<ReplayReport, ReplayError> {
        self.execute_with_approval(workflow, browser, options, console_approval, cancellation())
            .await
    }

    pub(crate) async fn execute_with_journal<'w>(
        &mut self,
        workflow: impl Into<ReplayInput<'w>>,
        browser: &mut impl ReplayBrowser,
        options: ReplayOptions,
        journal: &Journal,
    ) -> Result<ReplayReport, ReplayError> {
        let run_id = self.0.id().to_owned();
        let reserved: Mutex<Option<Reservation>> = Mutex::new(None);
        let run_id_ref = run_id.as_str();
        let reserved_ref = &reserved;
        let result = self
            .0
            .execute_with_approval(
                workflow,
                browser,
                options,
                |request| async move {
                    // Release any invalidated reservation from an earlier loop iteration.
                    if let Some(entry) = reserved_ref.lock().expect("journal mutex").take() {
                        journal.finish(entry, false)?;
                    }
                    if journal.contains(&request)? {
                        return Err(io::Error::other(DUPLICATE));
                    }
                    let decision = console_approval(request.clone()).await?;
                    if decision == ApprovalDecision::Approve {
                        let reservation =
                            journal.reserve(&request, run_id_ref).map_err(|error| {
                                if error.kind() == io::ErrorKind::AlreadyExists {
                                    io::Error::other(DUPLICATE)
                                } else {
                                    error
                                }
                            })?;
                        *reserved_ref.lock().expect("journal mutex") = Some(reservation);
                    }
                    Ok(decision)
                },
                cancellation(),
                || {
                    eprintln!("Biểu mẫu đã thay đổi. Hãy kiểm tra và duyệt lại.");
                },
            )
            .await;

        let unknown = matches!(result, Err(ReplayError::OutcomeUnknown));
        if let Some(entry) = reserved.lock().expect("journal mutex").take()
            && let Err(error) = journal.finish(entry, unknown)
        {
            eprintln!("Không cập nhật được sổ gửi: {error}");
        }
        result
    }

    pub(crate) async fn execute_with_approval<
        'w,
        A: Future<Output = io::Result<ApprovalDecision>>,
    >(
        &mut self,
        workflow: impl Into<ReplayInput<'w>>,
        browser: &mut impl ReplayBrowser,
        options: ReplayOptions,
        approve: impl FnMut(ApprovalRequest) -> A,
        cancel: impl Future<Output = ()>,
    ) -> Result<ReplayReport, ReplayError> {
        self.0
            .execute_with_approval(workflow, browser, options, approve, cancel, || {
                eprintln!("Biểu mẫu đã thay đổi. Hãy kiểm tra và duyệt lại.");
            })
            .await
    }

    pub(crate) fn print(
        &self,
        report: ReplayReport,
        workflow_path: Option<&Path>,
    ) -> serde_json::Result<()> {
        println!(
            "{}",
            serde_json::to_string_pretty(&Output {
                run_id: self.0.id(),
                audit_path: self.0.audit_path(),
                workflow_path,
                report,
            })?
        );
        Ok(())
    }
}

async fn console_approval(request: ApprovalRequest) -> io::Result<ApprovalDecision> {
    eprintln!("APPROVAL_REQUIRED {}", serde_json::to_string(&request)?);
    eprintln!("Nhập approve để gửi biểu mẫu này, hoặc nhấn Enter để từ chối.");

    // A detached reader lets a timed-out or cancelled CLI exit while stdin is idle.
    let (send, receive) = oneshot::channel();
    std::thread::Builder::new()
        .name("approval-input".to_owned())
        .spawn(move || {
            let mut line = String::new();
            let decision = io::stdin().read_line(&mut line).map(|_| {
                if line.trim() == "approve" {
                    ApprovalDecision::Approve
                } else {
                    ApprovalDecision::Reject
                }
            });
            let _ = send.send(decision);
        })?;
    receive.await.map_err(io::Error::other)?
}

pub(crate) async fn cancellation() {
    if tokio::signal::ctrl_c().await.is_err() {
        future::pending::<()>().await;
    }
}
