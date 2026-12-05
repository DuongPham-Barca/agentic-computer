mod planning;
mod release;

use std::{
    fs, future,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

use agentic_service_fixture::{Fixture, PayloadChange, Scenario, SubmissionLedger};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStderr, Command},
    task::JoinHandle,
    time::timeout,
};

const WORKFLOW: &str = include_str!("../../../examples/service-request.workflow.json");
const CLI: &str = env!("CARGO_BIN_EXE_agentic-computer");
const DEADLINE: Duration = Duration::from_secs(30);

#[tokio::test]
async fn replays_with_new_values_only_after_fresh_approval_and_verifies_both_receipts() {
    let fixture = RunningFixture::start(Scenario::Standard).await;
    let files = WorkflowFiles::new();
    let cases = [
        ("An", "Cần kiểm tra đơn A01"),
        ("Bình", "Cần kiểm tra đơn B02 < &\nGhi chú"),
        ("Chi", "Lượt bị từ chối"),
    ];
    let mut run_ids = Vec::new();

    for (index, (name, description)) in cases.into_iter().enumerate() {
        let mut run = files.start(&fixture, index, name, description);
        let preview = run.next_approval().await;
        assert_eq!(preview["destination"], format!("{}requests", fixture.url));
        assert_eq!(preview["name"], name);
        assert_eq!(preview["description"], description);
        assert_eq!(
            fixture.ledger.attempts(),
            index,
            "submit reached fixture before approval"
        );

        let approved = index < 2;
        run.decide(approved).await;
        let run = run.finish().await;
        assert_eq!(run.events("WAITING_APPROVAL"), 1);
        assert!(!run.audit_text.contains(name));
        assert!(!run.audit_text.contains(description.lines().next().unwrap()));

        if approved {
            let report = run.completed();
            assert_eq!(fixture.ledger.attempts(), index + 1);
            assert_submission(&fixture, index, &report, name, description);
            assert_eq!(preview["request_id"], report["request_id"]);
            assert_eq!(run.events("SUBMISSION_STARTED"), 1);
            let run_id = report["run_id"].as_str().unwrap().to_owned();
            assert!(run.audit.iter().all(|event| event["run_id"] == run_id));
            run_ids.push(run_id);
        } else {
            run.stopped("APPROVAL_REJECTED");
            assert_eq!(fixture.ledger.attempts(), 2);
            assert_eq!(fixture.ledger.submissions().len(), 2);
            assert_eq!(run.events("SUBMISSION_STARTED"), 0);
        }
    }

    assert_ne!(run_ids[0], run_ids[1]);
    let submissions = fixture.ledger.submissions();
    assert_ne!(submissions[0].request_id, submissions[1].request_id);
}

#[tokio::test]
async fn relocated_form_replays_with_zero_model_calls() {
    let fixture = RunningFixture::start(Scenario::RelocatedForm).await;
    let files = WorkflowFiles::new();
    let mut run = files.start(&fixture, 0, "Bình", "Đơn B02");
    let preview = run.next_approval().await;
    assert_eq!(preview["description"], "Đơn B02");
    assert_eq!(fixture.ledger.attempts(), 0);

    run.decide(true).await;
    let run = run.finish().await;
    let report = run.completed();
    assert_eq!(fixture.ledger.attempts(), 1);
    assert_eq!(fixture.ledger.submissions().len(), 1);
    assert_submission(&fixture, 0, &report, "Bình", "Đơn B02");
}

#[tokio::test]
async fn ambiguous_form_stops_before_approval_or_submit() {
    let fixture = RunningFixture::start(Scenario::AmbiguousForm).await;
    let files = WorkflowFiles::new();
    let run = files.start(&fixture, 0, "Bình", "Đơn B02").finish().await;

    run.stopped("BROWSER_ERROR");
    assert!(
        run.stderr
            .contains("Expected exactly one service-request form"),
        "{}",
        run.stderr
    );
    assert_eq!(run.events("FILLED"), 0);
    assert_eq!(run.events("WAITING_APPROVAL"), 0);
    assert_eq!(run.events("SUBMISSION_STARTED"), 0);
    assert_eq!(fixture.ledger.attempts(), 0);
    assert!(fixture.ledger.submissions().is_empty());
}

#[tokio::test]
async fn changed_payload_requires_fresh_approval_before_submit() {
    let change = PayloadChange::default();
    let fixture = RunningFixture::start(Scenario::ChangedPayload(change.clone())).await;
    let files = WorkflowFiles::new();
    let mut run = files.start(&fixture, 0, "Bình", "Đơn B02");
    let original = run.next_approval().await;
    assert_eq!(original["description"], "Đơn B02");

    let updated = "Đơn B02 đã cập nhật";
    timeout(DEADLINE, change.apply(updated.to_owned()))
        .await
        .expect("browser did not apply the fixture change");
    run.decide(true).await;
    let refreshed = run.next_approval().await;
    assert_eq!(refreshed["request_id"], original["request_id"]);
    assert_eq!(refreshed["destination"], original["destination"]);
    assert_eq!(refreshed["description"], updated);
    assert_eq!(
        fixture.ledger.attempts(),
        0,
        "old approval must not release the updated payload"
    );

    run.decide(true).await;
    let run = run.finish().await;
    let report = run.completed();
    assert_eq!(run.events("WAITING_APPROVAL"), 2);
    assert_eq!(run.events("APPROVAL_INVALIDATED"), 1);
    assert_eq!(fixture.ledger.attempts(), 1);
    assert_eq!(fixture.ledger.submissions().len(), 1);
    assert_submission(&fixture, 0, &report, "Bình", updated);
}

#[tokio::test]
async fn missing_receipt_reports_unknown_without_a_second_http_submit() {
    let fixture = RunningFixture::start(Scenario::MissingReceipt).await;
    let files = WorkflowFiles::new();
    let mut run = files.start(&fixture, 0, "Bình", "Đơn B02");
    let preview = run.next_approval().await;
    assert_eq!(fixture.ledger.attempts(), 0);

    run.decide(true).await;
    let run = run.finish().await;
    run.stopped("OUTCOME_UNKNOWN");
    assert_eq!(run.events("WAITING_APPROVAL"), 1);
    assert_eq!(run.events("SUBMISSION_STARTED"), 1);
    assert_eq!(
        fixture.ledger.attempts(),
        1,
        "duplicate POSTs count even if the fixture rejects them"
    );
    let submissions = fixture.ledger.submissions();
    assert_eq!(submissions.len(), 1);
    assert_eq!(preview["request_id"], submissions[0].request_id.to_string());
    assert_eq!(submissions[0].description, "Đơn B02");
}

#[tokio::test]
async fn rejects_invalid_workflows_before_opening_a_browser_or_audit_file() {
    let directory = tempdir().unwrap();
    let workflow = directory.path().join("invalid.json");
    let params = directory.path().join("params.json");
    let audit = directory.path().join("audit.jsonl");
    let mut invalid: Value = serde_json::from_str(WORKFLOW).unwrap();
    invalid["schema_version"] = 2.into();
    fs::write(&workflow, invalid.to_string()).unwrap();
    fs::write(
        &params,
        json!({ "requester": "An", "message": "Test" }).to_string(),
    )
    .unwrap();

    let mut command = replay_command("http://127.0.0.1:1/", &workflow, &params, &audit);
    command
        .arg("--chrome")
        .arg(directory.path().join("does-not-exist"));
    let output = timeout(DEADLINE, command.output()).await.unwrap().unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unsupported workflow schema version 2")
    );
    assert!(!audit.exists());

    invalid["schema_version"] = 1.into();
    invalid["steps"][3]["url"] = "http://127.0.0.1:9/".into();
    fs::write(&workflow, invalid.to_string()).unwrap();
    let output = timeout(
        DEADLINE,
        replay_command("http://127.0.0.1:1/", &workflow, &params, &audit).output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown field"));
    assert!(!audit.exists());
}

struct RunningFixture {
    url: String,
    ledger: SubmissionLedger,
    server: JoinHandle<std::io::Result<()>>,
}

impl RunningFixture {
    async fn start(scenario: Scenario) -> Self {
        let fixture = Fixture::with_scenario(scenario).await.unwrap();
        Self {
            url: format!("http://{}/", fixture.address().unwrap()),
            ledger: fixture.ledger(),
            server: tokio::spawn(fixture.serve(future::pending())),
        }
    }
}

impl Drop for RunningFixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

struct WorkflowFiles {
    directory: TempDir,
    workflow: PathBuf,
}

impl WorkflowFiles {
    fn new() -> Self {
        let directory = tempdir().unwrap();
        let workflow = directory.path().join("workflow.json");
        fs::write(&workflow, WORKFLOW).unwrap();
        Self {
            directory,
            workflow,
        }
    }

    fn start(
        &self,
        fixture: &RunningFixture,
        index: usize,
        name: &str,
        description: &str,
    ) -> ReplayProcess {
        let params = self.directory.path().join(format!("params-{index}.json"));
        let audit = self.directory.path().join(format!("audit-{index}.jsonl"));
        fs::write(
            &params,
            json!({ "requester": name, "message": description }).to_string(),
        )
        .unwrap();
        let mut child = replay_command(&fixture.url, &self.workflow, &params, &audit)
            .spawn()
            .unwrap();
        let stderr = BufReader::new(child.stderr.take().unwrap());
        ReplayProcess {
            child,
            stderr,
            audit,
        }
    }
}

struct ReplayProcess {
    child: Child,
    stderr: BufReader<ChildStderr>,
    audit: PathBuf,
}

impl ReplayProcess {
    fn spawn(mut command: Command, audit: PathBuf) -> Self {
        let mut child = command.spawn().unwrap();
        let stderr = BufReader::new(child.stderr.take().unwrap());
        Self {
            child,
            stderr,
            audit,
        }
    }

    async fn next_approval(&mut self) -> Value {
        timeout(DEADLINE, async {
            let mut line = String::new();
            let mut output = String::new();
            loop {
                line.clear();
                if self.stderr.read_line(&mut line).await.unwrap() == 0 {
                    panic!("CLI stopped before requesting approval: {output}");
                }
                if let Some(preview) = line.strip_prefix("APPROVAL_REQUIRED ") {
                    return serde_json::from_str(preview).unwrap();
                }
                output.push_str(&line);
            }
        })
        .await
        .expect("CLI did not request approval")
    }

    async fn decide(&mut self, approved: bool) {
        let stdin = self.child.stdin.as_mut().unwrap();
        stdin
            .write_all(if approved { b"approve\n" } else { b"\n" })
            .await
            .unwrap();
    }

    async fn finish(mut self) -> FinishedReplay {
        let mut stderr = String::new();
        let (output, _) = timeout(DEADLINE, async {
            tokio::try_join!(
                self.child.wait_with_output(),
                self.stderr.read_to_string(&mut stderr)
            )
        })
        .await
        .expect("replay did not exit")
        .unwrap();
        let audit_text = fs::read_to_string(self.audit).unwrap();
        let audit = audit_text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        FinishedReplay {
            output,
            stderr,
            audit,
            audit_text,
        }
    }
}

struct FinishedReplay {
    output: Output,
    stderr: String,
    audit: Vec<Value>,
    audit_text: String,
}

impl FinishedReplay {
    fn events(&self, event: &str) -> usize {
        self.audit
            .iter()
            .filter(|line| line["state"] == event)
            .count()
    }

    fn completed(&self) -> Value {
        assert!(self.output.status.success(), "{}", self.stderr);
        let report: Value = serde_json::from_slice(&self.output.stdout).unwrap();
        assert_eq!(report["status"], "COMPLETED");
        for counter in ["model_calls", "llm_calls", "vision_calls"] {
            assert_eq!(report[counter], 0);
        }
        let last = self.audit.last().unwrap();
        assert_eq!(last["state"], "COMPLETED");
        assert_eq!(last["model_calls"], 0);
        report
    }

    fn stopped(&self, code: &str) {
        assert!(!self.output.status.success());
        assert!(self.stderr.contains(code), "{}", self.stderr);
        assert!(self.output.stdout.is_empty());
        assert_eq!(self.events("COMPLETED"), 0);
        let last = self.audit.last().unwrap();
        assert_eq!(last["state"], "STOPPED");
        assert_eq!(last["code"], code);
        assert_eq!(last["model_calls"], 0);
    }
}

fn assert_submission(
    fixture: &RunningFixture,
    index: usize,
    report: &Value,
    name: &str,
    description: &str,
) {
    let submissions = fixture.ledger.submissions();
    let submission = &submissions[index];
    assert_eq!(
        report["receipt_id"],
        format!("REQ-{:04}", submission.receipt)
    );
    assert_eq!(report["request_id"], submission.request_id.to_string());
    assert_eq!(
        (&*submission.name, &*submission.description),
        (name, description)
    );
}

fn replay_command(url: &str, workflow: &Path, params: &Path, audit: &Path) -> Command {
    let mut command = cli_command();
    command
        .args(["replay", "--url", url, "--workflow"])
        .arg(workflow)
        .arg("--params")
        .arg(params)
        .arg("--audit")
        .arg(audit)
        .env("AGENTIC_JOURNAL_DIR", audit.with_extension("journal"));
    command
}

fn cli_command() -> Command {
    let mut command = Command::new(CLI);
    command
        .env_remove("OPENAI_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}
