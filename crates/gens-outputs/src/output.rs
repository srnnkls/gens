//! What one package output writes, and who set it.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use gens_registries::FilePath;

use crate::comment::Comment;
use crate::declaration::{Claim, ClaimedFile, ClaimedText, ClaimedValues, Claims};
use crate::file::{DataFormat, ProjectFile};
use crate::origin::{Origin, Provenance, Reach, Source};
use crate::places::Places;
use crate::unit::{Container, Keys, UnitSite};
use crate::value::{HeldValue, Undeclarable, Value};

/// One value a package writes, placed into the project's files.
#[derive(Debug)]
pub struct Output {
    /// Where the value is defined.
    pub origin: Origin,
    /// What overriding it there does.
    pub reach: Reach,
    /// What it writes into each file.
    pub files: BTreeMap<ProjectFile, OutputFile>,
}

/// What an output writes into one file.
#[derive(Debug)]
pub enum OutputFile {
    /// Values beside the project's own.
    Values(OutputValues),
    /// The whole file.
    Whole(Text),
}

/// The values an output writes into one file.
#[derive(Debug)]
pub struct OutputValues {
    /// How the file is written.
    pub format: DataFormat,
    /// The values, by unit.
    pub units: BTreeMap<UnitSite, OutputUnit>,
    /// The tables and lists the units lie in.
    pub containers: BTreeMap<Keys, Container>,
    /// The values a layout may refuse to write.
    pub refused: BTreeMap<Keys, Refusal>,
}

/// One unit an output writes.
#[derive(Debug)]
pub struct OutputUnit {
    /// The value, or why it is none a package can declare.
    pub value: Result<Value, Undeclarable>,
    /// How gens keeps it.
    pub policy: Policy,
    /// The comments written beside it.
    pub comments: Vec<Comment>,
    /// The path to the unit inside the output's value, unless it is the value.
    pub inner: Option<Keys>,
    /// Where the value is written; a table of a keyed list has one position per value in it.
    pub own: Vec<Definition>,
    /// Where the unit is named.
    pub named: Option<Definition>,
}

/// How gens keeps what an output writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// As the package declares it.
    Enforce,
    /// Written once: a value where the file lacks it, a file until the project edits it.
    Seed,
}

/// A file's whole text.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The text.
    pub body: String,
    /// Whether gens keeps the file, or seeds it: keeps it on its seed until the project edits it.
    pub policy: Policy,
    /// Where the text is written.
    pub defined: Option<Definition>,
    /// Marked `gens.Executable`: the file carries the execute bits.
    pub executable: bool,
}

/// Where a value is written in the source that won: a package's data or Nickel, or the
/// project's `gens.ncl` where it overrides the package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// The file it is written in.
    pub file: FilePath,
    /// The bytes it is written at.
    pub span: Range<usize>,
}

/// Why a unit may not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The reason a layout gives.
    pub reason: String,
    /// When it holds.
    pub holds: Holds,
}

/// When a refusal holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// Always.
    Always,
    /// While the table holding the unit holds a value gens did not write.
    WhileCrowded,
}

/// Who set a value, and what the registries' entries alone write for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    /// The registry providing the package.
    Registry {
        /// That registry.
        registry: Provenance,
        /// Where its entry writes the value.
        default: Option<Definition>,
    },
    /// The project's `gens.ncl`, overriding or extending the registry's entry.
    Project {
        /// The registry providing the package.
        registry: Provenance,
        /// Where `gens.ncl` writes the value, unless the package computes it from others set
        /// there.
        at: Option<Definition>,
        /// What the entry alone writes.
        default: Proposal,
    },
    /// Nobody gens can name: no registry entry provides the package.
    Unregistered,
}

/// What the registries' entries alone write where the project set a value.
#[derive(Debug, Clone, PartialEq)]
pub enum Proposal {
    /// Another value.
    Value {
        /// The value.
        value: HeldValue,
        /// Where the entry writes it.
        at: Option<Definition>,
    },
    /// Another text of the whole file.
    Text {
        /// Where the entry writes it.
        at: Option<Definition>,
    },
    /// None: the package reads an input the project sets.
    Input,
    /// None at all.
    Nothing,
}

impl Setting {
    /// Who set the value.
    #[must_use]
    pub fn source(&self) -> Source {
        match self {
            Self::Registry { .. } => Source::Registry,
            Self::Project { .. } => Source::Project,
            Self::Unregistered => Source::Unregistered,
        }
    }

    /// The registry providing the package.
    #[must_use]
    pub fn registry(&self) -> Option<&Provenance> {
        match self {
            Self::Registry { registry, .. } | Self::Project { registry, .. } => Some(registry),
            Self::Unregistered => None,
        }
    }

    /// Where the registries' entries alone write the value.
    #[must_use]
    pub fn default_at(&self) -> Option<&Definition> {
        match self {
            Self::Registry { default, .. } => default.as_ref(),
            Self::Project { default, .. } => match default {
                Proposal::Value { at, .. } | Proposal::Text { at } => at.as_ref(),
                Proposal::Input | Proposal::Nothing => None,
            },
            Self::Unregistered => None,
        }
    }
}

/// The registry providing a package, with what tells the values the project set from the
/// registry's.
#[derive(Debug, Clone, Copy)]
pub struct Provider<'p> {
    /// The registry.
    pub registry: &'p Provenance,
    /// The outputs of the registries' entries alone.
    pub proposed: &'p [Output],
    /// The directories the values are written in.
    pub places: &'p Places,
}

impl Provider<'_> {
    /// Who set a unit. One the project set is kept in sync even where the package seeds it,
    /// unless the project gave its value as an input.
    fn unit(
        &self,
        file: &ProjectFile,
        site: &UnitSite,
        mut unit: OutputUnit,
    ) -> (OutputUnit, Setting) {
        let proposed = self
            .proposed
            .iter()
            .find_map(|output| match output.files.get(file)? {
                OutputFile::Values(values) => values.units.get(site),
                OutputFile::Whole(_) => None,
            });
        let default = match proposed {
            Some(proposed) if self.outside(&proposed.own).is_some() => Proposal::Input,
            Some(proposed) if proposed.value == unit.value => {
                let default = proposed.own.first();
                return (unit, self.registry(default));
            }
            Some(proposed) => Proposal::Value {
                value: proposed.value.clone().into(),
                at: proposed.own.first().cloned(),
            },
            None => Proposal::Nothing,
        };
        if default != Proposal::Input {
            unit.policy = Policy::Enforce;
        }
        let at = self.outside(&unit.own);
        (unit, self.project(at, default))
    }

    /// Who set a file's whole text. One the project set is kept in sync even where the package
    /// seeds it.
    fn text(&self, file: &ProjectFile, mut text: Text) -> (Text, Setting) {
        let proposed = self
            .proposed
            .iter()
            .find_map(|output| match output.files.get(file)? {
                OutputFile::Values(_) => None,
                OutputFile::Whole(text) => Some(text),
            });
        let default = match proposed {
            Some(proposed) if proposed.body == text.body => {
                return (text, self.registry(proposed.defined.as_ref()));
            }
            Some(proposed) => Proposal::Text {
                at: proposed.defined.clone(),
            },
            None => Proposal::Nothing,
        };
        text.policy = Policy::Enforce;
        let at = self.outside(text.defined.as_slice());
        (text, self.project(at, default))
    }

    /// The position of a value outside every package, where the project writes it.
    fn outside(&self, own: &[Definition]) -> Option<Definition> {
        own.iter()
            .find(|own| !self.places.packaged(&own.file))
            .cloned()
    }

    fn registry(&self, default: Option<&Definition>) -> Setting {
        Setting::Registry {
            registry: self.registry.clone(),
            default: default.cloned(),
        }
    }

    fn project(&self, at: Option<Definition>, default: Proposal) -> Setting {
        Setting::Project {
            registry: self.registry.clone(),
            at,
            default,
        }
    }
}

impl Output {
    /// What the output claims in each file, by the registry providing its package, if any.
    #[must_use]
    pub fn claims(self, provider: Option<Provider<'_>>) -> Claims {
        let Self {
            origin,
            reach,
            files,
        } = self;
        let files = files.into_iter().map(|(file, written)| {
            let claimed = match written {
                OutputFile::Whole(text) => {
                    let (text, setting) = match provider {
                        Some(provider) => provider.text(&file, text),
                        None => (text, Setting::Unregistered),
                    };
                    ClaimedFile::Whole(Box::new(ClaimedText {
                        text,
                        origin: origin.clone(),
                        reach,
                        setting,
                    }))
                }
                OutputFile::Values(OutputValues {
                    format,
                    units,
                    containers,
                    refused,
                }) => {
                    let claims = units.into_iter().map(|(site, unit)| {
                        let (unit, setting) = match provider {
                            Some(provider) => provider.unit(&file, &site, unit),
                            None => (unit, Setting::Unregistered),
                        };
                        (site, Claim::of(unit, &origin, reach, setting))
                    });
                    ClaimedFile::Values(ClaimedValues {
                        format,
                        units: claims.collect(),
                        containers,
                        refused,
                    })
                }
            };
            (file, claimed)
        });
        Claims {
            files: files.collect(),
            origin,
        }
    }
}
