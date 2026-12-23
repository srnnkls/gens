//! What package outputs declare: per output as evaluated, then combined into one declaration in
//! which every unit has exactly one output declaring it.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};

use meros::{Declared, Policy, Value};

use crate::unit::{
    Container, Keys, Lineage, Origin, ProjectFile, Provenance, Source, UnitPath, UnitSite,
};

/// What one package output declares for one file: its units, the containers they lie in, each
/// unit's path inside the output's value, and who set each unit's value where the registry did
/// not; or the file's whole text.
#[derive(Debug, Default)]
pub struct FileDeclaration {
    /// The values, by unit.
    pub units: BTreeMap<UnitSite, Declared>,
    /// The tables and lists the units lie in.
    pub containers: BTreeMap<Keys, Container>,
    /// Each unit's path inside the output's value.
    pub inner: BTreeMap<UnitSite, Keys>,
    /// Who set each unit's value, where the registry did not.
    pub sources: BTreeMap<UnitSite, Source>,
    /// The values a layout may refuse to write.
    pub refused: BTreeMap<Keys, Refusal>,
    /// Where each unit's value is written.
    pub defined: BTreeMap<UnitSite, Definition>,
    /// The unit's own positions: a table of a keyed list has one per value in it.
    pub own: BTreeMap<UnitSite, Vec<Definition>>,
    /// What the registries' entries alone declare for each unit.
    pub proposals: BTreeMap<UnitSite, Proposal>,
    /// Where the project sets each unit's value.
    pub set_in: BTreeMap<UnitSite, Definition>,
    /// The file's whole text.
    pub text: Option<Text>,
}

/// What the registries' entries alone declare for a unit: their value, none for a file written
/// whole, and where they write it; or an input the project sets, which the package reads.
#[derive(Debug, Clone, PartialEq)]
pub enum Proposal {
    /// A value.
    Value {
        /// The value, none for a file written whole.
        value: Option<Value>,
        /// Where the entries write it.
        defined: Option<Definition>,
    },
    /// An input the project sets.
    Input,
}

/// Where a value is written in the source that won: a package's data or Nickel, or the
/// project's `gens.ncl` where it overrides the package; a byte range of that file. Absent a
/// position of its own, a value is defined where its key is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// The file it is written in.
    pub file: PathBuf,
    /// The bytes it is written at.
    pub span: Range<usize>,
}

/// Why a unit may not be written: always, or while the table holding it holds a value gens did
/// not write.
#[derive(Debug, Clone)]
pub struct Refusal {
    /// The reason a layout gives.
    pub reason: String,
    /// Whether it holds only beside values gens did not write.
    pub crowded: bool,
}

/// A file written whole, as text: kept as written, or seeded, kept on its seed until the project
/// edits it; and who set it.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The file's text.
    pub body: String,
    /// Whether gens keeps the file or seeds it.
    pub policy: Policy,
    /// Who set the text.
    pub source: Source,
    /// Where the text is written.
    pub defined: Option<Definition>,
    /// What the registries' entries alone declare.
    pub proposal: Option<Proposal>,
    /// Where the project sets the text.
    pub set_in: Option<Definition>,
    /// Marked `gens.Executable`: the file carries the execute bits.
    pub executable: bool,
}

impl Proposal {
    /// Where the registries' entries write the value, when they write one.
    #[must_use]
    pub fn defined(&self) -> Option<&Definition> {
        match self {
            Self::Value { defined, .. } => defined.as_ref(),
            Self::Input => None,
        }
    }
}

/// What one package output declares, per file: one value the package writes, with where it is
/// defined and the registry providing the package.
#[derive(Debug)]
pub struct OutputDeclaration {
    /// Where the value is defined.
    pub origin: Origin,
    /// The registry providing the package.
    pub registry: Option<Provenance>,
    /// What it writes into each file.
    pub files: BTreeMap<ProjectFile, FileDeclaration>,
}

impl OutputDeclaration {
    /// Notes every unit as set by nobody gens can name: no registry entry provides the output.
    pub fn note_unregistered(&mut self) {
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

    /// Notes every unit whose value the project set, with what the registries' outputs propose
    /// for it: a unit they propose with another value or not at all, whose seeded units are kept
    /// in sync, and one whose proposed value the project gives as an input, which `packaged`
    /// tells by its position outside every package. A value the project set is set in the file
    /// holding its own position, when outside every package.
    pub fn note_project_values(&mut self, proposed: &[Self], packaged: &dyn Fn(&Path) -> bool) {
        let set_in = |own: &[Definition]| own.iter().find(|own| !packaged(&own.file)).cloned();
        for (file, declaration) in &mut self.files {
            let proposals = proposed.iter().filter_map(|output| output.files.get(file));
            if let Some(text) = &mut declaration.text {
                let proposed = proposals
                    .clone()
                    .find_map(|proposed| proposed.text.as_ref());
                text.proposal = proposed.map(|proposed| Proposal::Value {
                    value: None,
                    defined: proposed.defined.clone(),
                });
                if proposed.is_none_or(|proposed| proposed.body != text.body) {
                    text.source = Source::Project;
                    text.set_in = set_in(text.defined.as_slice());
                    if text.policy == Policy::CreateOnly {
                        text.policy = Policy::Enforce;
                    }
                }
            }
            for (unit, declared) in &mut declaration.units {
                let positions = |of: &BTreeMap<UnitSite, Vec<Definition>>| {
                    of.get(unit).cloned().unwrap_or_default()
                };
                let proposed = proposals.clone().find_map(|proposed| {
                    Some((proposed.units.get(unit)?, positions(&proposed.own)))
                });
                match proposed {
                    Some((_, at)) if set_in(&at).is_some() => {
                        declaration.proposals.insert(unit.clone(), Proposal::Input);
                    }
                    Some((proposed, at)) => {
                        let proposal = Proposal::Value {
                            value: Some(proposed.value.clone()),
                            defined: at.into_iter().next(),
                        };
                        declaration.proposals.insert(unit.clone(), proposal);
                        if proposed.value == declared.value {
                            continue;
                        }
                        if declared.policy == Policy::CreateOnly {
                            declared.policy = Policy::Enforce;
                        }
                    }
                    None => {
                        if declared.policy == Policy::CreateOnly {
                            declared.policy = Policy::Enforce;
                        }
                    }
                }
                declaration.sources.insert(unit.clone(), Source::Project);
                if let Some(own) = set_in(&positions(&declaration.own)) {
                    declaration.defined.insert(unit.clone(), own.clone());
                    declaration.set_in.insert(unit.clone(), own);
                }
            }
        }
    }
}

/// A declared unit, the output declaring it, and who set its value.
#[derive(Debug)]
pub struct Claim {
    /// The value.
    pub declared: Declared,
    /// Where it is defined.
    pub origin: Origin,
    /// Who set it.
    pub source: Source,
    /// Where it is written.
    pub defined: Option<Definition>,
    /// What the registries' entries alone declare.
    pub proposal: Option<Proposal>,
    /// Where the project sets it.
    pub set_in: Option<Definition>,
}

/// What all outputs declare for one file, or its whole text and the output declaring it, and the
/// registry providing each package.
#[derive(Debug, Default)]
pub struct ClaimedFile {
    /// The values, by unit.
    pub units: BTreeMap<UnitSite, Claim>,
    /// The tables and lists the units lie in.
    pub containers: BTreeMap<Keys, Container>,
    /// The values a layout may refuse to write.
    pub refused: BTreeMap<Keys, Refusal>,
    /// The file's whole text, and where it is defined.
    pub text: Option<(Text, Origin)>,
    /// The registry providing each package.
    pub registries: BTreeMap<String, Provenance>,
}

impl ClaimedFile {
    /// The declared value a unit is, or is an element of.
    #[must_use]
    pub fn claim(&self, unit: &UnitPath) -> Option<&Claim> {
        match unit {
            UnitPath::Declared(site) => self.units.get(site),
            UnitPath::Element { list, .. } => self.units.get(&UnitSite::from(list.clone())),
        }
    }

    /// The output declaring a unit, or the whole file; the first one found.
    fn owner(&self) -> Option<&Origin> {
        self.text
            .as_ref()
            .map(|(_, origin)| origin)
            .or_else(|| self.units.values().next().map(|claim| &claim.origin))
    }
}

/// What all outputs declare, per file; no unit is declared twice or inside another. `places`
/// names the directories their positions lie in.
#[derive(Debug, Default)]
pub struct Declaration {
    files: BTreeMap<ProjectFile, ClaimedFile>,
    /// The directories the values are written in.
    pub places: Places,
}

/// The directories a project's values are written in: the project's root, and each package
/// directory, a registry's, gens's core or a package gens generates, by its name.
#[derive(Debug, Default, Clone)]
pub struct Places {
    /// The project's root.
    pub root: PathBuf,
    /// The package directories, by name.
    pub dirs: BTreeMap<String, PathBuf>,
}

impl Places {
    /// Whether a file lies in a package directory.
    #[must_use]
    pub fn packaged(&self, file: &Path) -> bool {
        self.dirs.values().any(|dir| file.starts_with(dir))
    }

    /// A file as shown: the name of the package directory it lies in, none for the project's
    /// own, and its path below that directory.
    #[must_use]
    pub fn shown(&self, file: &Path) -> (Option<&str>, String) {
        let packaged = self
            .dirs
            .iter()
            .filter_map(|(name, dir)| Some((name.as_str(), file.strip_prefix(dir).ok()?)))
            .min_by_key(|(_, below)| below.components().count());
        match packaged {
            Some((name, below)) => (Some(name), below.display().to_string()),
            None => match file.strip_prefix(&self.root) {
                Ok(below) => (None, below.display().to_string()),
                Err(_) => (None, file.display().to_string()),
            },
        }
    }
}

/// Two outputs declaring the same unit, or one inside the other, or one a file another writes
/// whole.
#[derive(Debug)]
pub enum Overlap {
    /// Two units, the same or nested.
    Unit {
        /// The file both lie in.
        file: ProjectFile,
        /// The later unit.
        unit: UnitSite,
        /// The output declaring it.
        origin: Origin,
        /// The unit declared before.
        other: UnitSite,
        /// The output declaring that.
        owner: Origin,
    },
    /// A file written whole and by another output too.
    Whole {
        /// The file.
        file: ProjectFile,
        /// The later output.
        origin: Origin,
        /// The output declaring the file before.
        owner: Origin,
    },
}

impl Declaration {
    /// Combines the outputs' declarations.
    ///
    /// # Errors
    ///
    /// Fails for a unit two outputs would share.
    pub fn combine(outputs: Vec<OutputDeclaration>) -> Result<Self, Box<Overlap>> {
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
                let mut proposals = declaration.proposals;
                let mut set_in = declaration.set_in;
                for (unit, declared) in declaration.units {
                    let origin = output.origin.within(declaration.inner.get(&unit));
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
                        proposal: proposals.remove(&unit),
                        set_in: set_in.remove(&unit),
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
        Ok(Self {
            files,
            places: Places::default(),
        })
    }

    /// What the outputs declare for a file.
    #[must_use]
    pub fn file(&self, file: &ProjectFile) -> Option<&ClaimedFile> {
        self.files.get(file)
    }

    /// The files the outputs write into.
    pub fn files(&self) -> impl Iterator<Item = &ProjectFile> {
        self.files.keys()
    }

    /// The units a layout refuses to write, and why.
    pub fn refused(&self) -> impl Iterator<Item = (&ProjectFile, &Keys, &Refusal)> {
        self.files.iter().flat_map(|(file, claimed)| {
            claimed
                .refused
                .iter()
                .map(move |(unit, refusal)| (file, unit, refusal))
        })
    }

    /// The files written whole, with their text.
    pub fn texts(&self) -> impl Iterator<Item = (&ProjectFile, &Text)> {
        self.files
            .iter()
            .filter_map(|(file, claimed)| Some((file, &claimed.text.as_ref()?.0)))
    }

    /// Where a file written whole comes from.
    #[must_use]
    pub fn text_lineage(&self, file: &ProjectFile) -> Option<Lineage> {
        let claimed = self.files.get(file)?;
        let (text, origin) = claimed.text.as_ref()?;
        Some(Lineage {
            origin: origin.clone(),
            registry: claimed.registries.get(origin.package()).cloned(),
            source: text.source,
        })
    }

    /// Where the value of a unit, or of the list it is an element of, or of a file written
    /// whole, is defined.
    #[must_use]
    pub fn definition(&self, file: &ProjectFile, unit: Option<&UnitPath>) -> Option<&Definition> {
        let claimed = self.files.get(file)?;
        let Some(unit) = unit else {
            return claimed.text.as_ref()?.0.defined.as_ref();
        };
        claimed.claim(unit)?.defined.as_ref()
    }

    /// Where the registries' entries alone write the value of a unit, or of the list it is an
    /// element of, or of a file written whole.
    #[must_use]
    pub fn proposed_definition(
        &self,
        file: &ProjectFile,
        unit: Option<&UnitPath>,
    ) -> Option<&Definition> {
        let claimed = self.files.get(file)?;
        let proposal = match unit {
            None => claimed.text.as_ref()?.0.proposal.as_ref(),
            Some(unit) => claimed.claim(unit)?.proposal.as_ref(),
        };
        proposal?.defined()
    }

    /// The units, and files written whole, whose value, or whose registries' default, is defined
    /// at `offset` in `file`; or, when no definition holds the offset, those defined on its line.
    #[must_use]
    pub fn defined_at(
        &self,
        file: &Path,
        offset: usize,
        line: Range<usize>,
    ) -> Vec<(ProjectFile, Option<UnitPath>)> {
        let found = |at: &dyn Fn(&Range<usize>) -> bool| -> Vec<(ProjectFile, Option<UnitPath>)> {
            let holds_one = |defined: Option<&Definition>| {
                defined.is_some_and(|defined| defined.file == file && at(&defined.span))
            };
            let holds = |defined: &Option<Definition>, proposal: &Option<Proposal>| {
                holds_one(defined.as_ref())
                    || holds_one(proposal.as_ref().and_then(Proposal::defined))
            };
            self.files
                .iter()
                .flat_map(|(written, claimed)| {
                    let whole = claimed
                        .text
                        .as_ref()
                        .filter(|(text, _)| holds(&text.defined, &text.proposal))
                        .map(|_| (written.clone(), None));
                    let units = claimed
                        .units
                        .iter()
                        .filter(|(_, claim)| holds(&claim.defined, &claim.proposal))
                        .map(|(unit, _)| (written.clone(), Some(unit.clone().into())));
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
    #[must_use]
    pub fn lineage(&self, file: &ProjectFile, unit: &UnitPath) -> Option<Lineage> {
        let claimed = self.files.get(file)?;
        claimed.claim(unit).map(|claim| Lineage {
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
            .map(|unit| Ok((Keys::try_from((*unit).to_owned())?.into(), declared())))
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
        let lineage = declaration.lineage(&file, &Keys::top("profile").into());
        assert_eq!(
            lineage.map(|lineage| lineage.origin),
            Some(Origin::new("b", "b.out"))
        );
        Ok(())
    }
}
