//! Why reading a project with Nickel fails.

use std::io;
use std::path::PathBuf;

use gens_project::{MalformedPath, Unfillable};

use crate::defaults::BadPackage;
use crate::outputs::BadOutput;
use crate::report::{Raised, Report};
use crate::sources::BadManifest;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Reported(Box<Report>),
    #[error("{}: {why}", .file.display())]
    Unread { file: PathBuf, why: io::Error },
    /// An error of Nickel's that points outside the files it read.
    #[error(transparent)]
    Unplaced(#[from] codespan_reporting::files::Error),
    #[error(transparent)]
    NotData(#[from] serde_json::Error),
    #[error(transparent)]
    Manifest(#[from] BadManifest),
    #[error(transparent)]
    Package(#[from] BadPackage),
    #[error(transparent)]
    Output(#[from] BadOutput),
    #[error("gens.ncl is a record of packages")]
    NoPackages,
    #[error("{0}: no package")]
    NoPackage(String),
    #[error("{0}: no value")]
    NoValue(String),
    #[error("core has no `{0}`")]
    Core(&'static str),
    #[error("gens.ncl leaves values to set:\n  {}", .0.join("\n  "))]
    Unset(Vec<String>),
    #[error(transparent)]
    Path(#[from] MalformedPath),
    #[error(transparent)]
    Unfillable(#[from] Unfillable),
    #[error("--refresh {0}: gens.ncl sets no {0}")]
    NotSet(String),
    #[error("--set {path}: {why}")]
    Expression { path: String, why: Box<Error> },
}

impl Error {
    /// The error as one of loading `gens.ncl` itself.
    pub(crate) fn of_declaration(mut self) -> Self {
        if let Self::Reported(report) = &mut self
            && report.raised == Raised::Loading
        {
            report.raised = Raised::LoadingDeclaration;
        }
        self
    }
}

impl From<Report> for Error {
    fn from(report: Report) -> Self {
        Self::Reported(Box::new(report))
    }
}
