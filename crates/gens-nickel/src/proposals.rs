//! What the registries' entries write alone, which tells their defaults from the project's values.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gens_outputs::PackageName;
use gens_project::Entry;
use gens_registries::RegistryName;
use nickel_lang_core::eval::value::NickelValue;

use crate::defaults;
use crate::error::Result;
use crate::nickel::{self, Nickel};
use crate::outputs::{OUTPUTS, fields};
use crate::project::Taken;
use crate::unset::INIT;

/// What the declaration takes from the registries, as they write it, and the registry providing
/// each package in it.
pub(crate) fn proposals(
    nickel: &mut Nickel,
    registries: &BTreeMap<RegistryName, PathBuf>,
    taken: &Taken,
    declaration: &NickelValue,
) -> Result<(NickelValue, BTreeMap<PackageName, RegistryName>)> {
    let project = nickel.shallow(declaration.clone())?;
    let mut proposed = nickel.record([]);
    let mut providers = BTreeMap::new();
    for (name, dir) in registries {
        let index = nickel.load_package(dir)?;
        let index = nickel.shallow(index)?;
        for (key, entry) in nickel::fields(&index) {
            let named = Entry::of(name.clone(), key);
            let merged = taken.merged.contains(&named);
            let parts: Vec<(&str, &str)> = taken
                .parts
                .iter()
                .filter(|(_, part)| part.entry == named)
                .map(|(name, part)| (name.as_str(), part.field.as_str()))
                .filter(|(name, field)| !merged || name != field)
                .collect();
            if !merged && parts.is_empty() {
                continue;
            }
            let Some(entry) = entry.value_with_pending_contracts() else {
                continue;
            };
            let mut entry = nickel.shallow(entry)?;
            if !parts.is_empty() {
                let parts: Vec<(&str, NickelValue)> = parts
                    .into_iter()
                    .filter_map(|(name, field)| Some((name, nickel::field(&entry, field)?)))
                    .collect();
                let parts = nickel.record(parts);
                entry = if merged {
                    let both = nickel.merge(entry, parts);
                    nickel.shallow(both)?
                } else {
                    parts
                };
            }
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
