//! A project's `gens.ncl` and the packages it merges, evaluated.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gens_editor::Report;
use gens_outputs::{Output, Package, PackageName};
use gens_project::{DECLARATION, Entry};
use gens_registries::RegistryName;
use nickel_lang_core::eval::value::NickelValue;

use crate::error::{Error, Result};
use crate::nickel::Nickel;
use crate::outputs::{Evaluation, Placement, packages, placement};
use crate::parts;
use crate::project::Taken;
use crate::proposals::proposals;
use crate::unread;
use crate::unset::{Unfilled, Unset, unset, without};

/// A project's `gens.ncl`, loaded and not evaluated yet.
pub struct Loaded {
    nickel: Nickel,
    root: PathBuf,
    declaration: NickelValue,
}

/// A project whose packages are evaluated, to compare with what the registries write alone.
pub struct Evaluated {
    nickel: Nickel,
    declaration: NickelValue,
    place: Placement,
    absent: Vec<Unset>,
    absences: PathBuf,
}

impl Loaded {
    /// Loads the `gens.ncl` at `root` with the imports `nickel` knows, `packages` among them.
    ///
    /// # Errors
    ///
    /// It or a file it imports is no Nickel or does not typecheck, or it merges a field of a
    /// package by itself.
    pub fn new(mut nickel: Nickel, root: &Path, packages: &BTreeSet<Entry>) -> Result<Self> {
        let declaration = nickel
            .load(&root.join(DECLARATION))
            .map_err(Error::of_declaration)?;
        if let Some(parts) = parts::refusal(&mut nickel, root, packages)? {
            return Err(parts.into());
        }
        if let Some(outputs) = parts::unnamed(&mut nickel, &declaration) {
            return Err(outputs.into());
        }
        Ok(Self {
            nickel,
            root: root.to_owned(),
            declaration,
        })
    }

    /// The error naming each setting nothing reads; `served` names the project's files whose
    /// text the packages read.
    ///
    /// # Errors
    ///
    /// `gens.ncl` or a package it merges does not evaluate.
    pub fn unread(&mut self, served: &BTreeSet<String>) -> Result<Option<Report>> {
        unread::refusal(&mut self.nickel, &self.root, &self.declaration, served)
    }

    /// The values `gens.ncl` leaves out.
    ///
    /// # Errors
    ///
    /// `gens.ncl` does not evaluate.
    pub fn unfilled(mut self) -> Result<Unfilled> {
        let unset = unset(&mut self.nickel, self.declaration)?;
        Ok(Unfilled {
            nickel: self.nickel,
            unset,
        })
    }

    /// The packages `gens.ncl` merges, whose outputs the core library at `core` places. A value
    /// it may leave out fails where it is read, as if written in a file of `absences`. `taken` is
    /// what `gens.ncl` takes from its registries.
    ///
    /// # Errors
    ///
    /// A value is left out that `gens.ncl` must set, a package does not evaluate, or an output has
    /// a form gens cannot write.
    pub fn packages(
        self,
        core: &Path,
        taken: &Taken,
        absences: PathBuf,
    ) -> Result<(BTreeMap<PackageName, Package>, Evaluated)> {
        let Self {
            mut nickel,
            root: _,
            declaration,
        } = self;
        let (absent, unset): (Vec<Unset>, Vec<Unset>) = unset(&mut nickel, declaration.clone())?
            .into_iter()
            .partition(Unset::may_stay_absent);
        if !unset.is_empty() {
            return Err(Error::Unset(unset.iter().map(Unset::to_string).collect()));
        }
        let left_out: Vec<&Unset> = absent.iter().collect();
        let file = absences.join("absent.ncl");
        let declaration = without(&mut nickel, &file, declaration, &left_out)?;
        let place = placement(&mut nickel, &declaration, core)?;
        let whole = declaration.clone();
        let packages = packages(&mut nickel, whole, &taken.parts, &place, Evaluation::Whole)?;
        let evaluated = Evaluated {
            nickel,
            declaration,
            place,
            absent,
            absences,
        };
        Ok((packages, evaluated))
    }
}

impl Evaluated {
    /// What `gens.ncl` takes from the registries at `registries` writes alone, and the
    /// registry providing each of their packages.
    ///
    /// # Errors
    ///
    /// A registry's package does not evaluate alone, or declares a value a project cannot
    /// override.
    pub fn proposals(
        mut self,
        registries: &BTreeMap<RegistryName, PathBuf>,
        taken: &Taken,
    ) -> Result<(Vec<Output>, BTreeMap<PackageName, RegistryName>)> {
        let nickel = &mut self.nickel;
        let (proposed, providers) = proposals(nickel, registries, taken, &self.declaration)?;
        let provided: Vec<&Unset> = self
            .absent
            .iter()
            .filter(|unset| providers.contains_key(unset.path.first()))
            .collect();
        let file = self.absences.join("proposed.ncl");
        let proposed = without(nickel, &file, proposed, &provided)?;
        let outputs = packages(
            nickel,
            proposed,
            &taken.parts,
            &self.place,
            Evaluation::Partial,
        )?
        .into_values()
        .flat_map(|package| package.outputs)
        .collect();
        Ok((outputs, providers))
    }
}

#[cfg(test)]
mod tests {
    use gens_editor::Raised;

    use super::*;

    #[test]
    fn an_error_loading_gens_ncl_itself_is_told_from_one_evaluating_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        for (text, raised) in [
            ("{ p = ", Raised::LoadingDeclaration),
            ("{ p = 1 + \"x\" }", Raised::Evaluating),
        ] {
            std::fs::write(dir.path().join(DECLARATION), text)?;
            let packages = Loaded::new(Nickel::default(), dir.path(), &BTreeSet::new())
                .and_then(|mut loaded| loaded.nickel.deep(loaded.declaration));
            let Err(Error::Reported(report)) = packages else {
                return Err(format!("{text} evaluates").into());
            };
            assert_eq!(report.raised, raised, "{text}");
        }
        Ok(())
    }
}
