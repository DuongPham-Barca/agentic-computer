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

pub(super) const DUPLICATE: &str =
    "Trùng dữ liệu với lượt chưa xác minh trước đó. Hãy đối chiếu bên website trước khi gửi lại.";

pub(super) struct Journal {
    directory: PathBuf,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Submission {
    pub(super) run_id: String,
    origin: String,
    status: Status,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Status {
    Pending,
    OutcomeUnknown,
}

pub(super) struct Reservation {
    path: PathBuf,
    record: Submission,
}

impl Journal {
    pub(super) fn open(directory: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&directory)?;
        sync_directory(directory.parent().unwrap_or(Path::new(".")))?;
        Ok(Self { directory })
    }

    pub(super) fn contains(&self, request: &ApprovalRequest) -> io::Result<bool> {
        self.path(request)?.try_exists()
    }

    pub(super) fn reserve(
        &self,
        request: &ApprovalRequest,
        run_id: &str,
    ) -> io::Result<Reservation> {
        let path = self.path(request)?;
        let origin = Url::parse(&request.destination)
            .map_err(io::Error::other)?
            .origin()
            .ascii_serialization();
        let record = Submission {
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

    pub(super) fn finish(&self, mut entry: Reservation, unknown: bool) -> io::Result<()> {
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

    pub(super) fn list(&self, active: Option<&Reservation>) -> io::Result<Vec<Submission>> {
        let mut records = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("json")
                || active.is_some_and(|record| record.path == path)
            {
                continue;
            }
            // Another dashboard process may finish a request between listing and opening it.
            let file = match File::open(path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            records.push(serde_json::from_reader::<_, Submission>(file)?);
        }
        records.sort_by(|left, right| right.run_id.cmp(&left.run_id));
        Ok(records)
    }

    fn path(&self, request: &ApprovalRequest) -> io::Result<PathBuf> {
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
        let fingerprint = Sha256::digest(input);
        Ok(self.directory.join(format!("{fingerprint:x}{SUFFIX}")))
    }

    fn stage(&self, record: &Submission) -> io::Result<NamedTempFile> {
        let mut staged = NamedTempFile::new_in(&self.directory)?;
        serde_json::to_writer(&mut staged, record)?;
        staged.as_file().sync_all()?;
        Ok(staged)
    }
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
    fn pending_and_unknown_reservations_survive_opening_the_journal_again() {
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
        assert!(matches!(
            reopened.list(None).unwrap().as_slice(),
            [Submission {
                status: Status::OutcomeUnknown,
                ..
            }]
        ));
        assert!(reopened.contains(&duplicate).unwrap());
        let json = fs::read_to_string(reopened.path(&original).unwrap()).unwrap();
        assert!(!json.contains("Test payload") && !json.contains("first token"));

        let successful = reopened.reserve(&different, "3-100").unwrap();
        reopened.finish(successful, false).unwrap();
        assert!(!reopened.contains(&different).unwrap());
    }
}
