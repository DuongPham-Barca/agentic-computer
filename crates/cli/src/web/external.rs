use std::{collections::BTreeMap, fs, path::PathBuf};

use agentic_browser_cdp::web_form::{WebFormSession, WebFormTarget, confirmation_text, form_url};
use agentic_core::{
    replay::{ReplayError, ReplayOptions},
    web_form::{ConfirmationMode, WebWorkflow},
};
use agentic_engine::audit::WorkflowOutput;
use agentic_planner::{ConfiguredPlanner, LlmPlanner, PlanResponse, PlannerError, ProviderKind};
use url::Url;

use super::{Dashboard, RunResult, WorkflowFile, correction::Correction};
use crate::{plan::publish_workflow, run::Run};

pub(super) enum ExternalTask {
    Plan {
        prompt: String,
        url: Url,
        success_text: String,
    },
    Replay {
        values: BTreeMap<String, String>,
        path: PathBuf,
    },
}

pub(super) async fn execute(
    dash: &Dashboard,
    id: u64,
    task: ExternalTask,
    run: &mut Run,
) -> RunResult {
    let (url, success_text, replay, prompt) = match task {
        ExternalTask::Plan {
            prompt,
            url,
            success_text,
        } => (url, success_text, None, Some(prompt)),
        ExternalTask::Replay { values, path } => {
            let workflow: WebWorkflow =
                serde_json::from_slice(&fs::read(path).map_err(message)?).map_err(message)?;
            workflow.bind(&values).map_err(message)?;
            let url = form_url(&workflow.url, dash.0.local_form_port).map_err(message)?;
            let success_text = confirmation_text(&workflow.success_text).map_err(message)?;
            (url, success_text, Some((workflow, values)), None)
        }
    };
    let timestamp = run
        .id()
        .rsplit('-')
        .next()
        .ok_or("Thiếu mã lượt chạy.")?
        .to_owned();
    let target = replay
        .as_ref()
        .map(|(workflow, _)| WebFormTarget {
            action: Some(workflow.action.clone()),
            form_id: workflow.form_id.clone(),
            confirmation_mode: workflow.confirmation_mode,
        })
        .unwrap_or_default();
    let open_form = || {
        WebFormSession::open_with_target(
            url.clone(),
            success_text.clone(),
            target.clone(),
            timestamp.clone(),
            dash.0.browser.clone(),
        )
    };
    let mut browser = Some(open_form().await.map_err(message)?);
    let result = async {
        let initial_form = browser.as_ref().expect("initial form was opened");
        let (workflow, mut values, output) = match (replay, prompt) {
            (Some((workflow, values)), None) => {
                initial_form.require_contract(&workflow).map_err(message)?;
                (workflow, values, None)
            }
            (None, Some(prompt)) => {
                let workflow = WebWorkflow {
                    schema_version: 2,
                    url: url.to_string(),
                    action: initial_form.action().to_owned(),
                    form_id: initial_form.form_id().map(str::to_owned),
                    success_text: success_text.clone(),
                    confirmation_mode: ConfirmationMode::Exact,
                    fields: initial_form.fields().to_vec(),
                };
                let values = match plan(dash, run, &prompt, &workflow).await {
                    Ok(values) => values,
                    Err(error) => {
                        let _ = run.stopped("PLANNER_ERROR");
                        return Err(error);
                    }
                };
                let path = PathBuf::from(".agentic/web/workflows")
                    .join(format!("{}.workflow.json", run.id()));
                let mut output = WorkflowOutput::new(&path, None).map_err(message)?;
                output.stage(&workflow).map_err(message)?;
                (workflow, values, Some(output))
            }
            _ => unreachable!("every external task is either a plan or a replay"),
        };
        let report = loop {
            let input = workflow.bind(&values).map_err(message)?;
            let model_calls = run.model_calls();
            let attempt = run
                .execute_with_approval(
                    input,
                    browser.as_mut().expect("an opened form for each attempt"),
                    ReplayOptions::default(),
                    |request| dash.clone().approval(id, model_calls, request),
                    dash.stopping(),
                )
                .await;
            if let Some(form) = browser.take() {
                close(form).await;
            }
            match attempt {
                Ok(report) => break report,
                Err(ReplayError::ValidationRejected { reasons }) => {
                    values = dash
                        .wait_for_correction(
                            id,
                            Correction {
                                workflow: workflow.clone(),
                                values,
                                reasons,
                            },
                        )
                        .await?;
                    run.event(serde_json::json!({"state": "CORRECTION_PROVIDED"}))
                        .map_err(message)?;
                    browser = Some(open_form().await.map_err(message)?);
                    browser
                        .as_ref()
                        .expect("reopened form")
                        .require_contract(&workflow)
                        .map_err(message)?;
                }
                Err(error) => return Err(message(error)),
            }
        };
        let file = if let Some(output) = output {
            let path = publish_workflow(output, &report, run).map_err(message)?;
            Some(WorkflowFile {
                path,
                web: Some(workflow),
            })
        } else {
            None
        };
        Ok((report, file))
    }
    .await;
    if let Some(form) = browser {
        close(form).await;
    }
    result
}

async fn close(form: WebFormSession) {
    if let Err(error) = form.close().await {
        eprintln!("Could not close form parser: {error}");
    }
}

async fn plan(
    dash: &Dashboard,
    run: &mut Run,
    prompt: &str,
    workflow: &WebWorkflow,
) -> Result<BTreeMap<String, String>, String> {
    run.event(serde_json::json!({"state": "PLANNING"}))
        .map_err(message)?;
    let planner = ConfiguredPlanner::from_env(ProviderKind::Local).map_err(message)?;
    let request = planner
        .prepare_web_form(prompt, &workflow.fields)
        .map_err(message)?;
    run.model_request().map_err(message)?;
    let PlanResponse { data, usage } = tokio::select! {
        () = dash.stopping() => return Err("CANCELLED: máy chủ demo đang dừng.".to_owned()),
        result = request.send() => result.map_err(|error| match error {
            PlannerError::Unsupported => "Qwen chưa tìm được đủ dữ liệu cho các trường bắt buộc. Hãy ghi rõ tên trường và giá trị trong yêu cầu.".to_owned(),
            PlannerError::Transport => "Không kết nối được Qwen local. Hãy kiểm tra llama.cpp trong WSL.".to_owned(),
            other => message(other),
        })?,
    };
    run.record_usage(usage).map_err(message)?;
    Ok(data)
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}
