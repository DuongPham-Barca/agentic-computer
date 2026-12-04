#[cfg(target_os = "linux")]
use std::net::TcpStream;
use std::{env, fs, path::PathBuf, time::Instant};

use serde_json::{Value, json};
use tokio::process::Command;

use super::{
    DEADLINE, ReplayProcess, RunningFixture, Scenario, WORKFLOW, WorkflowFiles, assert_submission,
    cli_command, replay_command, tempdir, timeout,
};

#[tokio::test]
async fn alpha_04_expired_approval_stops_before_post() {
    let fixture = RunningFixture::start(Scenario::Standard).await;
    let files = WorkflowFiles::new();
    let params = files.directory.path().join("timeout-values.json");
    let audit = files.directory.path().join("timeout.jsonl");
    fs::write(
        &params,
        json!({"requester": "An", "message": "Ca hết hạn"}).to_string(),
    )
    .unwrap();
    let mut command = replay_command(&fixture.url, &files.workflow, &params, &audit);
    command.args(["--approval-timeout-secs", "2"]);
    let mut run = ReplayProcess::spawn(command, audit);
    run.next_approval().await;
    let idle_stdin = run.child.stdin.take().unwrap();
    let result = run.finish().await;
    drop(idle_stdin);

    result.stopped("APPROVAL_TIMEOUT");
    assert_eq!(result.events("WAITING_APPROVAL"), 1);
    assert_eq!(result.events("SUBMISSION_STARTED"), 0);
    assert_eq!(fixture.ledger.attempts(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn alpha_04_ctrl_c_while_waiting_stops_before_post() {
    let fixture = RunningFixture::start(Scenario::Standard).await;
    let files = WorkflowFiles::new();
    let mut run = files.start(&fixture, 0, "An", "Ca Ctrl+C");
    run.next_approval().await;
    let pid = run.child.id().unwrap().to_string();
    assert!(
        Command::new("kill")
            .args(["-INT", &pid])
            .status()
            .await
            .unwrap()
            .success()
    );
    let idle_stdin = run.child.stdin.take().unwrap();
    let result = run.finish().await;
    drop(idle_stdin);

    result.stopped("CANCELLED");
    assert_eq!(result.events("WAITING_APPROVAL"), 1);
    assert_eq!(result.events("SUBMISSION_STARTED"), 0);
    assert_eq!(fixture.ledger.attempts(), 0);
}

#[tokio::test]
async fn alpha_05_missing_form_stops_before_approval() {
    let fixture = RunningFixture::start(Scenario::MissingForm).await;
    let files = WorkflowFiles::new();
    let result = files.start(&fixture, 0, "An", "Ca mất form").finish().await;
    result.stopped("BROWSER_ERROR");
    assert!(
        result
            .stderr
            .contains("Expected exactly one service-request form")
    );
    assert_eq!(result.events("WAITING_APPROVAL"), 0);
    assert_eq!(result.events("SUBMISSION_STARTED"), 0);
    assert_eq!(fixture.ledger.attempts(), 0);
}

#[tokio::test]
async fn alpha_06_delayed_receipt_leaves_exactly_one_post() {
    let fixture = RunningFixture::start(Scenario::DelayedReceipt).await;
    let files = WorkflowFiles::new();
    let mut run = files.start(&fixture, 0, "An", "Ca biên nhận đến muộn");
    let approval = run.next_approval().await;
    assert_eq!(fixture.ledger.attempts(), 0);
    run.decide(true).await;

    let result = run.finish().await;
    result.stopped("OUTCOME_UNKNOWN");
    assert_eq!(result.events("SUBMISSION_STARTED"), 1);
    assert_eq!(
        result.events("SUBMISSION_DISPATCHED") + result.events("SUBMISSION_UNCONFIRMED"),
        1
    );
    assert_eq!(fixture.ledger.attempts(), 1);
    let entries = fixture.ledger.submissions();
    assert_eq!(entries.len(), 1);
    assert_eq!(approval["request_id"], entries[0].request_id.to_string());
}

#[tokio::test]
async fn alpha_07_unknown_action_and_bad_parameters_fail_before_browser_launch() {
    let fixture = RunningFixture::start(Scenario::Standard).await;
    let directory = tempdir().unwrap();
    let workflow = directory.path().join("input.json");
    let params = directory.path().join("values.json");
    let audit = directory.path().join("audit.jsonl");
    let good_workflow: Value = serde_json::from_str(WORKFLOW).unwrap();
    let mut unknown = good_workflow.clone();
    unknown["steps"][3]["type"] = "execute_script".into();
    let good_params = json!({"requester": "An", "message": "Kiểm tra"});
    let cases = [
        (&unknown, good_params, "unknown variant"),
        (
            &good_workflow,
            json!({"requester": "An"}),
            "parameter declarations and values",
        ),
        (
            &good_workflow,
            json!({"requester": 12, "message": "Kiểm tra"}),
            "expected a string",
        ),
    ];
    for (input, values, expected) in cases {
        fs::write(&workflow, input.to_string()).unwrap();
        fs::write(&params, values.to_string()).unwrap();
        let mut command = replay_command(&fixture.url, &workflow, &params, &audit);
        command
            .arg("--chrome")
            .arg(directory.path().join("missing-chromium"));
        let output = timeout(DEADLINE, command.output()).await.unwrap().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "{stderr}");
        assert!(!audit.exists());
    }
    assert_eq!(fixture.ledger.attempts(), 0);
}

#[tokio::test]
#[ignore = "release acceptance requires a real llama.cpp instance"]
async fn alpha_01_real_qwen_saves_verified_workflow() {
    let directory = evidence_dir();
    let fixture = RunningFixture::start(Scenario::Standard).await;
    let name = "Nguyễn An";
    let description = "Cần kiểm tra đơn A01";
    let prompt = format!("Gửi yêu cầu hỗ trợ cho {name} với nội dung \"{description}\".");
    let workflow = directory.join("qwen.workflow.json");
    let audit = directory.join("plan-audit.jsonl");
    let started = Instant::now();
    let before = llama_tokens().await;
    let mut command = cli_command();
    command
        .args([
            "plan",
            "--provider",
            "local",
            "--url",
            &fixture.url,
            "--request",
            &prompt,
        ])
        .arg("--workflow-out")
        .arg(&workflow)
        .arg("--audit")
        .arg(&audit)
        .env_remove("AGENTIC_LLAMA_BASE_URL")
        .env_remove("AGENTIC_LLAMA_MODEL");
    let mut run = ReplayProcess::spawn(command, audit);
    let approval = run.next_approval().await;
    assert_eq!(approval["name"], name);
    assert_eq!(approval["description"], description);
    assert!(!workflow.exists());
    assert_eq!(fixture.ledger.attempts(), 0);
    run.decide(true).await;
    let result = run.finish().await;
    assert!(result.output.status.success(), "{}", result.stderr);
    let report: Value = serde_json::from_slice(&result.output.stdout).unwrap();
    assert_eq!(report["status"], "COMPLETED");
    assert_eq!(report["model_calls"], 1);
    assert_eq!(result.events("MODEL_REQUEST"), 1);
    assert_eq!(result.events("COMPLETED"), 1);
    assert_eq!(result.events("WORKFLOW_SAVED"), 1);
    assert_eq!(fixture.ledger.attempts(), 1);
    assert_submission(&fixture, 0, &report, name, description);
    let saved = fs::read_to_string(&workflow).unwrap();
    assert!(!saved.contains(name) && !saved.contains(description));
    assert!(!saved.contains("approval"));
    assert_eq!(
        serde_json::from_str::<Value>(&saved).unwrap(),
        serde_json::from_str::<Value>(WORKFLOW).unwrap()
    );
    let generated_tokens = llama_tokens().await - before;
    assert!(generated_tokens > 0);
    save_json(
        &directory.join("alpha-01.json"),
        &json!({
            "case": "ALPHA-01", "provider": "llama.cpp", "model": "qwen3.5-2b",
            "receipt_id": report["receipt_id"], "run_id": report["run_id"],
            "model_calls": 1, "generated_tokens": generated_tokens,
            "duration_ms": started.elapsed().as_millis(),
        }),
    );
}

#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "release acceptance must run in an isolated loopback-only namespace"]
async fn alpha_02_03_ten_offline_replays_of_the_generated_workflow() {
    let links = Command::new("ip")
        .args(["-o", "link", "show"])
        .output()
        .await
        .unwrap();
    assert!(links.status.success());
    let links = String::from_utf8(links.stdout).unwrap();
    assert_eq!(links.lines().count(), 1, "{links}");
    assert!(links.contains(": lo:") && links.contains("UP"), "{links}");
    assert!(
        TcpStream::connect("127.0.0.1:8080").is_err(),
        "planner should be unreachable"
    );

    let directory = evidence_dir();
    let workflow = directory.join("qwen.workflow.json");
    let original = fs::read(&workflow).unwrap();
    let fixture = RunningFixture::start(Scenario::Standard).await;
    let mut cases = Vec::new();
    let mut run_ids = std::collections::HashSet::new();
    for index in 1..=10 {
        let name = format!("Người thử {index:02}");
        let description = format!("Kiểm tra đơn B{index:02}");
        let params = directory.join(format!("params-{index:02}.json"));
        let audit = directory.join(format!("replay-{index:02}.jsonl"));
        save_json(&params, &json!({"requester": name, "message": description}));
        let mut command = replay_command(&fixture.url, &workflow, &params, &audit);
        command
            .env_remove("OPENAI_BASE_URL")
            .env_remove("OPENAI_MODEL")
            .env_remove("AGENTIC_LLAMA_BASE_URL")
            .env_remove("AGENTIC_LLAMA_MODEL");
        let start = Instant::now();
        let mut run = ReplayProcess::spawn(command, audit);
        let approval = run.next_approval().await;
        assert_eq!(approval["name"], name);
        assert_eq!(approval["description"], description);
        assert_eq!(fixture.ledger.attempts(), index - 1);
        run.decide(true).await;
        let result = run.finish().await;
        let report = result.completed();
        assert_eq!(result.events("MODEL_REQUEST"), 0);
        assert_eq!(result.events("WAITING_APPROVAL"), 1);
        assert_eq!(result.events("APPROVAL_ACCEPTED"), 1);
        assert_eq!(result.events("SUBMISSION_STARTED"), 1);
        assert!(run_ids.insert(report["run_id"].as_str().unwrap().to_owned()));
        assert_eq!(fixture.ledger.attempts(), index);
        assert_submission(&fixture, index - 1, &report, &name, &description);
        cases.push(json!({
            "index": index, "run_id": report["run_id"], "receipt_id": report["receipt_id"],
            "model_calls": 0, "llm_calls": 0, "vision_calls": 0,
            "http_posts": 1, "duration_ms": start.elapsed().as_millis(),
        }));
    }
    assert_eq!(fs::read(&workflow).unwrap(), original);
    assert_eq!(fixture.ledger.submissions().len(), 10);
    save_json(
        &directory.join("alpha-02-03.json"),
        &json!({
            "network": "loopback-only", "verified_replays": 10, "model_calls": 0, "runs": cases,
        }),
    );
}

fn evidence_dir() -> PathBuf {
    let directory =
        PathBuf::from(env::var_os("AGENTIC_ACCEPTANCE_DIR").expect("set AGENTIC_ACCEPTANCE_DIR"));
    assert!(directory.is_absolute() && directory.is_dir());
    directory
}

fn save_json(path: &std::path::Path, value: &Value) {
    fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

async fn llama_tokens() -> u64 {
    let output = timeout(
        DEADLINE,
        Command::new("curl")
            .args([
                "-fsS",
                "--noproxy",
                "*",
                "--max-time",
                "5",
                "http://127.0.0.1:8080/metrics",
            ])
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("llamacpp:tokens_predicted_total "))
        .unwrap()
        .parse()
        .unwrap()
}
