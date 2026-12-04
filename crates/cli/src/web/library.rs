use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
};

use agentic_core::{replay::ReplayReport, web_form::WebWorkflow, workflow::Workflow};
use serde::{Deserialize, Serialize};

const SUFFIX: &str = ".workflow.json";
const AUDITS: &str = ".agentic/runs";

#[derive(Serialize)]
pub(super) struct SavedWorkflow {
    pub(super) id: String,
    #[serde(flatten)]
    pub(super) file: WorkflowFile,
    report: Option<WorkflowReceipt>,
}

#[derive(Serialize)]
pub(super) struct WorkflowFile {
    pub(super) path: PathBuf,
    pub(super) web: Option<WebWorkflow>,
}

#[derive(Deserialize, Serialize)]
struct WorkflowReceipt {
    receipt_id: String,
    model_calls: u8,
}

#[derive(Serialize)]
pub(super) struct WorkflowSummary<'a> {
    id: &'a str,
    target: Option<&'a str>,
}

impl SavedWorkflow {
    pub(super) fn summary(&self) -> WorkflowSummary<'_> {
        WorkflowSummary {
            id: &self.id,
            target: self.file.web.as_ref().map(|web| web.url.as_str()),
        }
    }

    pub(super) fn published(file: WorkflowFile, report: &ReplayReport) -> io::Result<Self> {
        let id = file_id(&file.path)
            .ok_or_else(|| io::Error::other("Tên workflow đã lưu không hợp lệ."))?
            .to_owned();
        Ok(Self {
            id,
            file,
            report: Some(WorkflowReceipt {
                receipt_id: report.receipt_id.clone(),
                model_calls: report.model_calls,
            }),
        })
    }
}

pub(super) fn load(directory: &Path) -> io::Result<BTreeMap<String, SavedWorkflow>> {
    fs::create_dir_all(directory)?;
    let mut workflows = BTreeMap::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let Some(id) =
            file_id(&path).filter(|_| entry.file_type().is_ok_and(|kind| kind.is_file()))
        else {
            continue;
        };
        let workflow = match load_file(id, &path) {
            Ok(workflow) => workflow,
            Err(error) => {
                eprintln!("Không đọc được workflow {id}: {error}");
                continue;
            }
        };
        workflows.insert(id.to_owned(), workflow);
    }
    Ok(workflows)
}

fn file_id(path: &Path) -> Option<&str> {
    let id = path.file_name()?.to_str()?.strip_suffix(SUFFIX)?;
    (!id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
    .then_some(id)
}

fn load_file(id: &str, path: &Path) -> io::Result<SavedWorkflow> {
    let content = fs::read(path)?;
    let web = match serde_json::from_slice::<WebWorkflow>(&content) {
        Ok(web) if web.schema_version == 2 => Some(web),
        _ => {
            serde_json::from_slice::<Workflow>(&content)?;
            None
        }
    };
    Ok(SavedWorkflow {
        id: id.to_owned(),
        file: WorkflowFile {
            path: path.to_owned(),
            web,
        },
        report: saved_receipt(id),
    })
}

fn saved_receipt(id: &str) -> Option<WorkflowReceipt> {
    #[derive(Deserialize)]
    #[serde(tag = "state")]
    enum Event {
        #[serde(rename = "COMPLETED")]
        Completed(WorkflowReceipt),
        #[serde(rename = "WORKFLOW_SAVED")]
        Saved,
        #[serde(other)]
        Other,
    }
    let path = Path::new(AUDITS).join(format!("{id}.jsonl"));
    let mut report = None;
    for line in BufReader::new(File::open(path).ok()?).lines() {
        match serde_json::from_str(&line.ok()?).ok()? {
            Event::Completed(receipt) => report = Some(receipt),
            Event::Saved => return report,
            Event::Other => {}
        }
    }
    None
}
