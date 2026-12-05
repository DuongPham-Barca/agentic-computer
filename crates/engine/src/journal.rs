use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use agentic_core::replay::ApprovalRequest;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use url::Url;

const SUFFIX: &str = ".json";

pub const DEFAULT_JOURNAL_DIR: &str = ".agentic/web/pending-submissions";

pub const DUPLICATE: &str =
    "Trùng dữ liệu với lượt chưa xác minh trước đó. Hãy đối chiếu bên website trước khi gửi lại.";

pub struct Journal {
    directory: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Submission {
    #[serde(default)]
    pub id: String,
    pub run_id: String,
    pub origin: String,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Pending,
    OutcomeUnknown,
}

pub struct Reservation {
    path: PathBuf,
    record: Submission,
}

impl Journal {
    pub fn open(directory: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&directory)?;
        sync_directory(directory.parent().unwrap_or(Path::new(".")))?;
        Ok(Self { directory })
    }

    pub fn open_default() -> io::Result<Self> {
        Self::open(PathBuf::from(DEFAULT_JOURNAL_DIR))
    }

    pub fn contains(&self, request: &ApprovalRequest) -> io::Result<bool> {
        self.path(request)?.try_exists()
    }

    pub fn reserve(&self, request: &ApprovalRequest, run_id: &str) -> io::Result<Reservation> {
        let (id, path) = self.id_and_path(request)?;
        let origin = Url::parse(&request.destination)
            .map_err(io::Error::other)?
            .origin()
            .ascii_serialization();
        let record = Submission {
            id,
            run_id: run_id.to_owned(),
            origin,
            status: Status::Pending,
        };
        self.stage(&record)?
            .persist_noclobber(&path)
            .map_err(|failure| failure.error)?;
        sync_directory(&self.directory)?;
        Ok(Reservation { path, record })
    }

    pub fn finish(&self, mut entry: Reservation, unknown: bool) -> io::Result<()> {
        if unknown {
            entry.record.status = Status::OutcomeUnknown;
            self.stage(&entry.record)?
                .persist(&entry.path)
                .map_err(|failure| failure.error)?;
        } else {
            fs::remove_file(entry.path)?;
        }
        sync_directory(&self.directory)
    }

    pub fn list(&self, active: Option<&Reservation>) -> io::Result<Vec<Submission>> {
        let mut records = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let path = entry.path();
            let Some(stem) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(SUFFIX))
                .filter(|id| valid_submission_id(id))
            else {
                continue;
            };
            if active.is_some_and(|record| record.path == path) {
                continue;
            }
            // Another process may finish a request between listing and opening it.
            let file = match File::open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            let mut submission: Submission = serde_json::from_reader(file)?;
            if submission.id.is_empty() {
                submission.id = stem.to_owned();
            }
            records.push(submission);
        }
        records.sort_by(|left, right| right.run_id.cmp(&left.run_id));
        Ok(records)
    }

    /// Explicitly release a pending or `OUTCOME_UNKNOWN` journal lock after the user has
    /// verified the outcome on the target website. Returns the reconciled metadata so the
    /// caller can write an audit record.
    pub fn reconcile(&self, id: &str) -> io::Result<Submission> {
        if !valid_submission_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Mã lượt gửi cần đối chiếu không hợp lệ.",
            ));
        }
        let path = self.directory.join(format!("{id}{SUFFIX}"));
        let file = File::open(&path)?;
        let mut submission: Submission = serde_json::from_reader(file)?;
        if submission.id.is_empty() {
            submission.id = id.to_owned();
        }
        fs::remove_file(&path)?;
        sync_directory(&self.directory)?;
        Ok(submission)
    }

    fn id_and_path(&self, request: &ApprovalRequest) -> io::Result<(String, PathBuf)> {
        let fields: BTreeMap<&str, &str> = if request.fields.is_empty() {
            BTreeMap::from([
                ("name", request.name.as_str()),
                ("description", request.description.as_str()),
            ])
        } else {
            request
                .fields
                .iter()
                .filter(|field| !field.hidden)
                .map(|field| (field.name.as_str(), field.value.as_str()))
                .collect()
        };
        let input = serde_json::to_vec(&(&request.destination, fields))?;
        let id = format!("{:x}", Sha256::digest(input));
        let path = self.directory.join(format!("{id}{SUFFIX}"));
        Ok((id, path))
    }

    fn path(&self, request: &ApprovalRequest) -> io::Result<PathBuf> {
        Ok(self.id_and_path(request)?.1)
    }

    fn stage(&self, record: &Submission) -> io::Result<NamedTempFile> {
        let mut staged = NamedTempFile::new_in(&self.directory)?;
        serde_json::to_writer(&mut staged, record)?;
        staged.as_file().sync_all()?;
        Ok(staged)
    }
}

fn valid_submission_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(unix)]
fn sync_directory(directory: &Path) -> io::Result<()> {
    File::open(directory)?.sync_all()
}

#[cfg(not(unix))]
fn sync_directory(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentic_core::replay::ApprovalField;

    fn approval(name: &str, token: &str) -> ApprovalRequest {
        ApprovalRequest {
            destination: "https://example.org/submit".to_owned(),
            request_id: String::new(),
            name: String::new(),
            description: String::new(),
            fields: vec![
                ApprovalField {
                    name: "contact".to_owned(),
                    label: "Contact".to_owned(),
                    value: name.to_owned(),
                    hidden: false,
                },
                ApprovalField {
                    name: "token".to_owned(),
                    label: "Token".to_owned(),
                    value: token.to_owned(),
                    hidden: true,
                },
            ],
        }
    }

    #[test]
    fn pending_and_unknown_reservations_survive_reopen_and_can_be_reconciled() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("journal");
        let original = approval("Test payload", "first token");
        let duplicate = approval("Test payload", "fresh token");
        let different = approval("New payload", "fresh token");
        let journal = Journal::open(path.clone()).unwrap();
        let reserved = journal.reserve(&original, "1-100").unwrap();

        let reopened = Journal::open(path.clone()).unwrap();
        assert!(reopened.contains(&duplicate).unwrap());
        assert!(
            matches!(reopened.reserve(&duplicate, "2-100"), Err(error) if error.kind() == io::ErrorKind::AlreadyExists)
        );
        assert!(matches!(
            reopened.list(None).unwrap().as_slice(),
            [Submission {
                status: Status::Pending,
                ..
            }]
        ));
        assert!(!reopened.contains(&different).unwrap());

        journal.finish(reserved, true).unwrap();
        let reopened = Journal::open(path).unwrap();
        let unresolved = reopened.list(None).unwrap();
        assert_eq!(unresolved.len(), 1);
        assert_eq!(unresolved[0].status, Status::OutcomeUnknown);
        assert_eq!(unresolved[0].id.len(), 64);
        assert!(reopened.contains(&duplicate).unwrap());
        let json = fs::read_to_string(reopened.path(&original).unwrap()).unwrap();
        assert!(!json.contains("Test payload") && !json.contains("first token"));

        // Invalid IDs (path traversal) must be rejected.
        assert!(matches!(
            reopened.reconcile("../etc/passwd"),
            Err(error) if error.kind() == io::ErrorKind::InvalidInput
        ));

        // Explicit reconciliation releases the lock and returns the metadata.
        let reconciled = reopened.reconcile(&unresolved[0].id).unwrap();
        assert_eq!(reconciled.run_id, "1-100");
        assert_eq!(reconciled.status, Status::OutcomeUnknown);
        assert!(!reopened.contains(&duplicate).unwrap());
        assert!(reopened.list(None).unwrap().is_empty());

        let successful = reopened.reserve(&different, "3-100").unwrap();
        reopened.finish(successful, false).unwrap();
        assert!(!reopened.contains(&different).unwrap());
    }
}
