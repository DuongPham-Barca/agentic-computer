use std::{
    collections::BTreeMap,
    fs, future, io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use agentic_core::{
    replay::{
        ApprovalDecision, ApprovalField, ApprovalRequest, Receipt, ReplayBrowser, ReplayError,
        ReplayOptions, SubmitResult,
    },
    web_form::{ConfirmationMode, WebField, WebWorkflow},
    workflow::Workflow,
};
use agentic_engine::{
    audit::{RunSession, WorkflowOutput, publish_workflow},
    journal::{DUPLICATE, Journal, Status},
    library::{SavedWorkflow, WorkflowFile, WorkflowLibrary},
    reconcile_journal_entry,
};
use agentic_planner::{LlmPlanner, LocalPlanner, OpenAiPlanner, TokenUsage};
use axum::{Json, Router, routing::post};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::{net::TcpListener, sync::Notify};

#[derive(Debug, Error)]
#[error("mock browser failure")]
struct MockError;

#[derive(Clone, Copy)]
enum MockMode {
    Success,
    RejectThenSucceed,
    MissingReceipt,
}

struct MockWebBrowser {
    destination: String,
    request_id: String,
    mode: MockMode,
    filled: BTreeMap<String, String>,
    dispatches: Arc<AtomicUsize>,
    verified: Option<Receipt>,
    rejected_once: bool,
}

impl MockWebBrowser {
    fn new(destination: &str, request_id: &str, mode: MockMode) -> Self {
        Self {
            destination: destination.to_owned(),
            request_id: request_id.to_owned(),
            mode,
            filled: BTreeMap::new(),
            dispatches: Arc::new(AtomicUsize::new(0)),
            verified: None,
            rejected_once: false,
        }
    }
}

impl ReplayBrowser for MockWebBrowser {
    type Error = MockError;

    async fn navigate_form(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn fill(&mut self, field: &str, value: &str) -> Result<(), Self::Error> {
        self.filled.insert(field.to_owned(), value.to_owned());
        Ok(())
    }

    async fn prepare_submit(&mut self) -> Result<ApprovalRequest, Self::Error> {
        let mut fields: Vec<ApprovalField> = self
            .filled
            .iter()
            .map(|(name, value)| ApprovalField {
                name: name.clone(),
                label: name.clone(),
                value: value.clone(),
                hidden: false,
            })
            .collect();
        fields.push(ApprovalField {
            name: "csrf_token".to_owned(),
            label: "csrf_token".to_owned(),
            value: "secret-csrf-xyz".to_owned(),
            hidden: true,
        });
        Ok(ApprovalRequest {
            destination: self.destination.clone(),
            request_id: self.request_id.clone(),
            name: String::new(),
            description: String::new(),
            fields,
        })
    }

    async fn submit(&mut self, approval: &ApprovalRequest) -> Result<SubmitResult, Self::Error> {
        self.dispatches.fetch_add(1, Ordering::SeqCst);
        match self.mode {
            MockMode::Success => {
                self.verified = Some(Receipt {
                    receipt_id: format!("WEB-{}", self.request_id),
                    request_id: approval.request_id.clone(),
                    name: String::new(),
                    description: String::new(),
                    fields: approval.fields.clone(),
                });
                Ok(SubmitResult::Dispatched)
            }
            MockMode::RejectThenSucceed => {
                if !self.rejected_once {
                    self.rejected_once = true;
                    Ok(SubmitResult::ValidationRejected(vec![
                        "Email không đúng định dạng.".to_owned(),
                    ]))
                } else {
                    self.verified = Some(Receipt {
                        receipt_id: format!("WEB-{}", self.request_id),
                        request_id: approval.request_id.clone(),
                        name: String::new(),
                        description: String::new(),
                        fields: approval.fields.clone(),
                    });
                    Ok(SubmitResult::Dispatched)
                }
            }
            MockMode::MissingReceipt => Ok(SubmitResult::Dispatched),
        }
    }

    async fn read_receipt(&mut self) -> Result<Option<Receipt>, Self::Error> {
        Ok(self.verified.take())
    }
}

fn sample_web_workflow() -> WebWorkflow {
    WebWorkflow {
        schema_version: 2,
        url: "https://example.org/intake".to_owned(),
        action: "https://example.org/intake".to_owned(),
        form_id: Some("contact-form".to_owned()),
        success_text: "Đã nhận liên hệ của bạn".to_owned(),
        confirmation_mode: ConfirmationMode::Contains,
        fields: vec![
            WebField {
                name: "agree".to_owned(),
                label: "Đồng ý".to_owned(),
                kind: "checkbox".to_owned(),
                required: true,
                choices: Vec::new(),
            },
            WebField {
                name: "email".to_owned(),
                label: "Email".to_owned(),
                kind: "email".to_owned(),
                required: true,
                choices: Vec::new(),
            },
            WebField {
                name: "full_name".to_owned(),
                label: "Họ tên".to_owned(),
                kind: "text".to_owned(),
                required: true,
                choices: Vec::new(),
            },
            WebField {
                name: "priority".to_owned(),
                label: "Ưu tiên".to_owned(),
                kind: "radio".to_owned(),
                required: true,
                choices: vec!["normal".to_owned(), "urgent".to_owned()],
            },
        ],
    }
}

async fn spawn_mock_planner(route: &'static str, response: Value) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let app = Router::new().route(
        route,
        post(move || {
            let counter = counter.clone();
            let response = response.clone();
            async move {
                counter.fetch_add(1, Ordering::SeqCst);
                Json(response)
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/v1"), hits)
}

#[tokio::test]
async fn s1_4a_plan_and_replay_v2_with_mock_openai_records_tokens_and_zero_replay_calls() {
    let dir = tempfile::tempdir().unwrap();
    let workflow = sample_web_workflow();
    let planned_json = json!({
        "status": "ready",
        "values": {
            "agree": "true",
            "email": "an@example.org",
            "full_name": "Nguyễn An",
            "priority": "urgent"
        }
    })
    .to_string();
    let (base_url, hits) = spawn_mock_planner(
        "/v1/responses",
        json!({
            "status": "completed",
            "output": [{
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": planned_json }]
            }],
            "usage": { "input_tokens": 310, "output_tokens": 52 }
        }),
    )
    .await;

    let planner = OpenAiPlanner::new(
        "secret-api-key-999".to_owned(),
        &base_url,
        "gpt-4.1-mini".to_owned(),
    )
    .unwrap();
    let plan_audit = dir.path().join("plan.jsonl");
    let wf_path = dir.path().join("workflows/contact.workflow.json");
    let mut output = WorkflowOutput::new(&wf_path, Some(&plan_audit)).unwrap();
    let mut plan_run = RunSession::open(Some(plan_audit.clone())).unwrap();

    plan_run.model_request().unwrap();
    let response = planner
        .prepare_web_form("Gửi liên hệ Nguyễn An", &workflow.fields)
        .unwrap()
        .send()
        .await
        .unwrap();
    plan_run.record_usage(response.usage).unwrap();
    output.stage(&workflow).unwrap();

    let bound = workflow.bind(&response.data).unwrap();
    let mut browser = MockWebBrowser::new(&workflow.action, "1001", MockMode::Success);
    let report = plan_run
        .execute_with_approval(
            bound,
            &mut browser,
            ReplayOptions::default(),
            |_| async { Ok(ApprovalDecision::Approve) },
            future::pending(),
            || {},
        )
        .await
        .unwrap();
    assert_eq!(report.model_calls, 1);
    assert_eq!(report.input_tokens, 310);
    assert_eq!(report.output_tokens, 52);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let published = publish_workflow(output, &report, &mut plan_run).unwrap();
    assert!(published.exists());

    // Replay the saved workflow with fresh data and zero model calls.
    let loaded: WebWorkflow = serde_json::from_slice(&fs::read(&published).unwrap()).unwrap();
    let replay_values = BTreeMap::from([
        ("agree".to_owned(), "true".to_owned()),
        ("email".to_owned(), "binh@example.org".to_owned()),
        ("full_name".to_owned(), "Trần Bình".to_owned()),
        ("priority".to_owned(), "normal".to_owned()),
    ]);
    let replay_audit = dir.path().join("replay.jsonl");
    let mut replay_run = RunSession::open(Some(replay_audit)).unwrap();
    let mut replay_browser = MockWebBrowser::new(&loaded.action, "1002", MockMode::Success);
    let replay_report = replay_run
        .execute_with_approval(
            loaded.bind(&replay_values).unwrap(),
            &mut replay_browser,
            ReplayOptions::default(),
            |_| async { Ok(ApprovalDecision::Approve) },
            future::pending(),
            || {},
        )
        .await
        .unwrap();
    assert_eq!(replay_report.model_calls, 0);
    assert_eq!(replay_report.llm_calls, 0);
    assert_eq!(replay_report.vision_calls, 0);
    assert_eq!(replay_report.input_tokens, 0);
    assert_eq!(replay_report.output_tokens, 0);
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "replay must never invoke planner"
    );
}

#[tokio::test]
async fn s1_4b_correction_flow_after_validation_rejection_succeeds_without_model_calls() {
    let dir = tempfile::tempdir().unwrap();
    let workflow = sample_web_workflow();
    let journal = Journal::open(dir.path().join("journal")).unwrap();
    let mut run = RunSession::open(Some(dir.path().join("correction.jsonl"))).unwrap();
    let mut browser = MockWebBrowser::new(&workflow.action, "2001", MockMode::RejectThenSucceed);

    let initial = BTreeMap::from([
        ("agree".to_owned(), "true".to_owned()),
        ("email".to_owned(), "bad-email".to_owned()),
        ("full_name".to_owned(), "Nguyễn An".to_owned()),
        ("priority".to_owned(), "normal".to_owned()),
    ]);
    let journal_ref = &journal;
    let first = run
        .execute_with_approval(
            workflow.bind(&initial).unwrap(),
            &mut browser,
            ReplayOptions::default(),
            |request| async move {
                let reservation = journal_ref.reserve(&request, "2001")?;
                // On validation rejection, caller releases reservation.
                journal_ref.finish(reservation, false)?;
                Ok(ApprovalDecision::Approve)
            },
            future::pending(),
            || {},
        )
        .await;
    assert!(matches!(first, Err(ReplayError::ValidationRejected { .. })));
    assert!(journal.list(None).unwrap().is_empty());

    let corrected = BTreeMap::from([
        ("agree".to_owned(), "true".to_owned()),
        ("email".to_owned(), "an@example.org".to_owned()),
        ("full_name".to_owned(), "Nguyễn An".to_owned()),
        ("priority".to_owned(), "normal".to_owned()),
    ]);
    let second = run
        .execute_with_approval(
            workflow.bind(&corrected).unwrap(),
            &mut browser,
            ReplayOptions::default(),
            |_| async { Ok(ApprovalDecision::Approve) },
            future::pending(),
            || {},
        )
        .await
        .unwrap();
    assert_eq!(second.status, "COMPLETED");
    assert_eq!(second.model_calls, 0);
    assert_eq!(browser.dispatches.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn s1_4c_journal_blocks_duplicate_after_unknown_outcome_until_reconciled() {
    let dir = tempfile::tempdir().unwrap();
    let workflow = sample_web_workflow();
    let journal_dir = dir.path().join("journal");
    let journal = Journal::open(journal_dir.clone()).unwrap();
    let values = BTreeMap::from([
        ("agree".to_owned(), "true".to_owned()),
        ("email".to_owned(), "an@example.org".to_owned()),
        ("full_name".to_owned(), "Nguyễn An".to_owned()),
        ("priority".to_owned(), "urgent".to_owned()),
    ]);

    let mut run = RunSession::open(Some(dir.path().join("unknown.jsonl"))).unwrap();
    let mut browser = MockWebBrowser::new(&workflow.action, "3001", MockMode::MissingReceipt);
    let mut held = None;
    let outcome = run
        .execute_with_approval(
            workflow.bind(&values).unwrap(),
            &mut browser,
            ReplayOptions {
                approval_timeout: Duration::from_secs(5),
                receipt_timeout: Duration::from_millis(150),
            },
            |request| {
                let res = journal.reserve(&request, "3001");
                if let Ok(reservation) = res {
                    held = Some(reservation);
                    future::ready(Ok(ApprovalDecision::Approve))
                } else {
                    future::ready(Err(io::Error::other(DUPLICATE)))
                }
            },
            future::pending(),
            || {},
        )
        .await;
    assert!(matches!(outcome, Err(ReplayError::OutcomeUnknown)));
    journal.finish(held.take().unwrap(), true).unwrap();

    // Reopen journal across restart: duplicate payload is blocked before POST.
    let reopened = Journal::open(journal_dir).unwrap();
    let unresolved = reopened.list(None).unwrap();
    assert_eq!(unresolved.len(), 1);
    assert_eq!(unresolved[0].status, Status::OutcomeUnknown);

    let mut duplicate_run = RunSession::open(Some(dir.path().join("dup.jsonl"))).unwrap();
    let mut dup_browser = MockWebBrowser::new(&workflow.action, "3002", MockMode::Success);
    let reopened_ref = &reopened;
    let blocked = duplicate_run
        .execute_with_approval(
            workflow.bind(&values).unwrap(),
            &mut dup_browser,
            ReplayOptions::default(),
            |request| async move {
                if reopened_ref.contains(&request)? {
                    return Err(io::Error::other(DUPLICATE));
                }
                Ok(ApprovalDecision::Approve)
            },
            future::pending(),
            || {},
        )
        .await;
    assert!(matches!(blocked, Err(ReplayError::ApprovalIo(_))));
    assert_eq!(dup_browser.dispatches.load(Ordering::SeqCst), 0);

    // Reconcile writes audit record and unlocks future submissions.
    let reconcile_audit = dir.path().join("reconcile.jsonl");
    let reconciled =
        reconcile_journal_entry(&reopened, &unresolved[0].id, Some(reconcile_audit.clone()))
            .unwrap();
    assert_eq!(reconciled.run_id, "3001");
    assert!(reopened.list(None).unwrap().is_empty());
    let audit_text = fs::read_to_string(&reconcile_audit).unwrap();
    assert!(audit_text.contains("JOURNAL_RECONCILED"));
    assert!(!audit_text.contains("Nguyễn An"));
    assert!(!audit_text.contains("secret-csrf-xyz"));
}

#[test]
fn s1_4d_workflow_library_crud_and_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let workflows_dir = dir.path().join("workflows");
    let audits_dir = dir.path().join("runs");
    fs::create_dir_all(&workflows_dir).unwrap();
    fs::create_dir_all(&audits_dir).unwrap();

    let library = WorkflowLibrary::new(workflows_dir.clone(), audits_dir);
    let wf_path = library.workflow_path("run-100").unwrap();
    let mut output = WorkflowOutput::new(&wf_path, None).unwrap();
    output.stage(&Workflow::service_request()).unwrap();
    let published_path = output.publish().unwrap();

    let saved = SavedWorkflow::published(
        WorkflowFile {
            path: published_path,
            web: None,
        },
        &agentic_core::replay::ReplayReport {
            status: "COMPLETED",
            receipt_id: "REQ-0001".to_owned(),
            request_id: "1".to_owned(),
            model_calls: 1,
            llm_calls: 1,
            vision_calls: 0,
            input_tokens: 10,
            output_tokens: 5,
            duration_ms: 42,
        },
    )
    .unwrap();
    assert_eq!(saved.id, "run-100");

    library.rename("run-100", "Yêu cầu hỗ trợ nội bộ").unwrap();
    let loaded = library.load().unwrap();
    assert_eq!(
        loaded["run-100"].display_name.as_deref(),
        Some("Yêu cầu hỗ trợ nội bộ")
    );

    library.delete("run-100").unwrap();
    assert!(library.load().unwrap().is_empty());
}

#[tokio::test]
async fn s1_4e_cancel_before_post_stops_without_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let workflow = sample_web_workflow();
    let values = BTreeMap::from([
        ("agree".to_owned(), "true".to_owned()),
        ("email".to_owned(), "an@example.org".to_owned()),
        ("full_name".to_owned(), "Nguyễn An".to_owned()),
        ("priority".to_owned(), "normal".to_owned()),
    ]);
    let audit = dir.path().join("cancel.jsonl");
    let mut run = RunSession::open(Some(audit.clone())).unwrap();
    let mut browser = MockWebBrowser::new(&workflow.action, "4001", MockMode::Success);
    let cancel = Arc::new(Notify::new());
    let trigger = cancel.clone();

    let result = run
        .execute_with_approval(
            workflow.bind(&values).unwrap(),
            &mut browser,
            ReplayOptions::default(),
            |_| {
                let trigger = trigger.clone();
                async move {
                    trigger.notify_one();
                    future::pending::<io::Result<ApprovalDecision>>().await
                }
            },
            cancel.notified(),
            || {},
        )
        .await;
    assert!(matches!(result, Err(ReplayError::Cancelled)));
    assert_eq!(browser.dispatches.load(Ordering::SeqCst), 0);

    let audit_text = fs::read_to_string(&audit).unwrap();
    let last: Value = serde_json::from_str(audit_text.lines().last().unwrap()).unwrap();
    assert_eq!(last["state"], "STOPPED");
    assert_eq!(last["code"], "CANCELLED");
    assert!(last["duration_ms"].is_u64());
}

#[tokio::test]
async fn s1_4f_audit_jsonl_contains_timestamp_telemetry_and_redacts_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let workflow = sample_web_workflow();
    let (base_url, _) = spawn_mock_planner(
        "/v1/chat/completions",
        json!({
            "choices": [{
                "finish_reason": "stop",
                "message": {
                    "content": "{\"status\":\"ready\",\"values\":{\"agree\":\"true\",\"email\":\"private-user@example.org\",\"full_name\":\"Nguyễn Mật\",\"priority\":\"urgent\"}}"
                }
            }],
            "usage": { "prompt_tokens": 99, "completion_tokens": 33 }
        }),
    )
    .await;

    let planner = LocalPlanner::new(&base_url, "qwen3-4b-instruct-2507".to_owned()).unwrap();
    let audit = dir.path().join("telemetry.jsonl");
    let mut run = RunSession::open(Some(audit.clone())).unwrap();
    run.model_request().unwrap();
    let planned = planner
        .prepare_web_form("Gửi biểu mẫu bí mật", &workflow.fields)
        .unwrap()
        .send()
        .await
        .unwrap();
    assert_eq!(
        planned.usage,
        TokenUsage {
            input_tokens: 99,
            output_tokens: 33
        }
    );
    run.record_usage(planned.usage).unwrap();

    let mut browser = MockWebBrowser::new(&workflow.action, "5001", MockMode::Success);
    let report = run
        .execute_with_approval(
            workflow.bind(&planned.data).unwrap(),
            &mut browser,
            ReplayOptions::default(),
            |_| async { Ok(ApprovalDecision::Approve) },
            future::pending(),
            || {},
        )
        .await
        .unwrap();
    assert_eq!(report.input_tokens, 99);
    assert_eq!(report.output_tokens, 33);

    let audit_text = fs::read_to_string(&audit).unwrap();
    for secret in ["private-user@example.org", "Nguyễn Mật", "secret-csrf-xyz"] {
        assert!(!audit_text.contains(secret), "audit leaked {secret}");
    }
    let lines: Vec<Value> = audit_text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(lines.len() >= 6);
    for line in &lines {
        let ts = line["timestamp"].as_str().unwrap();
        assert_eq!(ts.len(), 24);
        assert!(ts.ends_with('Z'));
    }
    let completed = lines.last().unwrap();
    assert_eq!(completed["state"], "COMPLETED");
    assert_eq!(completed["input_tokens"], 99);
    assert_eq!(completed["output_tokens"], 33);
    assert!(completed["duration_ms"].is_u64());
}
