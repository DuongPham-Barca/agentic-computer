use std::{
    fs::{self, File, OpenOptions},
    future::Future,
    io::{self, Write},
    path::{Path, PathBuf},
    process,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use agentic_core::replay::{
    ApprovalDecision, ApprovalRequest, ReplayBrowser, ReplayError, ReplayEvent, ReplayInput,
    ReplayOptions, ReplayReport, replay,
};
use agentic_planner::TokenUsage;
use serde::Serialize;
use serde_json::json;
use tempfile::NamedTempFile;

use crate::{journal::Submission, library::DEFAULT_AUDITS_DIR, timestamp::now_rfc3339};

pub struct RunSession {
    id: String,
    audit_path: PathBuf,
    audit: File,
    started_at: Instant,
    model_calls: u8,
    usage: TokenUsage,
}

#[derive(Serialize)]
struct AuditLine<'a, T> {
    run_id: &'a str,
    timestamp: String,
    #[serde(flatten)]
    event: T,
}

impl RunSession {
    pub fn open(path: Option<PathBuf>) -> io::Result<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let id = format!("{}-{nanos}", process::id());
        let audit_path =
            path.unwrap_or_else(|| PathBuf::from(DEFAULT_AUDITS_DIR).join(format!("{id}.jsonl")));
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
            started_at: Instant::now(),
            model_calls: 0,
            usage: TokenUsage::default(),
        })
    }

    pub fn event(&mut self, event: impl Serialize) -> io::Result<()> {
        serde_json::to_writer(
            &mut self.audit,
            &AuditLine {
                run_id: &self.id,
                timestamp: now_rfc3339(),
                event,
            },
        )?;
        writeln!(self.audit)?;
        self.audit.flush()
    }

    pub fn model_request(&mut self) -> io::Result<()> {
        let calls = self.model_calls + 1;
        self.event(json!({ "state": "MODEL_REQUEST", "model_calls": calls }))?;
        self.model_calls = calls;
        Ok(())
    }

    pub fn record_usage(&mut self, usage: TokenUsage) -> io::Result<()> {
        self.usage.input_tokens = self.usage.input_tokens.saturating_add(usage.input_tokens);
        self.usage.output_tokens = self.usage.output_tokens.saturating_add(usage.output_tokens);
        self.event(json!({
            "state": "MODEL_USAGE",
            "input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
        }))
    }

    pub fn reconciled_journal(&mut self, submission: &Submission) -> io::Result<()> {
        self.event(json!({
            "state": "JOURNAL_RECONCILED",
            "submission_id": submission.id,
            "original_run_id": submission.run_id,
            "origin": submission.origin,
            "previous_status": submission.status,
        }))
    }

    pub fn stopped(&mut self, code: &'static str) -> io::Result<()> {
        self.event(json!({
            "state": "STOPPED",
            "code": code,
            "model_calls": self.model_calls,
            "input_tokens": self.usage.input_tokens,
            "output_tokens": self.usage.output_tokens,
            "duration_ms": self.elapsed_ms(),
        }))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn audit_path(&self) -> &Path {
        &self.audit_path
    }

    pub fn model_calls(&self) -> u8 {
        self.model_calls
    }

    pub fn usage(&self) -> TokenUsage {
        self.usage
    }

    pub fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub async fn execute_with_approval<'w, A>(
        &mut self,
        workflow: impl Into<ReplayInput<'w>>,
        browser: &mut impl ReplayBrowser,
        options: ReplayOptions,
        approve: impl FnMut(ApprovalRequest) -> A,
        cancel: impl Future<Output = ()>,
        mut on_invalidated: impl FnMut(),
    ) -> Result<ReplayReport, ReplayError>
    where
        A: Future<Output = io::Result<ApprovalDecision>>,
    {
        let model_calls = self.model_calls;
        let usage = self.usage;
        let started_at = self.started_at;
        let mut report = replay(workflow, browser, approve, options, cancel, |event| {
            let duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
            match event {
                ReplayEvent::ApprovalInvalidated => {
                    on_invalidated();
                    self.event(event)
                }
                ReplayEvent::Completed { receipt_id, .. } => self.event(json!({
                    "state": "COMPLETED",
                    "receipt_id": receipt_id,
                    "model_calls": model_calls,
                    "input_tokens": usage.input_tokens,
                    "output_tokens": usage.output_tokens,
                    "duration_ms": duration_ms,
                })),
                ReplayEvent::Stopped { code, .. } => self.event(json!({
                    "state": "STOPPED",
                    "code": code,
                    "model_calls": model_calls,
                    "input_tokens": usage.input_tokens,
                    "output_tokens": usage.output_tokens,
                    "duration_ms": duration_ms,
                })),
                other => self.event(other),
            }
        })
        .await?;
        report.model_calls = model_calls;
        report.llm_calls = model_calls;
        report.input_tokens = usage.input_tokens;
        report.output_tokens = usage.output_tokens;
        report.duration_ms = self.elapsed_ms();
        Ok(report)
    }
}

pub fn publish_workflow(
    output: WorkflowOutput,
    report: &ReplayReport,
    run: &mut RunSession,
) -> Result<PathBuf, String> {
    let path = output.publish().map_err(|error| {
        format!(
            "Receipt {} verified, but workflow could not be saved: {error}",
            report.receipt_id
        )
    })?;
    run.event(json!({ "state": "WORKFLOW_SAVED" }))
        .map_err(|error| error.to_string())?;
    Ok(path)
}

pub struct WorkflowOutput {
    path: PathBuf,
    staged: NamedTempFile,
}

impl WorkflowOutput {
    pub fn new(path: &Path, audit: Option<&Path>) -> io::Result<Self> {
        let path = normalized_output_path(path)?;
        if let Some(audit) = audit
            && normalized_output_path(audit)? == path
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "workflow and audit paths must differ",
            ));
        }
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "workflow file already exists",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let staged =
            NamedTempFile::new_in(path.parent().expect("absolute workflow path has a parent"))?;
        Ok(Self { path, staged })
    }

    pub fn stage(&mut self, workflow: &impl Serialize) -> io::Result<()> {
        serde_json::to_writer_pretty(&mut self.staged, workflow)?;
        writeln!(self.staged)?;
        self.staged.as_file().sync_all()
    }

    pub fn publish(self) -> io::Result<PathBuf> {
        self.staged
            .persist_noclobber(&self.path)
            .map_err(|error| error.error)?;
        Ok(self.path)
    }
}

fn normalized_output_path(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a file path is required"))?;
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    Ok(fs::canonicalize(parent)?.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::{Status, Submission};
    use serde_json::Value;

    #[test]
    fn audit_lines_include_rfc3339_timestamp_duration_and_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let audit_path = dir.path().join("run.jsonl");
        let mut session = RunSession::open(Some(audit_path.clone())).unwrap();
        session.model_request().unwrap();
        session
            .record_usage(TokenUsage {
                input_tokens: 150,
                output_tokens: 45,
            })
            .unwrap();
        session
            .reconciled_journal(&Submission {
                id: "a".repeat(64),
                run_id: "old-1".to_owned(),
                origin: "https://example.org".to_owned(),
                status: Status::OutcomeUnknown,
            })
            .unwrap();
        session.stopped("CANCELLED").unwrap();

        let text = fs::read_to_string(&audit_path).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 4);
        for line in &lines {
            let ts = line["timestamp"].as_str().unwrap();
            assert_eq!(ts.len(), 24);
            assert!(ts.ends_with('Z'));
        }
        assert_eq!(lines[1]["state"], "MODEL_USAGE");
        assert_eq!(lines[1]["input_tokens"], 150);
        assert_eq!(lines[1]["output_tokens"], 45);
        assert_eq!(lines[2]["state"], "JOURNAL_RECONCILED");
        assert_eq!(lines[3]["state"], "STOPPED");
        assert_eq!(lines[3]["input_tokens"], 150);
        assert_eq!(lines[3]["output_tokens"], 45);
        assert!(lines[3]["duration_ms"].is_u64());
    }
}
