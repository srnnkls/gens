//! What one package declares, for the tests.

use std::collections::BTreeMap;

use gens_outputs::{
    DataFormat, Declaration, Holds, Keys, Origin, Output, OutputFile, OutputUnit, OutputValues,
    Places, ProjectFile, Reach, Refusal, Text, UnitSite,
};
use meros::{Declared, Policy, Value};

pub(super) fn file(path: &str) -> ProjectFile {
    ProjectFile::parse(path).unwrap()
}

pub(super) fn origin() -> Origin {
    Origin::new("rust".into(), "rust.lints".to_owned())
}

pub(super) fn declaration<const N: usize>(files: [(&str, OutputFile); N]) -> Declaration {
    let output = Output {
        origin: origin(),
        reach: Reach::Direct,
        files: files.map(|(path, declared)| (file(path), declared)).into(),
    };
    Declaration::combine([output.claims(None)], Places::default()).unwrap()
}

/// A file written whole.
pub(super) fn text(body: &str, policy: Policy) -> OutputFile {
    OutputFile::Whole(Text {
        body: body.to_owned(),
        policy,
        defined: None,
        executable: false,
    })
}

/// Strings in a TOML file, by their keys.
pub(super) fn values<const N: usize>(units: [(&str, &str); N]) -> OutputFile {
    refusing(units, [])
}

/// Strings in a TOML file, by their keys, some refused while their table is crowded.
pub(super) fn refusing<const N: usize, const M: usize>(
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
