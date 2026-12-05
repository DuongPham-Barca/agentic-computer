use std::{collections::BTreeMap, env, error::Error, fs, path::PathBuf, time::Duration};

use agentic_browser_cdp::{
    BrowserSession,
    web_form::{WebFormSession, WebFormTarget, confirmation_text, form_url},
};
use agentic_core::replay::ReplayOptions;
use agentic_engine::{
    journal::{DEFAULT_JOURNAL_DIR, Journal},
    library::{LoadedWorkflow, load_workflow_file},
};
use clap::Args;

use crate::{BrowserArgs, run::Run};

#[derive(Args)]
pub(crate) struct ReplayArgs {
    /// URL of the running service-request fixture (required for workflow v1).
    #[arg(long)]
    url: Option<String>,

    /// Path to a workflow JSON v1 or v2 file.
    #[arg(long)]
    workflow: PathBuf,

    /// JSON object with the values for this run.
    #[arg(long)]
    params: PathBuf,

    /// Permit HTTP forms on this explicit 127.0.0.1 port (for workflow v2).
    #[arg(long)]
    allow_local_form: Option<u16>,

    /// New audit JSONL file. Defaults to .agentic/runs/<run-id>.jsonl.
    #[arg(long)]
    audit: Option<PathBuf>,

    /// Directory for the duplicate-submission journal. Defaults to .agentic/web/pending-submissions.
    #[arg(long)]
    journal_dir: Option<PathBuf>,

    /// Maximum time to wait for approval.
    #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..=3600))]
    approval_timeout_secs: u64,

    #[command(flatten)]
    browser: BrowserArgs,
}

pub(crate) async fn run(args: ReplayArgs) -> Result<(), Box<dyn Error>> {
    let loaded = load_workflow_file(&args.workflow)?;
    let parameters: BTreeMap<String, String> =
        serde_json::from_str(&fs::read_to_string(&args.params)?)?;
    let options = ReplayOptions {
        approval_timeout: Duration::from_secs(args.approval_timeout_secs),
        ..ReplayOptions::default()
    };

    match loaded {
        LoadedWorkflow::V1(workflow) => {
            let url = args
                .url
                .as_deref()
                .ok_or("--url is required when replaying a workflow v1 file")?;
            let bound = workflow.bind(parameters)?;
            let journal = open_journal(args.journal_dir)?;
            let mut run = Run::open(args.audit)?;
            let mut browser = BrowserSession::launch(url, args.browser.into()).await?;
            let report = run
                .execute_with_journal(&bound, &mut browser, options, &journal)
                .await;
            let closed = browser.close().await;
            let report = report?;
            closed?;
            run.print(report, None)?;
            Ok(())
        }
        LoadedWorkflow::V2(workflow) => {
            if let Some(url) = args.url.as_deref()
                && url != workflow.url
            {
                return Err(format!(
                    "--url ({url}) does not match workflow v2 URL ({})",
                    workflow.url
                )
                .into());
            }
            let input = workflow.bind(&parameters)?;
            let url = form_url(&workflow.url, args.allow_local_form)?;
            let success_text = confirmation_text(&workflow.success_text)?;
            let journal = open_journal(args.journal_dir)?;
            let mut run = Run::open(args.audit)?;
            let timestamp = run
                .id()
                .rsplit('-')
                .next()
                .ok_or("Thiếu mã lượt chạy.")?
                .to_owned();
            let target = WebFormTarget {
                action: Some(workflow.action.clone()),
                form_id: workflow.form_id.clone(),
                confirmation_mode: workflow.confirmation_mode,
            };
            let mut session = WebFormSession::open_with_target(
                url,
                success_text,
                target,
                timestamp,
                args.browser.into(),
            )
            .await?;
            let contract = session.require_contract(&workflow);
            if let Err(error) = contract {
                let _ = session.close().await;
                let _ = run.stopped("CONTRACT_CHANGED");
                return Err(error.into());
            }
            let report = run
                .execute_with_journal(input, &mut session, options, &journal)
                .await;
            let closed = session.close().await;
            let report = report?;
            closed?;
            run.print(report, None)?;
            Ok(())
        }
    }
}

fn open_journal(override_dir: Option<PathBuf>) -> std::io::Result<Journal> {
    let dir = override_dir
        .or_else(|| env::var_os("AGENTIC_JOURNAL_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_JOURNAL_DIR));
    Journal::open(dir)
}
