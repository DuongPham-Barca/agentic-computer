//! Shared UI-agnostic execution engine services for Agentic Computer CLI and Desktop App.

pub mod audit;
pub mod journal;
pub mod library;
pub mod timestamp;

use std::{io, path::PathBuf};

use audit::RunSession;
use journal::{Journal, Submission};

/// Reconcile an unresolved journal entry (`PENDING` or `OUTCOME_UNKNOWN`) and write a
/// `JOURNAL_RECONCILED` audit event before returning the released submission record.
pub fn reconcile_journal_entry(
    journal: &Journal,
    submission_id: &str,
    audit_path: Option<PathBuf>,
) -> io::Result<Submission> {
    let mut run = RunSession::open(audit_path)?;
    let submission = journal.reconcile(submission_id)?;
    run.reconciled_journal(&submission)?;
    Ok(submission)
}
