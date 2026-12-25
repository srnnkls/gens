//! What one package declares, for the tests.

use std::collections::BTreeMap;

use gens_registries::{Dir, FilePath};
use meros::{Declared, Policy, Value};

use crate::declaration::Declaration;
use crate::file::{DataFormat, ProjectFile};
use crate::origin::{Origin, Reach};
use crate::output::{Holds, Output, OutputFile, OutputUnit, OutputValues, Refusal, Text};
use crate::places::Places;
use crate::unit::{Keys, UnitSite};

pub(crate) fn file(path: &str) -> ProjectFile {
    ProjectFile::parse(path).unwrap()
}

pub(crate) fn origin() -> Origin {
    Origin::new("rust".into(), "rust.lints".to_owned())
}

pub(crate) fn dir(path: &str) -> Dir {
    path.as_bytes().try_into().unwrap()
}

/// A file values are written in.
pub(crate) fn source(path: &str) -> FilePath {
    path.as_bytes().try_into().unwrap()
}

pub(crate) fn places() -> Places {
    Places::new(dir("/project"), [], [])
}

pub(crate) fn declaration<const N: usize>(files: [(&str, OutputFile); N]) -> Declaration {
    let output = Output {
        origin: origin(),
        reach: Reach::Direct,
        files: files.map(|(path, declared)| (file(path), declared)).into(),
    };
    Declaration::combine([output.claims(None)], places()).unwrap()
}

/// A file written whole.
pub(crate) fn text(body: &str, policy: Policy) -> OutputFile {
    OutputFile::Whole(Text {
        body: body.to_owned(),
        policy,
        defined: None,
        executable: false,
    })
}

/// Strings in a TOML file, by their keys.
pub(crate) fn values<const N: usize>(units: [(&str, &str); N]) -> OutputFile {
    refusing(units, [])
}

/// Strings in a TOML file, by their keys, some refused while their table is crowded.
pub(crate) fn refusing<const N: usize, const M: usize>(
    units: [(&str, &str); N],
    crowded: [&str; M],
) -> OutputFile {
    let enforced = |(unit, text): (&str, &str)| {
        let written = OutputUnit {
            declared: Declared {
                value: Value::String(text.to_owned()),
                policy: Policy::Enforce,
                comments: Vec::new(),
            },
            inner: None,
            own: Vec::new(),
            named: None,
        };
        (UnitSite::from(keys(unit)), written)
    };
    let refused = |unit: &str| {
        let refusal = Refusal {
            reason: "the table holds values of its own".to_owned(),
            holds: Holds::WhileCrowded,
        };
        (keys(unit), refusal)
    };
    OutputFile::Values(OutputValues {
        format: DataFormat::Toml,
        units: units.map(enforced).into(),
        containers: BTreeMap::new(),
        refused: crowded.map(refused).into(),
    })
}

fn keys(text: &str) -> Keys {
    Keys::try_from(text.to_owned()).unwrap()
}
