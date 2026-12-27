//! What all package outputs declare together: every unit has exactly one output declaring it.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry;
use alloc::vec::Vec;
use core::ops::Range;

use gens_registries::FilePath;

use crate::address::{Address, Extent};
use crate::comment::Comment;
use crate::file::{DataFormat, ProjectFile};
use crate::origin::{Lineage, Origin, Reach};
use crate::output::{Definition, OutputUnit, Policy, Refusal, Setting, Text};
use crate::places::Places;
use crate::state::{Kept, WrittenText};
use crate::unit::{Container, Keys, UnitPath, UnitSite};
use crate::value::{Undeclarable, Value};

/// What one output claims in each file.
#[derive(Debug)]
pub struct Claims {
    pub(crate) origin: Origin,
    pub(crate) files: BTreeMap<ProjectFile, ClaimedFile>,
}

/// What outputs declare for one file.
#[derive(Debug)]
pub enum ClaimedFile {
    /// Values beside the project's own.
    Values(ClaimedValues),
    /// The whole file.
    Whole(Box<ClaimedText>),
}

/// The values outputs declare for one file.
#[derive(Debug)]
pub struct ClaimedValues {
    /// How the file is written.
    pub format: DataFormat,
    /// The values, by unit.
    pub units: BTreeMap<UnitSite, Claim>,
    /// The tables and lists the units lie in.
    pub containers: BTreeMap<Keys, Container>,
    /// The values a layout may refuse to write.
    pub refused: BTreeMap<Keys, Refusal>,
}

/// A declared unit and the output declaring it.
#[derive(Debug)]
pub struct Claim {
    /// The value, or why it is none a package can declare.
    pub value: Result<Value, Undeclarable>,
    /// How gens keeps it.
    pub policy: Policy,
    /// The comments written beside it.
    pub comments: Vec<Comment>,
    /// Where it is defined.
    pub origin: Origin,
    /// What overriding it there does.
    pub reach: Reach,
    /// Who set it.
    pub setting: Setting,
    /// Where the value that won is written, or else where the unit is named.
    pub defined: Option<Definition>,
}

/// A file written whole and the output declaring it.
#[derive(Debug)]
pub struct ClaimedText {
    /// The text.
    pub text: Text,
    /// Where it is defined.
    pub origin: Origin,
    /// What overriding it there does.
    pub reach: Reach,
    /// Who set it.
    pub setting: Setting,
}

fn lineage(origin: &Origin, reach: Reach, setting: &Setting) -> Lineage {
    Lineage {
        origin: origin.clone(),
        reach,
        registry: setting.registry().cloned(),
        source: setting.source(),
    }
}

impl Claim {
    pub(crate) fn of(unit: OutputUnit, output: &Origin, reach: Reach, setting: Setting) -> Self {
        let OutputUnit {
            value,
            policy,
            comments,
            inner,
            own,
            named,
        } = unit;
        let set_at = match &setting {
            Setting::Project { at, .. } => at.clone(),
            Setting::Registry { .. } | Setting::Unregistered => None,
        };
        Self {
            value,
            policy,
            comments,
            origin: match inner {
                Some(inner) => output.inside(&inner),
                None => output.clone(),
            },
            reach,
            setting,
            defined: set_at.or_else(|| own.into_iter().next()).or(named),
        }
    }

    /// Where the value comes from.
    #[must_use]
    pub fn lineage(&self) -> Lineage {
        lineage(&self.origin, self.reach, &self.setting)
    }

    /// Adds the comments another output writes beside the unit, where this one writes none.
    fn share(&mut self, comments: Vec<Comment>) {
        let places = |comment: &Comment| (comment.within.clone(), comment.slot);
        let taken: Vec<_> = self.comments.iter().map(places).collect();
        let free = comments.into_iter();
        let free = free.filter(|comment| !taken.contains(&places(comment)));
        self.comments.extend(free);
    }

    fn holds(&self, at: impl Fn(&Definition) -> bool) -> bool {
        let defined = self.defined.iter().chain(self.setting.default_at());
        defined.into_iter().any(at)
    }
}

impl ClaimedText {
    /// Where the text comes from.
    #[must_use]
    pub fn lineage(&self) -> Lineage {
        lineage(&self.origin, self.reach, &self.setting)
    }

    /// The record of the file once gens keeps it so.
    #[must_use]
    pub fn written(&self, kept: Kept) -> WrittenText {
        WrittenText {
            kept,
            origin: self.origin.clone(),
            registry: self.setting.registry().cloned(),
            source: self.setting.source(),
        }
    }

    fn holds(&self, at: impl Fn(&Definition) -> bool) -> bool {
        let defined = self.text.defined.iter().chain(self.setting.default_at());
        defined.into_iter().any(at)
    }
}

impl ClaimedValues {
    /// The declared value a unit is, or is an element of.
    #[must_use]
    pub fn claim(&self, unit: &UnitPath) -> Option<&Claim> {
        match unit {
            UnitPath::Declared(site) => self.units.get(site),
            UnitPath::Element { list, .. } => self.units.get(&UnitSite::from(list.clone())),
        }
    }

    /// Adds the values another output declares.
    fn join(&mut self, file: &ProjectFile, more: Self) -> Result<(), Box<Overlap>> {
        for (unit, claim) in &more.units {
            if let Some((other, owner)) = self.units.iter().find(|(other, _)| unit.overlaps(other))
            {
                return Err(Box::new(Overlap::Unit {
                    file: file.clone(),
                    unit: unit.clone(),
                    origin: claim.origin.clone(),
                    other: other.clone(),
                    owner: owner.origin.clone(),
                }));
            }
        }
        for (unit, claim) in more.units {
            match self.units.entry(unit) {
                Entry::Vacant(first) => {
                    first.insert(claim);
                }
                Entry::Occupied(mut shared) => shared.get_mut().share(claim.comments),
            }
        }
        self.containers.extend(more.containers);
        self.refused.extend(more.refused);
        Ok(())
    }
}

impl ClaimedFile {
    /// The output declaring a unit, or the whole file; the first one found.
    fn owner(&self) -> Option<&Origin> {
        match self {
            Self::Values(values) => values.units.values().next().map(|claim| &claim.origin),
            Self::Whole(text) => Some(&text.origin),
        }
    }
}

/// What all outputs declare, per file; no unit is declared twice or inside another.
#[derive(Debug)]
pub struct Declaration {
    files: BTreeMap<ProjectFile, ClaimedFile>,
    /// The directories the values are written in.
    pub places: Places,
}

/// Two outputs declaring the same unit, or one inside the other, or one a file another writes
/// whole.
#[derive(Debug, thiserror::Error)]
pub enum Overlap {
    /// Two units, the same or nested.
    #[error("{file}#{unit}: written by {origin} and by {owner} as {other}")]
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
    #[error("{file}: written by {origin} and by {owner}; a file written whole has one writer")]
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
    /// Combines what the outputs claim, whose values are written in `places`.
    ///
    /// # Errors
    ///
    /// Fails for a unit two outputs would share.
    pub fn combine(
        outputs: impl IntoIterator<Item = Claims>,
        places: Places,
    ) -> Result<Self, Box<Overlap>> {
        let mut files = BTreeMap::<ProjectFile, ClaimedFile>::new();
        for output in outputs {
            for (file, claimed) in output.files {
                match (files.get_mut(&file), claimed) {
                    (Some(ClaimedFile::Values(values)), ClaimedFile::Values(more)) => {
                        values.join(&file, more)?;
                    }
                    (before, claimed) => {
                        if let Some(owner) = before.and_then(|before| before.owner()) {
                            return Err(Box::new(Overlap::Whole {
                                origin: output.origin,
                                owner: owner.clone(),
                                file,
                            }));
                        }
                        files.insert(file, claimed);
                    }
                }
            }
        }
        Ok(Self { files, places })
    }

    /// What the outputs declare for a file.
    #[must_use]
    pub fn file(&self, file: &ProjectFile) -> Option<&ClaimedFile> {
        self.files.get(file)
    }

    /// The values the outputs declare for a file.
    #[must_use]
    pub fn values(&self, file: &ProjectFile) -> Option<&ClaimedValues> {
        match self.file(file)? {
            ClaimedFile::Values(values) => Some(values),
            ClaimedFile::Whole(_) => None,
        }
    }

    /// The file as an output writes it whole.
    #[must_use]
    pub fn whole(&self, file: &ProjectFile) -> Option<&ClaimedText> {
        match self.file(file)? {
            ClaimedFile::Values(_) => None,
            ClaimedFile::Whole(text) => Some(text),
        }
    }

    /// The files the outputs write into.
    pub fn files(&self) -> impl Iterator<Item = &ProjectFile> {
        self.files.keys()
    }

    /// Where a unit, or the list it is an element of, or a file written whole, comes from.
    #[must_use]
    pub fn lineage(&self, address: &Address) -> Option<Lineage> {
        match (self.file(&address.file)?, &address.extent) {
            (ClaimedFile::Values(values), Extent::Unit(unit)) => {
                values.claim(unit).map(Claim::lineage)
            }
            (ClaimedFile::Whole(text), Extent::Whole) => Some(text.lineage()),
            (ClaimedFile::Values(_), Extent::Whole) | (ClaimedFile::Whole(_), Extent::Unit(_)) => {
                None
            }
        }
    }

    /// Where the value of a unit, or of the list it is an element of, or a file written whole,
    /// is written.
    #[must_use]
    pub fn definition(&self, address: &Address) -> Option<&Definition> {
        match (self.file(&address.file)?, &address.extent) {
            (ClaimedFile::Values(values), Extent::Unit(unit)) => {
                values.claim(unit)?.defined.as_ref()
            }
            (ClaimedFile::Whole(text), Extent::Whole) => text.text.defined.as_ref(),
            (ClaimedFile::Values(_), Extent::Whole) | (ClaimedFile::Whole(_), Extent::Unit(_)) => {
                None
            }
        }
    }

    /// Where the registries' entries alone write the value of a unit, or of the list it is an
    /// element of, or of a file written whole.
    #[must_use]
    pub fn default_at(&self, address: &Address) -> Option<&Definition> {
        match (self.file(&address.file)?, &address.extent) {
            (ClaimedFile::Values(values), Extent::Unit(unit)) => {
                values.claim(unit)?.setting.default_at()
            }
            (ClaimedFile::Whole(text), Extent::Whole) => text.setting.default_at(),
            (ClaimedFile::Values(_), Extent::Whole) | (ClaimedFile::Whole(_), Extent::Unit(_)) => {
                None
            }
        }
    }

    /// The units, and files written whole, whose value, or whose registries' default, is written
    /// at `offset` in `file`; or, when none is, those written on its line.
    #[must_use]
    pub fn defined_at(&self, file: &FilePath, offset: usize, line: &Range<usize>) -> Vec<Address> {
        let exact = self.holding(|defined| defined.file == *file && defined.span.contains(&offset));
        if exact.is_empty() {
            self.holding(|defined| defined.file == *file && line.contains(&defined.span.start))
        } else {
            exact
        }
    }

    /// The units, and files written whole, with a definition that `at` accepts.
    fn holding(&self, at: impl Fn(&Definition) -> bool) -> Vec<Address> {
        let mut found = Vec::new();
        for (file, claimed) in &self.files {
            match claimed {
                ClaimedFile::Whole(text) if text.holds(&at) => {
                    found.push(Address::whole(file.clone()));
                }
                ClaimedFile::Whole(_) => {}
                ClaimedFile::Values(values) => found.extend(
                    values
                        .units
                        .iter()
                        .filter(|(_, claim)| claim.holds(&at))
                        .map(|(unit, _)| Address::unit(file.clone(), unit.clone())),
                ),
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;
    use alloc::format;
    use alloc::string::String;
    use alloc::string::ToString as _;

    use std::error::Error;

    use super::*;
    use crate::file::DataFormat;
    use crate::fixture::places;
    use crate::output::{Output, OutputFile, OutputValues};

    type TestResult = Result<(), Box<dyn Error>>;

    fn output(package: &str, files: BTreeMap<ProjectFile, OutputFile>) -> Claims {
        let output = Output {
            origin: Origin::new(package.into(), format!("{package}.out")),
            reach: Reach::Direct,
            files,
        };
        output.claims(None)
    }

    fn values(units: &[&str]) -> Result<BTreeMap<ProjectFile, OutputFile>, Box<dyn Error>> {
        let unit = || OutputUnit {
            value: Ok(Value::Boolean(true)),
            policy: Policy::Enforce,
            comments: Vec::new(),
            inner: None,
            own: Vec::new(),
            named: None,
        };
        let units = units
            .iter()
            .map(|site| Ok((Keys::try_from((*site).to_owned())?.into(), unit())))
            .collect::<Result<_, Box<dyn Error>>>()?;
        let values = OutputValues {
            format: DataFormat::Toml,
            units,
            containers: BTreeMap::new(),
            refused: BTreeMap::new(),
        };
        Ok(BTreeMap::from([(
            ProjectFile::parse("Cargo.toml")?,
            OutputFile::Values(values),
        )]))
    }

    fn whole() -> Result<BTreeMap<ProjectFile, OutputFile>, Box<dyn Error>> {
        let text = Text {
            body: "[package]\n".to_owned(),
            policy: Policy::Enforce,
            defined: None,
            executable: false,
        };
        Ok(BTreeMap::from([(
            ProjectFile::parse("Cargo.toml")?,
            OutputFile::Whole(text),
        )]))
    }

    fn overlap(outputs: [Claims; 2]) -> Option<String> {
        let combined = Declaration::combine(outputs, places());
        combined.err().map(|overlap| overlap.to_string())
    }

    #[test]
    fn outputs_declaring_nested_units_do_not_combine() -> TestResult {
        assert_eq!(
            overlap([
                output("a", values(&["lints"])?),
                output("b", values(&["lints.rust"])?)
            ])
            .as_deref(),
            Some("Cargo.toml#lints.rust: written by b.out and by a.out as lints")
        );
        Ok(())
    }

    #[test]
    fn a_file_written_whole_has_one_writer() -> TestResult {
        let refused =
            "Cargo.toml: written by b.out and by a.out; a file written whole has one writer";
        for (first, second) in [
            (whole()?, whole()?),
            (whole()?, values(&["lints"])?),
            (values(&["lints"])?, whole()?),
            (whole()?, values(&[])?),
        ] {
            let overlap = overlap([output("a", first), output("b", second)]);
            assert_eq!(overlap.as_deref(), Some(refused));
        }
        Ok(())
    }

    #[test]
    fn each_combined_unit_keeps_its_output() -> TestResult {
        let outputs = [
            output("a", values(&["lints"])?),
            output("b", values(&["profile"])?),
        ];
        let declaration = Declaration::combine(outputs, places())?;
        let profile = "Cargo.toml#profile".parse()?;
        let lineage = declaration.lineage(&profile);
        assert_eq!(
            lineage.map(|lineage| lineage.origin),
            Some(Origin::new("b".into(), "b.out".to_owned()))
        );
        Ok(())
    }
}
