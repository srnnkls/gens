//! What package parts declare: per part as evaluated, then combined into one declaration in
//! which every unit has exactly one part declaring it.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use meros::{Declared, Policy};

use crate::unit::{Container, Lineage, Origin, ProjectFile, Source, UnitPath};

/// What one package part declares for one file: its units, the containers they lie in, and who
/// set each unit's value where the registry did not.
#[derive(Debug, Default)]
pub(crate) struct FileDeclaration {
    pub(crate) units: BTreeMap<UnitPath, Declared>,
    pub(crate) containers: BTreeMap<UnitPath, Container>,
    pub(crate) sources: BTreeMap<UnitPath, Source>,
}

/// What one package part declares, per file.
#[derive(Debug)]
pub(crate) struct PartDeclaration {
    pub(crate) origin: Origin,
    pub(crate) files: BTreeMap<ProjectFile, FileDeclaration>,
}

impl PartDeclaration {
    /// Notes every unit as set by nobody gens can name: no registry entry provides the part.
    pub(crate) fn note_unregistered(&mut self) {
        for declaration in self.files.values_mut() {
            let units = declaration.units.keys().cloned();
            declaration
                .sources
                .extend(units.map(|unit| (unit, Source::Unregistered)));
        }
    }

    /// Notes every unit whose value the project set: one the part, as its registry writes it,
    /// proposes with another value or not at all. A seeded unit the project set is kept in sync.
    pub(crate) fn note_project_values(&mut self, proposed: &Self) {
        for (file, declaration) in &mut self.files {
            let proposed = proposed.files.get(file);
            for (unit, declared) in &mut declaration.units {
                let proposed = proposed.and_then(|proposed| proposed.units.get(unit));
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

/// A declared unit, the part declaring it, and who set its value.
#[derive(Debug)]
pub(crate) struct Claim {
    pub(crate) declared: Declared,
    pub(crate) origin: Origin,
    pub(crate) source: Source,
}

/// What all parts declare for one file.
#[derive(Debug, Default)]
pub(crate) struct ClaimedFile {
    pub(crate) units: BTreeMap<UnitPath, Claim>,
    pub(crate) containers: BTreeMap<UnitPath, Container>,
}

/// What all parts declare, per file; no unit is declared twice or inside another.
#[derive(Debug, Default)]
pub(crate) struct Declaration(BTreeMap<ProjectFile, ClaimedFile>);

/// Two parts declaring the same unit, or one inside the other.
#[derive(Debug)]
pub(crate) struct Overlap {
    file: ProjectFile,
    unit: UnitPath,
    origin: Origin,
    other: UnitPath,
    owner: Origin,
}

impl Declaration {
    /// Combines the parts' declarations, refusing any unit two parts would share.
    pub(crate) fn combine(parts: Vec<PartDeclaration>) -> Result<Self, Box<Overlap>> {
        let mut files = BTreeMap::<ProjectFile, ClaimedFile>::new();
        for part in parts {
            for (file, declaration) in part.files {
                let claimed = files.entry(file.clone()).or_default();
                for (unit, declared) in declaration.units {
                    if let Some((other, claim)) =
                        claimed.units.iter().find(|(other, _)| unit.overlaps(other))
                    {
                        return Err(Box::new(Overlap {
                            file,
                            unit,
                            origin: part.origin,
                            other: other.clone(),
                            owner: claim.origin.clone(),
                        }));
                    }
                    let claim = Claim {
                        declared,
                        origin: part.origin.clone(),
                        source: declaration.sources.get(&unit).copied().unwrap_or_default(),
                    };
                    claimed.units.insert(unit, claim);
                }
                claimed.containers.extend(declaration.containers);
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

    /// Where a unit, or the list it is an element of, comes from.
    pub(crate) fn lineage(&self, file: &ProjectFile, unit: &UnitPath) -> Option<Lineage> {
        let units = &self.0.get(file)?.units;
        units
            .get(unit)
            .or_else(|| units.get(&unit.declared()))
            .map(|claim| Lineage {
                origin: claim.origin.clone(),
                source: claim.source,
            })
    }
}

impl fmt::Display for Overlap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            file,
            unit,
            origin,
            other,
            owner,
        } = self;
        write!(
            f,
            "{file}#{unit}: written by {origin} and by {owner} as {other}"
        )
    }
}

impl Error for Overlap {}

#[cfg(test)]
mod tests {
    use meros::{Policy, Value};

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn part(package: &str, units: &[&str]) -> Result<PartDeclaration, Box<dyn Error>> {
        let declared = || Declared {
            value: Value::Boolean(true),
            policy: Policy::Enforce,
        };
        let units = units
            .iter()
            .map(|unit| Ok((UnitPath::try_from((*unit).to_owned())?, declared())))
            .collect::<Result<_, Box<dyn Error>>>()?;
        let declaration = FileDeclaration {
            units,
            ..FileDeclaration::default()
        };
        Ok(PartDeclaration {
            origin: Origin::new(package, "part"),
            files: BTreeMap::from([(ProjectFile::parse("Cargo.toml")?, declaration)]),
        })
    }

    #[test]
    fn parts_declaring_nested_units_do_not_combine() -> TestResult {
        let parts = vec![part("a", &["lints"])?, part("b", &["lints.rust"])?];
        let overlap = Declaration::combine(parts)
            .err()
            .map(|overlap| overlap.to_string());
        assert_eq!(
            overlap.as_deref(),
            Some("Cargo.toml#lints.rust: written by b/part and by a/part as lints")
        );
        Ok(())
    }

    #[test]
    fn each_combined_unit_keeps_its_part() -> TestResult {
        let parts = vec![part("a", &["lints"])?, part("b", &["profile"])?];
        let declaration = Declaration::combine(parts)?;
        let file = ProjectFile::parse("Cargo.toml")?;
        let lineage = declaration.lineage(&file, &UnitPath::top("profile"));
        assert_eq!(
            lineage.map(|lineage| lineage.origin),
            Some(Origin::new("b", "part"))
        );
        Ok(())
    }
}
