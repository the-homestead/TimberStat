use std::path::PathBuf;

use crate::runner::ProcessOutcome;

/// Result type for archive operations.
pub type ArchiveResult<T> = Result<T, ArchiveError>;

/// Failures encountered during archive work.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ArchiveError {
    /// The archive format is unsupported by any installed handler.
    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),

    /// No handler is available for this format (or any format in the message).
    #[error("no handler: {0}")]
    NoHandler(String),

    /// The configured preferred handler is not available on this host.
    #[error("the preferred handler {0} is not available on this host")]
    PreferredHandlerMissing(String),

    /// The preferred-handler id in settings does not name a known family.
    #[error("unknown archive handler id: {0}")]
    UnknownHandler(String),

    /// A handler invocation failed: `code` is None when the process could not
    /// be started; `stderr` carries the handler's diagnostic.
    #[error("handler {handler} failed (exit code {code:?}): {stderr}")]
    HandlerFailed {
        handler: String,
        code: Option<i32>,
        stderr: String,
    },

    /// The handler did not finish within the allowed time.
    #[error("handler {0} timed out")]
    Timeout(String),

    /// Cancellation was requested before the operation finished.
    #[error("cancelled")]
    Cancelled,

    /// The archive is password protected, or the supplied password was wrong.
    /// Callers should prompt and retry with `ExtractOptions::password`.
    #[error("the archive needs a password or the password is wrong: {0}")]
    PasswordRequired(String),

    /// Multi‑volume archives are not supported by the selected handler.
    #[error("multi‑volume archives are not supported: {0}")]
    MultiVolume(String),

    /// An entry inside the archive would escape the destination (path traversal),
    /// or a selection value is unsafe to hand to a handler.
    #[error("unsafe archive entry: {0}")]
    UnsafeEntry(String),

    /// Generic I/O error around a path.
    #[error("i/o error at {path}: {detail}")]
    Io { path: PathBuf, detail: String },

    /// No archive format matched the file name.
    #[error("unknown archive format for {0}")]
    UnknownFormat(PathBuf),

    /// The archive has no extractable entries.
    #[error("the archive has no entries")]
    EmptyArchive,

    /// The requested operation is not supported for this format/handler.
    #[error("unsupported operation: {0}")]
    Unsupported(String),

    /// Extraction would replace files that already exist. Nothing was written;
    /// retry with `OverwritePolicy::Overwrite` or `Skip` once the user chooses.
    #[error("{} file(s) already exist in the destination", .0.len())]
    WouldOverwrite(Vec<PathBuf>),

    /// `create` was asked to write over an archive that already exists.
    #[error("{0} already exists; add to it instead of creating it")]
    ArchiveExists(PathBuf),
}

/// Phrases that handlers print when a password is missing or wrong. Matched
/// case-insensitively against stdout and stderr together, because 7-Zip prints
/// its prompt and some of its errors on stdout.
const PASSWORD_MARKERS: &[&str] = &[
    "wrong password",
    "incorrect password",
    "password is incorrect",
    "enter password",
    "cannot open encrypted",
    "can not open encrypted",
    "need password",
    "password required",
];

impl ArchiveError {
    pub fn io_error(path: impl Into<PathBuf>, error: std::io::Error) -> Self {
        ArchiveError::Io {
            path: path.into(),
            detail: error.to_string(),
        }
    }

    pub fn handler_failed(
        handler: impl Into<String>,
        code: Option<i32>,
        stderr: impl Into<String>,
    ) -> Self {
        ArchiveError::HandlerFailed {
            handler: handler.into(),
            code,
            stderr: stderr.into(),
        }
    }

    /// Map a finished handler run that did not succeed onto a typed error.
    /// Timeouts and cancellations are reported as such, never as exit codes.
    pub fn from_outcome(handler: &str, outcome: &ProcessOutcome) -> Self {
        if outcome.cancelled {
            return ArchiveError::Cancelled;
        }
        if outcome.timed_out {
            return ArchiveError::Timeout(handler.to_owned());
        }
        if let Some(line) = password_line(&outcome.stdout, &outcome.stderr) {
            return ArchiveError::PasswordRequired(line);
        }
        ArchiveError::handler_failed(handler, outcome.status, diagnostic(outcome))
    }

    /// True when the handler says a password is missing or wrong.
    pub fn is_password_failure(&self) -> bool {
        matches!(self, ArchiveError::PasswordRequired(_))
    }
}

fn password_line(stdout: &str, stderr: &str) -> Option<String> {
    stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            PASSWORD_MARKERS.iter().any(|marker| lower.contains(marker))
        })
        .map(str::to_owned)
}

/// Best single diagnostic: stderr when it has text, otherwise the last lines
/// of stdout (7-Zip reports its errors there).
fn diagnostic(outcome: &ProcessOutcome) -> String {
    let stderr = outcome.stderr.trim();
    if !stderr.is_empty() {
        return stderr.to_owned();
    }
    let lines: Vec<&str> = outcome
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let start = lines.len().saturating_sub(5);
    lines[start..].join("\n")
}
