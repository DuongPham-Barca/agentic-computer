use std::{collections::BTreeMap, error::Error, fs, path::PathBuf, time::Duration};

use agentic_browser_cdp::BrowserSession;
use agentic_core::{replay::ReplayOptions, workflow::Workflow};
use clap::Args;

use crate::{BrowserArgs, run::Run};

#[derive(Args)]
pub(crate) struct ReplayArgs {
    /// URL of the running service-request fixture.
    #[arg(long)]
    url: String,

    /// Path to a workflow JSON v1 file.
    #[arg(long)]
    workflow: PathBuf,

    /// JSON object with the values for this run.
    #[arg(long)]
    params: PathBuf,

    /// New audit JSONL file. Defaults to .agentic/runs/<run-id>.jsonl.
    #[arg(long)]
    audit: Option<PathBuf>,

    /// Maximum time to wait for approval.
    #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..=3600))]
    approval_timeout_secs: u64,

    #[command(flatten)]
    browser: BrowserArgs,
}

pub(crate) async fn run(args: ReplayArgs) -> Result<(), Box<dyn Error>> {
    let workflow: Workflow = serde_json::from_str(&fs::read_to_string(&args.workflow)?)?;
    let parameters: BTreeMap<String, String> =
        serde_json::from_str(&fs::read_to_string(&args.params)?)?;
    let workflow = workflow.bind(parameters)?;
    let mut run = Run::open(args.audit)?;
    let mut browser = BrowserSession::launch(&args.url, args.browser.into()).await?;
    let options = ReplayOptions {
        approval_timeout: Duration::from_secs(args.approval_timeout_secs),
        ..ReplayOptions::default()
    };
    let report = run.execute(&workflow, &mut browser, options).await;
    let closed = browser.close().await;
    let report = report?;
    closed?;
    run.print(report, None)?;
    Ok(())
}
