//! Why reading a project with Nickel fails.

use std::io;
use std::path::PathBuf;

use gens_editor::{Raised, Report};
use gens_project::{FieldPath, MalformedPath, Unfillable};

use crate::defaults::BadPackage;
use crate::outputs::BadOutput;
use crate::sources::BadManifest;
use crate::units::BadUnit;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

/// Why a project or a registry cannot be read with Nickel.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Nickel's own error, or gens's about a value at a place Nickel knows.
    #[error(transparent)]
    Reported(Box<Report>),
    /// A file cannot be read.
    #[error("{}: {why}", .file.display())]
    Unread {
        /// The file.
        file: PathBuf,
        /// What the system says.
        why: io::Error,
    },
    /// An error of Nickel's that points outside the files it read.
    #[error(transparent)]
    Unplaced(#[from] codespan_reporting::files::Error),
    /// A value has no form as data.
    #[error(transparent)]
    NotData(#[from] serde_json::Error),
    /// A value holds a number beyond the range of a float.
    #[error("{}: the number lies beyond the range of a float", .0.dotted())]
    TooLarge(FieldPath),
    /// The value asked for in a data file is none such a file holds.
    #[error(transparent)]
    Unit(#[from] BadUnit),
    /// A `gens.ncl` declares its registries or itself in no form gens reads.
    #[error(transparent)]
    Manifest(#[from] BadManifest),
    /// A registry's package declares a value a project cannot override.
    #[error(transparent)]
    Package(#[from] BadPackage),
    /// A package's output has a form gens cannot write.
    #[error(transparent)]
    Output(#[from] BadOutput),
    /// `gens.ncl` evaluates to something else than a record.
    #[error("gens.ncl is a record of packages")]
    NoPackages,
    /// `gens.ncl` declares a package and gives it no value.
    #[error("{0}: no package")]
    NoPackage(String),
    /// A field is declared and nothing gives it a value.
    #[error("{0}: no value")]
    NoValue(String),
    /// A package nests deeper than any file, at the path.
    #[error("{} holds itself without end, at {}…", .0.first(), shown(.0))]
    Endless(FieldPath),
    /// The core library lacks a field gens reads.
    #[error("core has no `{0}`")]
    Core(&'static str),
    /// `gens.ncl` leaves values out that it must set; each says how.
    #[error("gens.ncl leaves values to set:\n  {}", .0.join("\n  "))]
    Unset(Vec<String>),
    /// A name is no path of fields.
    #[error(transparent)]
    Path(#[from] MalformedPath),
    /// The host has nothing for a value the project needs.
    #[error(transparent)]
    Unfillable(#[from] Unfillable),
    /// `gens.ncl` sets no value at the path to fill again.
    #[error("--refresh {0}: gens.ncl sets no {0}")]
    NotSet(String),
    /// The expression to set a value to is no Nickel.
    #[error("--set {path}: {why}")]
    Expression {
        /// The value's path.
        path: String,
        /// What Nickel says.
        why: Box<Error>,
    },
}

/// The start of a path that has no end.
fn shown(path: &FieldPath) -> String {
    let names = path.names().skip(1).take(6);
    names
        .fold(FieldPath::top(path.first()), |path, name| path.child(name))
        .to_string()
}

impl Error {
    /// What Nickel reported, with its places.
    #[must_use]
    pub fn report(&self) -> Option<&Report> {
        match self {
            Self::Reported(report) => Some(report),
            Self::Unread { .. }
            | Self::Unplaced(_)
            | Self::NotData(_)
            | Self::TooLarge(_)
            | Self::Unit(_)
            | Self::Manifest(_)
            | Self::Package(_)
            | Self::Output(_)
            | Self::NoPackages
            | Self::NoPackage(_)
            | Self::NoValue(_)
            | Self::Endless(_)
            | Self::Core(_)
            | Self::Unset(_)
            | Self::Path(_)
            | Self::Unfillable(_)
            | Self::NotSet(_)
            | Self::Expression { .. } => None,
        }
    }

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
