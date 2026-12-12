//! Engine errors. Messages are written for the agent calling the tool: say what was wrong and what to do.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// Assembly contract refusals are already complete, stable messages.
    Assembly(String),
    /// A referenced object (sketch, feature, body, parameter, file) does not exist.
    NotFound(String),
    /// The request itself is invalid (bad name, wrong kind of object, missing body to cut, ...).
    Invalid(String),
    /// An expression did not evaluate.
    Expr(String),
    /// Reading or writing a file failed.
    Io(String),
    /// The native session failed to honor an internal invariant.
    Internal(String),
    /// The model did not rebuild; the operation was rolled back. One line per failing node.
    Rebuild(Vec<String>),
    /// The operation is not ported to QymCAD 0.2 yet.
    NotPorted(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Preserve the original failure without implying its rollback succeeded.
    pub fn rollback_failed(cause: impl fmt::Display, rollback: &Self) -> Self {
        let cause = cause.to_string().replacen("the model did not rebuild (operation rolled back):", "the model did not rebuild:", 1);
        Self::Internal(format!("rollback failed: {rollback}. Original failure: {cause}"))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Assembly(s) => write!(f, "{s}"),
            Error::NotFound(s) => write!(f, "not found: {s}"),
            Error::Invalid(s) => write!(f, "invalid request: {s}"),
            Error::Expr(s) => write!(f, "expression error: {s}"),
            Error::Io(s) => write!(f, "i/o error: {s}"),
            Error::Internal(s) => write!(f, "internal error: {s}"),
            Error::Rebuild(lines) => {
                // A node can be reported by more than one pass of the same rebuild; say each line once.
                let mut unique: Vec<&String> = Vec::new();
                for line in lines {
                    if !unique.contains(&line) {
                        unique.push(line);
                    }
                }
                write!(
                    f,
                    "the model did not rebuild (operation rolled back): {}",
                    unique.iter().map(|l| l.as_str()).collect::<Vec<_>>().join("; ")
                )
            }
            Error::NotPorted(name) => {
                write!(f, "`{name}` is not available yet: this build is a QymCAD 0.2 port in progress")
            }
        }
    }
}

impl std::error::Error for Error {}
