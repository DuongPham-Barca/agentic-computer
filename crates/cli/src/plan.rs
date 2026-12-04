use std::{
    env::{self, VarError},
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use agentic_browser_cdp::BrowserSession;
use agentic_core::{
    DomObservation,
    replay::{ReplayOptions, ReplayReport},
    workflow::BoundWorkflow,
};
use agentic_planner::{
    DEFAULT_BASE_URL, DEFAULT_LOCAL_BASE_URL, DEFAULT_LOCAL_MODEL, DEFAULT_MODEL, LocalPlanner,
    OpenAiPlanner, Plan, PlanRequest, PlannerError,
};
use clap::{Args, ValueEnum};
use serde_json::json;
use tempfile::NamedTempFile;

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
    let planner = Planner::configured(args.provider)?;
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
    planner: &Planner,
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
    planner: &Planner,
    output: &mut WorkflowOutput,
    browser: &BrowserSession,
    run: &mut Run,
) -> Result<BoundWorkflow, Box<dyn Error>> {
    run.event(json!({ "state": "PLANNING" }))?;
    let observation = browser.observe_form(url).await?;
    let request = planner.prepare(prompt, &observation)?;
    run.model_request()?;
    let Plan { workflow, values } = request.send().await?;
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

pub(crate) enum Planner {
    OpenAi(OpenAiPlanner),
    Local(LocalPlanner),
}

impl Planner {
    pub(crate) fn configured(provider: Provider) -> Result<Self, Box<dyn Error>> {
        match provider {
            Provider::OpenAi => Ok(Self::OpenAi(OpenAiPlanner::new(
                env::var("OPENAI_API_KEY").map_err(|_| PlannerError::MissingApiKey)?,
                &configured("OPENAI_BASE_URL", DEFAULT_BASE_URL)?,
                configured("OPENAI_MODEL", DEFAULT_MODEL)?,
            )?)),
            Provider::Local => Ok(Self::Local(configured_local()?)),
        }
    }

    fn prepare(
        &self,
        prompt: &str,
        observation: &DomObservation,
    ) -> Result<PlanRequest, PlannerError> {
        match self {
            Self::OpenAi(planner) => planner.prepare(prompt, observation),
            Self::Local(planner) => planner.prepare(prompt, observation),
        }
    }
}

pub(crate) fn configured_local() -> Result<LocalPlanner, Box<dyn Error>> {
    Ok(LocalPlanner::new(
        &configured("AGENTIC_LLAMA_BASE_URL", DEFAULT_LOCAL_BASE_URL)?,
        configured("AGENTIC_LLAMA_MODEL", DEFAULT_LOCAL_MODEL)?,
    )?)
}

fn configured(name: &str, default: &str) -> Result<String, VarError> {
    match env::var(name) {
        Err(VarError::NotPresent) => Ok(default.to_owned()),
        value => value,
    }
}

pub(crate) fn publish_workflow(
    output: WorkflowOutput,
    report: &ReplayReport,
    run: &mut Run,
) -> Result<PathBuf, Box<dyn Error>> {
    let path = output.publish().map_err(|error| {
        format!(
            "Receipt {} verified, but workflow could not be saved: {error}",
            report.receipt_id
        )
    })?;
    run.event(json!({ "state": "WORKFLOW_SAVED" }))?;
    Ok(path)
}

pub(crate) struct WorkflowOutput {
    path: PathBuf,
    staged: NamedTempFile,
}

impl WorkflowOutput {
    pub(crate) fn new(path: &Path, audit: Option<&Path>) -> io::Result<Self> {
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

    pub(crate) fn stage(&mut self, workflow: &impl serde::Serialize) -> io::Result<()> {
        serde_json::to_writer_pretty(&mut self.staged, workflow)?;
        writeln!(self.staged)?;
        self.staged.as_file().sync_all()
    }

    fn publish(self) -> io::Result<PathBuf> {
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
