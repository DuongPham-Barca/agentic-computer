use std::{error::Error, path::PathBuf};

use agentic_browser_cdp::BrowserSession;
use agentic_core::{
    replay::{ReplayOptions, ReplayReport},
    workflow::BoundWorkflow,
};
use agentic_engine::audit::{WorkflowOutput, publish_workflow as publish_session_workflow};
use agentic_planner::{ConfiguredPlanner, LlmPlanner, Plan, PlanResponse, ProviderKind};
use clap::{Args, ValueEnum};
use serde_json::json;

use crate::{
    BrowserArgs,
    run::{Run, cancellation},
};

#[derive(Args)]
pub(crate) struct PlanArgs {
    /// URL of the running service-request fixture.
    #[arg(long)]
    url: String,

    /// Natural-language support request, including the name and description.
    #[arg(long)]
    request: String,

    /// Use OpenAI or the local llama.cpp server.
    #[arg(long, value_enum, default_value = "openai")]
    provider: Provider,

    /// New workflow JSON file, saved after the receipt is verified.
    #[arg(long)]
    workflow_out: PathBuf,

    /// New audit JSONL file. Defaults to .agentic/runs/<run-id>.jsonl.
    #[arg(long)]
    audit: Option<PathBuf>,

    #[command(flatten)]
    browser: BrowserArgs,
}

pub(crate) async fn run(args: PlanArgs) -> Result<(), Box<dyn Error>> {
    let planner = ConfiguredPlanner::from_env(args.provider.into())?;
    let mut output = WorkflowOutput::new(&args.workflow_out, args.audit.as_deref())?;
    let mut run = Run::open(args.audit)?;
    let mut browser = BrowserSession::launch(&args.url, args.browser.into()).await?;
    let result = plan_and_execute(
        &args.url,
        &args.request,
        &planner,
        &mut output,
        &mut browser,
        &mut run,
    )
    .await;
    let closed = browser.close().await;
    let report = result?;
    let path = publish_workflow(output, &report, &mut run)?;
    run.print(report, Some(&path))?;
    closed?;
    Ok(())
}

async fn plan_and_execute(
    url: &str,
    prompt: &str,
    planner: &ConfiguredPlanner,
    output: &mut WorkflowOutput,
    browser: &mut BrowserSession,
    run: &mut Run,
) -> Result<ReplayReport, Box<dyn Error>> {
    let plan = tokio::select! {
        () = cancellation() => {
            let _ = run.stopped("CANCELLED");
            return Err("CANCELLED: planning stopped".into());
        }
        result = prepare_workflow(url, prompt, planner, output, browser, run) => result,
    };
    let plan = match plan {
        Ok(plan) => plan,
        Err(error) => {
            let _ = run.stopped("PLANNER_ERROR");
            return Err(error);
        }
    };
    Ok(run
        .execute(&plan, browser, ReplayOptions::default())
        .await?)
}

pub(crate) async fn prepare_workflow(
    url: &str,
    prompt: &str,
    planner: &ConfiguredPlanner,
    output: &mut WorkflowOutput,
    browser: &BrowserSession,
    run: &mut Run,
) -> Result<BoundWorkflow, Box<dyn Error>> {
    run.event(json!({ "state": "PLANNING" }))?;
    let observation = browser.observe_form(url).await?;
    let request = planner.prepare_service_request(prompt, &observation)?;
    run.model_request()?;
    let PlanResponse {
        data: Plan { workflow, values },
        usage,
    } = request.send().await?;
    run.record_usage(usage)?;
    let bound = workflow.bind(values)?;
    output.stage(&workflow)?;
    Ok(bound)
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Provider {
    #[value(name = "openai")]
    OpenAi,
    Local,
}

impl From<Provider> for ProviderKind {
    fn from(provider: Provider) -> Self {
        match provider {
            Provider::OpenAi => Self::OpenAi,
            Provider::Local => Self::Local,
        }
    }
}

pub(crate) fn publish_workflow(
    output: WorkflowOutput,
    report: &ReplayReport,
    run: &mut Run,
) -> Result<PathBuf, Box<dyn Error>> {
    publish_session_workflow(output, report, run.inner_mut()).map_err(Into::into)
}
