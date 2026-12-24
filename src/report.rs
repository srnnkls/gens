//! An error Nickel raises, or gens about a value Nickel read: its text, and what it says at which
//! places of which files.

use std::fmt;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

/// An error with the places it points at.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Report {
    /// The error as printed, with the lines it points at where Nickel renders them.
    pub(crate) text: String,
    pub(crate) raised: Raised,
    pub(crate) findings: Vec<Finding>,
}

/// What Nickel did when it raised an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Raised {
    /// Parsed, typechecked or imported `gens.ncl` itself, whose errors Nickel's language server
    /// reports.
    LoadingDeclaration,
    /// Parsed, typechecked or imported another file.
    Loading,
    Evaluating,
}

/// One message of an error, and its places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) severity: Severity,
    /// Empty for one that only says something at its places.
    pub(crate) message: String,
    pub(crate) notes: Vec<String>,
    pub(crate) labels: Vec<Label>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

/// What a finding says at one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Label {
    pub(crate) role: Role,
    pub(crate) file: SourceFile,
    pub(crate) span: Range<usize>,
    pub(crate) message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// Where the error is.
    Primary,
    /// What explains it.
    Secondary,
}

/// A file as Nickel read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceFile {
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
}

impl Finding {
    /// The files its places lie in, each once.
    pub(crate) fn files(&self) -> Vec<&SourceFile> {
        let mut files = Vec::new();
        for label in &self.labels {
            if !files.contains(&&label.file) {
                files.push(&label.file);
            }
        }
        files
    }

    /// The message and its notes.
    pub(crate) fn said(&self) -> String {
        std::iter::once(&self.message)
            .chain(&self.notes)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Debug for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Report")
            .field("text", &self.text)
            .field("raised", &self.raised)
            .finish_non_exhaustive()
    }
}

impl std::error::Error for Report {}
