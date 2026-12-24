//! What the registries' entries write alone, which tells their defaults from the project's values.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use gens_outputs::PackageName;
use gens_project::Entry;
use gens_registries::RegistryName;
use nickel_lang_core::eval::value::NickelValue;

use crate::defaults;
use crate::error::Result;
use crate::nickel::{self, Nickel};
use crate::outputs::fields;
use crate::registry::OUTPUTS;
use crate::unset::INIT;

/// The registry entries the declaration merges, as the registries write them, and the registry
/// providing each package they hold: an entry is taken when gens.ncl merges it at its top level,
/// as `& loqui.rust`.
pub(crate) fn proposals(
    nickel: &mut Nickel,
    registries: &BTreeMap<RegistryName, PathBuf>,
    merged: &BTreeSet<Entry>,
    declaration: &NickelValue,
) -> Result<(NickelValue, BTreeMap<PackageName, RegistryName>)> {
    let project = nickel.shallow(declaration.clone())?;
    let mut proposed = nickel.record([]);
    let mut providers = BTreeMap::new();
    for (name, dir) in registries {
        let index = nickel.load_package(dir)?;
        let index = nickel.shallow(index)?;
        for (key, entry) in nickel::fields(&index) {
            if !merged.contains(&Entry::of(name.clone(), key)) {
                continue;
            }
            let Some(entry) = entry.value_with_pending_contracts() else {
                continue;
            };
            let entry = nickel.shallow(entry)?;
            let packages: Vec<&str> = nickel::fields(&entry).map(|(name, _)| name).collect();
            if !packages.is_empty() {
                for (package, value) in fields(&entry)? {
                    defaults::require(nickel, name.as_str(), &package, value)?;
                }
                let given = inputs(nickel, entry.clone(), project.clone())?;
                let given = nickel.record(
                    given
                        .iter()
                        .map(|(name, value)| (name.as_str(), value.clone())),
                );
                let entry = nickel.merge(entry.clone(), given);
                providers.extend(
                    packages
                        .iter()
                        .map(|package| ((*package).into(), name.clone())),
                );
                proposed = nickel.merge(proposed, entry);
            }
        }
    }
    Ok((proposed, providers))
}

/// The project's values for the fields a package declares without a value, at their paths: what
/// a project must set is input to the package, not an override of it.
fn inputs(
    nickel: &mut Nickel,
    package: NickelValue,
    project: NickelValue,
) -> Result<Vec<(String, NickelValue)>> {
    let Ok(package) = nickel.shallow(package) else {
        return Ok(Vec::new());
    };
    let (_, project) = nickel.opened(project)?;
    let fields: Vec<(String, Option<NickelValue>)> = nickel::fields(&package)
        .filter(|(name, _)| *name != OUTPUTS)
        .map(|(name, field)| {
            let value = (!nickel::has_contract(field, INIT)).then(|| field.value.clone());
            (name.to_owned(), value.flatten())
        })
        .collect();
    let mut found = Vec::new();
    for (name, value) in fields {
        let Some(given) = nickel::field(&project, &name) else {
            continue;
        };
        match value {
            None => found.push((name, given)),
            Some(value) => {
                let inner = inputs(nickel, value, given)?;
                if !inner.is_empty() {
                    let record = nickel.record(
                        inner
                            .iter()
                            .map(|(name, value)| (name.as_str(), value.clone())),
                    );
                    found.push((name, record));
                }
            }
        }
    }
    Ok(found)
}
