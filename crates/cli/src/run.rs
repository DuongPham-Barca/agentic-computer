use std::{
    fs::{self, File, OpenOptions},
    future::{self, Future},
    io::{self, Write},
    path::{Path, PathBuf},
    process,
    time::{SystemTime, UNIX_EPOCH},
};

use agentic_browser_cdp::BrowserSession;
use agentic_core::{
    replay::{
        ApprovalDecision, ApprovalRequest, ReplayBrowser, ReplayEvent, ReplayInput, ReplayOptions,
        ReplayReport, replay,
    },
    workflow::BoundWorkflow,
};
use serde::Serialize;
use serde_json::json;
use tokio::sync::oneshot;

pub(crate) struct Run {
    id: String,
    audit_path: PathBuf,
    audit: File,
    model_calls: u8,
}

#[derive(Serialize)]
struct AuditLine<'a, T> {
    run_id: &'a str,
    #[serde(flatten)]
    event: T,
}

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
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let id = format!("{}-{nanos}", process::id());
        let audit_path =
            path.unwrap_or_else(|| PathBuf::from(".agentic/runs").join(format!("{id}.jsonl")));
        if let Some(parent) = audit_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        let audit = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&audit_path)?;
        Ok(Self {
            id,
            audit_path,
            audit,
            model_calls: 0,
        })
    }

    pub(crate) fn event(&mut self, event: impl Serialize) -> io::Result<()> {
        serde_json::to_writer(
            &mut self.audit,
            &AuditLine {
                run_id: &self.id,
                event,
            },
        )?;
        writeln!(self.audit)?;
        self.audit.flush()
    }

    pub(crate) fn model_request(&mut self) -> io::Result<()> {
        let calls = self.model_calls + 1;
        self.event(json!({ "state": "MODEL_REQUEST", "model_calls": calls }))?;
        self.model_calls = calls;
        Ok(())
    }

    pub(crate) fn stopped(&mut self, code: &'static str) -> io::Result<()> {
        self.event(ReplayEvent::Stopped {
            code,
            model_calls: self.model_calls,
        })
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn model_calls(&self) -> u8 {
        self.model_calls
    }

    pub(crate) async fn execute(
        &mut self,
        workflow: &BoundWorkflow,
        browser: &mut BrowserSession,
        options: ReplayOptions,
    ) -> Result<ReplayReport, agentic_core::replay::ReplayError> {
        self.execute_with_approval(workflow, browser, options, console_approval, cancellation())
            .await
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
    ) -> Result<ReplayReport, agentic_core::replay::ReplayError> {
        let model_calls = self.model_calls;
        let mut report = replay(workflow, browser, approve, options, cancel, |event| {
            let event = match event {
                ReplayEvent::ApprovalInvalidated => {
                    eprintln!("Biểu mẫu đã thay đổi. Hãy kiểm tra và duyệt lại.");
                    event
                }
                ReplayEvent::Completed { receipt_id, .. } => ReplayEvent::Completed {
                    receipt_id,
                    model_calls,
                },
                ReplayEvent::Stopped { code, .. } => ReplayEvent::Stopped { code, model_calls },
                other => other,
            };
            self.event(event)
        })
        .await?;
        report.model_calls = model_calls;
        report.llm_calls = model_calls;
        Ok(report)
    }

    pub(crate) fn print(
        &self,
        report: ReplayReport,
        workflow_path: Option<&Path>,
    ) -> serde_json::Result<()> {
        println!(
            "{}",
            serde_json::to_string_pretty(&Output {
                run_id: &self.id,
                audit_path: &self.audit_path,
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
