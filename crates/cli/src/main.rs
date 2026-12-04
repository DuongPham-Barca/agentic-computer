mod plan;
mod replay;
mod run;
mod web;

use std::{env, error::Error, path::PathBuf, process::ExitCode};

use agentic_browser_cdp::{BrowserOptions, BrowserSession};
use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    version,
    about = "Plan, inspect or replay the local Agentic Computer fixture"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Open the fixture and print the form observation as JSON.
    Probe {
        url: String,
        #[command(flatten)]
        browser: BrowserArgs,
    },
    /// Replay a workflow with new parameter values and a fresh approval.
    Replay(replay::ReplayArgs),
    /// Plan from a natural-language request and save the verified workflow.
    Plan(plan::PlanArgs),
    /// Open a loopback dashboard for local Qwen planning and workflow replay.
    Web(web::WebArgs),
}

#[derive(Args)]
struct BrowserArgs {
    /// Override the Chrome or Chromium executable. Also reads CHROMIUM_BIN.
    #[arg(long)]
    chrome: Option<PathBuf>,

    /// Open a visible browser window.
    #[arg(long)]
    headed: bool,
}

impl From<BrowserArgs> for BrowserOptions {
    fn from(args: BrowserArgs) -> Self {
        Self {
            chrome_executable: args
                .chrome
                .or_else(|| env::var_os("CHROMIUM_BIN").map(Into::into)),
            headed: args.headed,
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match execute(Cli::parse().command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn execute(command: Command) -> Result<(), Box<dyn Error>> {
    match command {
        Command::Probe { url, browser } => {
            let session = BrowserSession::launch(&url, browser.into()).await?;
            let observation = session.observe_form(&url).await;
            let closed = session.close().await;
            let observation = observation?;
            closed?;
            println!("{}", serde_json::to_string_pretty(&observation)?);
            Ok(())
        }
        Command::Replay(args) => replay::run(args).await,
        Command::Plan(args) => plan::run(args).await,
        Command::Web(args) => web::serve(args).await,
    }
}
