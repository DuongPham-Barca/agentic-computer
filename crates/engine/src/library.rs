use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
};

use agentic_core::{replay::ReplayReport, web_form::WebWorkflow, workflow::Workflow};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

const SUFFIX: &str = ".workflow.json";
const METADATA_FILE: &str = "metadata.json";

pub const DEFAULT_WORKFLOWS_DIR: &str = ".agentic/web/workflows";
pub const DEFAULT_AUDITS_DIR: &str = ".agentic/runs";

#[derive(Clone, Debug, Serialize)]
pub struct SavedWorkflow {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(flatten)]
    pub file: WorkflowFile,
    pub report: Option<WorkflowReceipt>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkflowFile {
    pub path: PathBuf,
    pub web: Option<WebWorkflow>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WorkflowReceipt {
    pub receipt_id: String,
    pub model_calls: u8,
}

#[derive(Serialize)]
pub struct WorkflowSummary<'a> {
    pub id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<&'a str>,
    pub target: Option<&'a str>,
}

#[derive(Debug)]
pub enum LoadedWorkflow {
    V1(Workflow),
    V2(WebWorkflow),
}

#[derive(Default, Deserialize, Serialize)]
struct LibraryMetadata {
    #[serde(default)]
    names: BTreeMap<String, String>,
}

impl SavedWorkflow {
    pub fn summary(&self) -> WorkflowSummary<'_> {
        WorkflowSummary {
            id: &self.id,
            display_name: self.display_name.as_deref(),
            target: self.file.web.as_ref().map(|web| web.url.as_str()),
        }
    }

    pub fn published(file: WorkflowFile, report: &ReplayReport) -> io::Result<Self> {
        let id = file_id(&file.path)
            .ok_or_else(|| io::Error::other("Tên workflow đã lưu không hợp lệ."))?
            .to_owned();
        Ok(Self {
            id,
            display_name: None,
            file,
            report: Some(WorkflowReceipt {
                receipt_id: report.receipt_id.clone(),
                model_calls: report.model_calls,
            }),
        })
    }
}

#[derive(Clone, Debug)]
pub struct WorkflowLibrary {
    workflows_dir: PathBuf,
    audits_dir: PathBuf,
}

impl WorkflowLibrary {
    pub fn new(workflows_dir: PathBuf, audits_dir: PathBuf) -> Self {
        Self {
            workflows_dir,
            audits_dir,
        }
    }

    pub fn default_workspace() -> Self {
        Self::new(
            PathBuf::from(DEFAULT_WORKFLOWS_DIR),
            PathBuf::from(DEFAULT_AUDITS_DIR),
        )
    }

    pub fn workflows_dir(&self) -> &Path {
        &self.workflows_dir
    }

    pub fn workflow_path(&self, id: &str) -> io::Result<PathBuf> {
        if !valid_workflow_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Mã workflow không hợp lệ.",
            ));
        }
        Ok(self.workflows_dir.join(format!("{id}{SUFFIX}")))
    }

    pub fn load(&self) -> io::Result<BTreeMap<String, SavedWorkflow>> {
        fs::create_dir_all(&self.workflows_dir)?;
        let metadata = self.load_metadata()?;
        let mut workflows = BTreeMap::new();
        for entry in fs::read_dir(&self.workflows_dir)? {
            let entry = entry?;
            let path = entry.path();
            let Some(id) =
                file_id(&path).filter(|_| entry.file_type().is_ok_and(|kind| kind.is_file()))
            else {
                continue;
            };
            let workflow = match self.load_file(id, &path, metadata.names.get(id).cloned()) {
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

    /// Rename a saved workflow by updating its sidecar display name without altering the
    /// underlying strict v1/v2 workflow JSON schema. Passing a blank name clears the alias.
    pub fn rename(&self, id: &str, display_name: &str) -> io::Result<Option<String>> {
        let path = self.workflow_path(id)?;
        if !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Không tìm thấy workflow trong thư viện.",
            ));
        }
        let cleaned = display_name.trim();
        if cleaned.chars().count() > 120 || cleaned.chars().any(char::is_control) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Tên hiển thị phải từ 0 đến 120 ký tự và không chứa ký tự điều khiển.",
            ));
        }
        let mut metadata = self.load_metadata()?;
        let saved = if cleaned.is_empty() {
            metadata.names.remove(id);
            None
        } else {
            let owned = cleaned.to_owned();
            metadata.names.insert(id.to_owned(), owned.clone());
            Some(owned)
        };
        self.save_metadata(&metadata)?;
        Ok(saved)
    }

    /// Delete a saved workflow file and its display-name metadata entry.
    pub fn delete(&self, id: &str) -> io::Result<()> {
        let path = self.workflow_path(id)?;
        fs::remove_file(&path)?;
        let mut metadata = self.load_metadata()?;
        if metadata.names.remove(id).is_some() {
            self.save_metadata(&metadata)?;
        }
        Ok(())
    }

    fn load_file(
        &self,
        id: &str,
        path: &Path,
        display_name: Option<String>,
    ) -> io::Result<SavedWorkflow> {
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
            display_name,
            file: WorkflowFile {
                path: path.to_owned(),
                web,
            },
            report: self.saved_receipt(id),
        })
    }

    fn saved_receipt(&self, id: &str) -> Option<WorkflowReceipt> {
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
        let path = self.audits_dir.join(format!("{id}.jsonl"));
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

    fn metadata_path(&self) -> PathBuf {
        self.workflows_dir.join(METADATA_FILE)
    }

    fn load_metadata(&self) -> io::Result<LibraryMetadata> {
        let path = self.metadata_path();
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(LibraryMetadata::default()),
            Err(error) => Err(error),
        }
    }

    fn save_metadata(&self, metadata: &LibraryMetadata) -> io::Result<()> {
        fs::create_dir_all(&self.workflows_dir)?;
        let mut staged = NamedTempFile::new_in(&self.workflows_dir)?;
        serde_json::to_writer_pretty(&mut staged, metadata)?;
        staged.as_file().sync_all()?;
        staged
            .persist(self.metadata_path())
            .map_err(|failure| failure.error)?;
        Ok(())
    }
}

/// Load a workflow file as either v2 (`WebWorkflow`) or v1 (`Workflow`).
///
/// Preserves exact v1 deserialization and `schema_version` validation errors so invalid v1
/// files (such as a v1 workflow mutated to `schema_version: 2`) still report their exact reason.
pub fn load_workflow_file(path: &Path) -> Result<LoadedWorkflow, String> {
    let content = fs::read(path).map_err(|error| error.to_string())?;
    if let Ok(web) = serde_json::from_slice::<WebWorkflow>(&content)
        && web.schema_version == 2
    {
        return Ok(LoadedWorkflow::V2(web));
    }
    let workflow: Workflow = serde_json::from_slice(&content).map_err(|error| error.to_string())?;
    Ok(LoadedWorkflow::V1(workflow))
}

pub fn file_id(path: &Path) -> Option<&str> {
    let id = path.file_name()?.to_str()?.strip_suffix(SUFFIX)?;
    valid_workflow_id(id).then_some(id)
}

pub fn valid_workflow_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentic_core::web_form::{ConfirmationMode, WebField};

    #[test]
    fn library_supports_load_rename_delete_and_rejects_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let workflows_dir = dir.path().join("workflows");
        let audits_dir = dir.path().join("audits");
        fs::create_dir_all(&workflows_dir).unwrap();
        fs::create_dir_all(&audits_dir).unwrap();

        let v1_path = workflows_dir.join("run-1.workflow.json");
        fs::write(
            &v1_path,
            serde_json::to_vec_pretty(&Workflow::service_request()).unwrap(),
        )
        .unwrap();

        let v2 = WebWorkflow {
            schema_version: 2,
            url: "https://example.org/contact".to_owned(),
            action: "https://example.org/contact".to_owned(),
            form_id: None,
            success_text: "Cảm ơn bạn".to_owned(),
            confirmation_mode: ConfirmationMode::Exact,
            fields: vec![WebField {
                name: "email".to_owned(),
                label: "Email".to_owned(),
                kind: "email".to_owned(),
                required: true,
                choices: Vec::new(),
            }],
        };
        let v2_path = workflows_dir.join("run-2.workflow.json");
        fs::write(&v2_path, serde_json::to_vec_pretty(&v2).unwrap()).unwrap();

        let library = WorkflowLibrary::new(workflows_dir, audits_dir);
        let loaded = library.load().unwrap();
        assert_eq!(loaded.len(), 2);
        assert!(loaded["run-1"].file.web.is_none());
        assert!(loaded["run-2"].file.web.is_some());

        let renamed = library.rename("run-2", "Form liên hệ đối tác").unwrap();
        assert_eq!(renamed.as_deref(), Some("Form liên hệ đối tác"));
        let reloaded = library.load().unwrap();
        assert_eq!(
            reloaded["run-2"].display_name.as_deref(),
            Some("Form liên hệ đối tác")
        );

        // Path traversal must fail safely.
        assert!(matches!(
            library.delete("../escape"),
            Err(error) if error.kind() == io::ErrorKind::InvalidInput
        ));

        library.delete("run-2").unwrap();
        assert!(!v2_path.exists());
        let after_delete = library.load().unwrap();
        assert_eq!(after_delete.len(), 1);
        assert!(after_delete.contains_key("run-1"));
    }

    #[test]
    fn load_workflow_file_distinguishes_v2_and_preserves_v1_schema_errors() {
        let dir = tempfile::tempdir().unwrap();
        let v2_path = dir.path().join("v2.json");
        let v2 = WebWorkflow {
            schema_version: 2,
            url: "https://example.org/contact".to_owned(),
            action: "https://example.org/contact".to_owned(),
            form_id: None,
            success_text: "Cảm ơn bạn".to_owned(),
            confirmation_mode: ConfirmationMode::Exact,
            fields: vec![WebField {
                name: "email".to_owned(),
                label: "Email".to_owned(),
                kind: "email".to_owned(),
                required: true,
                choices: Vec::new(),
            }],
        };
        fs::write(&v2_path, serde_json::to_vec_pretty(&v2).unwrap()).unwrap();
        assert!(matches!(
            load_workflow_file(&v2_path).unwrap(),
            LoadedWorkflow::V2(_)
        ));

        let bad_v1_path = dir.path().join("bad_v1.json");
        let mut bad_v1 = serde_json::to_value(Workflow::service_request()).unwrap();
        bad_v1["schema_version"] = serde_json::json!(2);
        fs::write(&bad_v1_path, bad_v1.to_string()).unwrap();
        let LoadedWorkflow::V1(workflow) = load_workflow_file(&bad_v1_path).unwrap() else {
            panic!("mutated v1 workflow must not be treated as v2");
        };
        let err = workflow
            .bind(BTreeMap::from([
                ("requester".to_owned(), "An".to_owned()),
                ("message".to_owned(), "Test".to_owned()),
            ]))
            .unwrap_err()
            .to_string();
        assert!(err.contains("unsupported workflow schema version 2"));
    }
}
