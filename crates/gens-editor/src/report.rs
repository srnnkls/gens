//! An error Nickel raises, or gens about a value Nickel read: its text, and what it says at which
//! places of which files.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use gens_registries::FilePath;

/// An error with the places it points at.
#[derive(Clone, PartialEq, Eq)]
pub struct Report {
    /// The error as printed, with the lines it points at where Nickel renders them.
    pub text: String,
    /// What Nickel did when it raised it.
    pub raised: Raised,
    /// Its messages.
    pub findings: Vec<Finding>,
}

/// What Nickel did when it raised an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raised {
    /// Parsed, typechecked or imported `gens.ncl` itself, whose errors Nickel's language server
    /// reports.
    LoadingDeclaration,
    /// Parsed, typechecked or imported another file.
    Loading,
    /// Evaluated what the files hold.
    Evaluating,
}

/// One message of an error, and its places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// How severe it is.
    pub severity: Severity,
    /// Empty for one that only says something at its places.
    pub message: String,
    /// What explains the message.
    pub notes: Vec<String>,
    /// Its places.
    pub labels: Vec<Label>,
}

/// How severe a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Nothing can be read or written until it is gone.
    Error,
    /// Something is likely wrong.
    Warning,
    /// Something is worth knowing.
    Information,
    /// Something can be written better.
    Hint,
}

/// What a finding says at one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    /// What the place is to the finding.
    pub role: Role,
    /// The file it lies in.
    pub file: SourceFile,
    /// Its bytes in the file's text.
    pub span: Range<usize>,
    /// What the finding says there, empty for nothing.
    pub message: String,
}

/// What a place is to a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Where the error is.
    Primary,
    /// What explains it.
    Secondary,
}

/// A file as Nickel read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Where it lies.
    pub path: FilePath,
    /// What it held.
    pub text: Arc<str>,
}

impl Finding {
    /// The files its places lie in, each once.
    #[must_use]
    pub fn files(&self) -> Vec<&SourceFile> {
        let mut files = Vec::new();
        for label in &self.labels {
            if !files.contains(&&label.file) {
                files.push(&label.file);
            }
        }
        files
    }

    /// The message and its notes.
    #[must_use]
    pub fn said(&self) -> String {
        core::iter::once(&self.message)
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

impl core::error::Error for Report {}
