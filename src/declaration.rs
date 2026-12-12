//! What package outputs declare: per output as evaluated, then combined into one declaration in
//! which every unit has exactly one output declaring it.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};

use meros::{Declared, Policy};

use crate::unit::{Container, Lineage, Origin, ProjectFile, Provenance, Source, UnitPath};

/// What one package output declares for one file: its units, the containers they lie in, each
/// unit's path inside the output's value, and who set each unit's value where the registry did
/// not; or the file's whole text.
#[derive(Debug, Default)]
pub(crate) struct FileDeclaration {
    pub(crate) units: BTreeMap<UnitPath, Declared>,
    pub(crate) containers: BTreeMap<UnitPath, Container>,
    pub(crate) inner: BTreeMap<UnitPath, String>,
    pub(crate) sources: BTreeMap<UnitPath, Source>,
    pub(crate) refused: BTreeMap<UnitPath, Refusal>,
    pub(crate) defined: BTreeMap<UnitPath, Definition>,
    pub(crate) text: Option<Text>,
}

/// Where a value is written in the source that won: a package's data or Nickel, or the
/// project's `gens.ncl` where it overrides the package; a byte range of that file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Definition {
    pub(crate) file: PathBuf,
    pub(crate) span: Range<usize>,
}

/// Why a unit may not be written: always, or while the table holding it holds a value gens did
/// not write.
#[derive(Debug, Clone)]
pub(crate) struct Refusal {
    pub(crate) reason: String,
    pub(crate) crowded: bool,
}

/// A file written whole, as text: kept as written, or written once when absent; and who set it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) body: String,
    pub(crate) policy: Policy,
    pub(crate) source: Source,
    pub(crate) defined: Option<Definition>,
}

/// What one package output declares, per file: one value the package writes, with where it is
/// defined and the registry providing the package.
#[derive(Debug)]
pub(crate) struct OutputDeclaration {
    pub(crate) origin: Origin,
    pub(crate) registry: Option<Provenance>,
    pub(crate) files: BTreeMap<ProjectFile, FileDeclaration>,
}

impl OutputDeclaration {
    /// Notes every unit as set by nobody gens can name: no registry entry provides the output.
    pub(crate) fn note_unregistered(&mut self) {
        for declaration in self.files.values_mut() {
            let units = declaration.units.keys().cloned();
            declaration
                .sources
                .extend(units.map(|unit| (unit, Source::Unregistered)));
            if let Some(text) = &mut declaration.text {
                text.source = Source::Unregistered;
            }
        }
    }

    /// Notes every unit whose value the project set: one the registries' outputs propose with
    /// another value or not at all. A seeded unit the project set is kept in sync.
    pub(crate) fn note_project_values(&mut self, proposed: &[Self]) {
        for (file, declaration) in &mut self.files {
            if let Some(text) = &mut declaration.text {
                let proposed = proposed
                    .iter()
                    .find_map(|output| output.files.get(file)?.text.as_ref());
                if proposed.is_none_or(|proposed| proposed.body != text.body) {
                    text.source = Source::Project;
                    if text.policy == Policy::CreateOnly {
                        text.policy = Policy::Enforce;
                    }
                }
            }
            for (unit, declared) in &mut declaration.units {
                let proposed = proposed
                    .iter()
                    .find_map(|output| output.files.get(file)?.units.get(unit));
                if proposed.is_some_and(|proposed| proposed.value == declared.value) {
                    continue;
                }
                declaration.sources.insert(unit.clone(), Source::Project);
                if declared.policy == Policy::CreateOnly {
                    declared.policy = Policy::Enforce;
                }
            }
        }
    }
}

/// A declared unit, the output declaring it, and who set its value.
#[derive(Debug)]
pub(crate) struct Claim {
    pub(crate) declared: Declared,
    pub(crate) origin: Origin,
    pub(crate) source: Source,
    pub(crate) defined: Option<Definition>,
}

/// What all outputs declare for one file, or its whole text and the output declaring it, and the
/// registry providing each package.
#[derive(Debug, Default)]
pub(crate) struct ClaimedFile {
    pub(crate) units: BTreeMap<UnitPath, Claim>,
    pub(crate) containers: BTreeMap<UnitPath, Container>,
    pub(crate) refused: BTreeMap<UnitPath, Refusal>,
    pub(crate) text: Option<(Text, Origin)>,
    pub(crate) registries: BTreeMap<String, Provenance>,
}

impl ClaimedFile {
    /// The output declaring a unit, or the whole file; the first one found.
    fn owner(&self) -> Option<&Origin> {
        self.text
            .as_ref()
            .map(|(_, origin)| origin)
            .or_else(|| self.units.values().next().map(|claim| &claim.origin))
    }
}

/// What all outputs declare, per file; no unit is declared twice or inside another.
#[derive(Debug, Default)]
pub(crate) struct Declaration(BTreeMap<ProjectFile, ClaimedFile>);

/// Two outputs declaring the same unit, or one inside the other, or one a file another writes
/// whole.
#[derive(Debug)]
pub(crate) enum Overlap {
    Unit {
        file: ProjectFile,
        unit: UnitPath,
        origin: Origin,
        other: UnitPath,
        owner: Origin,
    },
    Whole {
        file: ProjectFile,
        origin: Origin,
        owner: Origin,
    },
}

impl Declaration {
    /// Combines the outputs' declarations, refusing any unit two outputs would share.
    pub(crate) fn combine(outputs: Vec<OutputDeclaration>) -> Result<Self, Box<Overlap>> {
        let mut files = BTreeMap::<ProjectFile, ClaimedFile>::new();
        for output in outputs {
            for (file, declaration) in output.files {
                let claimed = files.entry(file.clone()).or_default();
                let whole = declaration.text.is_some() || claimed.text.is_some();
                if let Some(owner) = claimed.owner().filter(|_| whole) {
                    return Err(Box::new(Overlap::Whole {
                        file,
                        origin: output.origin.clone(),
                        owner: owner.clone(),
                    }));
                }
                claimed.text = declaration.text.map(|text| (text, output.origin.clone()));
                let mut defined = declaration.defined;
                for (unit, declared) in declaration.units {
                    let origin = output
                        .origin
                        .within(declaration.inner.get(&unit).map(String::as_str));
                    if let Some((other, claim)) =
                        claimed.units.iter().find(|(other, _)| unit.overlaps(other))
                    {
                        return Err(Box::new(Overlap::Unit {
                            file,
                            unit,
                            origin,
                            other: other.clone(),
                            owner: claim.origin.clone(),
                        }));
                    }
                    let claim = Claim {
                        declared,
                        origin,
                        source: declaration.sources.get(&unit).copied().unwrap_or_default(),
                        defined: defined.remove(&unit),
                    };
                    claimed.units.insert(unit, claim);
                }
                claimed.containers.extend(declaration.containers);
                claimed.refused.extend(declaration.refused);
                if let Some(registry) = &output.registry {
                    claimed
                        .registries
                        .insert(output.origin.package().to_owned(), registry.clone());
                }
            }
        }
        Ok(Self(files))
    }

    pub(crate) fn file(&self, file: &ProjectFile) -> Option<&ClaimedFile> {
        self.0.get(file)
    }

    pub(crate) fn files(&self) -> impl Iterator<Item = &ProjectFile> {
        self.0.keys()
    }

    /// The units a layout refuses to write, and why.
    pub(crate) fn refused(&self) -> impl Iterator<Item = (&ProjectFile, &UnitPath, &Refusal)> {
        self.0.iter().flat_map(|(file, claimed)| {
            claimed
                .refused
                .iter()
                .map(move |(unit, refusal)| (file, unit, refusal))
        })
    }

    /// The files written whole, with their text.
    pub(crate) fn texts(&self) -> impl Iterator<Item = (&ProjectFile, &Text)> {
        self.0
            .iter()
            .filter_map(|(file, claimed)| Some((file, &claimed.text.as_ref()?.0)))
    }

    /// Where a file written whole comes from.
    pub(crate) fn text_lineage(&self, file: &ProjectFile) -> Option<Lineage> {
        let claimed = self.0.get(file)?;
        let (text, origin) = claimed.text.as_ref()?;
        Some(Lineage {
            origin: origin.clone(),
            registry: claimed.registries.get(origin.package()).cloned(),
            source: text.source,
        })
    }

    /// Where the value of a unit, or of the list it is an element of, or of a file written
    /// whole, is defined.
    pub(crate) fn definition(
        &self,
        file: &ProjectFile,
        unit: Option<&UnitPath>,
    ) -> Option<&Definition> {
        let claimed = self.0.get(file)?;
        let Some(unit) = unit else {
            return claimed.text.as_ref()?.0.defined.as_ref();
        };
        let units = &claimed.units;
        units
            .get(unit)
            .or_else(|| units.get(&unit.declared()))?
            .defined
            .as_ref()
    }

    /// The units, and files written whole, whose value is defined at `offset` in `file`; or, when
    /// no definition holds the offset, those defined on its line.
    pub(crate) fn defined_at(
        &self,
        file: &Path,
        offset: usize,
        line: Range<usize>,
    ) -> Vec<(ProjectFile, Option<UnitPath>)> {
        let found = |at: &dyn Fn(&Range<usize>) -> bool| -> Vec<(ProjectFile, Option<UnitPath>)> {
            let holds = |defined: &Option<Definition>| {
                defined
                    .as_ref()
                    .is_some_and(|defined| defined.file == file && at(&defined.span))
            };
            self.0
                .iter()
                .flat_map(|(written, claimed)| {
                    let whole = claimed
                        .text
                        .as_ref()
                        .filter(|(text, _)| holds(&text.defined))
                        .map(|_| (written.clone(), None));
                    let units = claimed
                        .units
                        .iter()
                        .filter(|(_, claim)| holds(&claim.defined))
                        .map(|(unit, _)| (written.clone(), Some(unit.clone())));
                    whole.into_iter().chain(units)
                })
                .collect()
        };
        let exact = found(&|span| span.contains(&offset));
        if exact.is_empty() {
            found(&|span| line.contains(&span.start))
        } else {
            exact
        }
    }

    /// Where a unit, or the list it is an element of, comes from.
    pub(crate) fn lineage(&self, file: &ProjectFile, unit: &UnitPath) -> Option<Lineage> {
        let claimed = self.0.get(file)?;
        let units = &claimed.units;
        units
            .get(unit)
            .or_else(|| units.get(&unit.declared()))
            .map(|claim| Lineage {
                origin: claim.origin.clone(),
                registry: claimed.registries.get(claim.origin.package()).cloned(),
                source: claim.source,
            })
    }
}

impl fmt::Display for Overlap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unit {
                file,
                unit,
                origin,
                other,
                owner,
            } => write!(
                f,
                "{file}#{unit}: written by {origin} and by {owner} as {other}"
            ),
            Self::Whole {
                file,
                origin,
                owner,
            } => write!(
                f,
                "{file}: written by {origin} and by {owner}; a file written whole has one writer"
            ),
        }
    }
}

impl Error for Overlap {}

#[cfg(test)]
mod tests {
    use meros::{Policy, Value};

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn output(package: &str, units: &[&str]) -> Result<OutputDeclaration, Box<dyn Error>> {
        let declared = || Declared {
            value: Value::Boolean(true),
            policy: Policy::Enforce,
            comments: Vec::new(),
        };
        let units = units
            .iter()
            .map(|unit| Ok((UnitPath::try_from((*unit).to_owned())?, declared())))
            .collect::<Result<_, Box<dyn Error>>>()?;
        let declaration = FileDeclaration {
            units,
            ..FileDeclaration::default()
        };
        Ok(OutputDeclaration {
            origin: Origin::new(package, &format!("{package}.out")),
            registry: None,
            files: BTreeMap::from([(ProjectFile::parse("Cargo.toml")?, declaration)]),
        })
    }

    #[test]
    fn parts_declaring_nested_units_do_not_combine() -> TestResult {
        let outputs = vec![output("a", &["lints"])?, output("b", &["lints.rust"])?];
        let overlap = Declaration::combine(outputs)
            .err()
            .map(|overlap| overlap.to_string());
        assert_eq!(
            overlap.as_deref(),
            Some("Cargo.toml#lints.rust: written by b.out and by a.out as lints")
        );
        Ok(())
    }

    #[test]
    fn each_combined_unit_keeps_its_part() -> TestResult {
        let outputs = vec![output("a", &["lints"])?, output("b", &["profile"])?];
        let declaration = Declaration::combine(outputs)?;
        let file = ProjectFile::parse("Cargo.toml")?;
        let lineage = declaration.lineage(&file, &UnitPath::top("profile"));
        assert_eq!(
            lineage.map(|lineage| lineage.origin),
            Some(Origin::new("b", "b.out"))
        );
        Ok(())
    }
}
