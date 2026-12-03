//! Evaluates the project's `gens.ncl` with Nickel and reads what each package part declares.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use malachite::base::num::conversion::traits::RoundingFrom;
use malachite::base::rounding_modes::RoundingMode;
use meros::{Declared, Policy, Value};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::term::record::Field;

use crate::Result;
use crate::declaration::{FileDeclaration, PartDeclaration};
use crate::nickel::{self, Nickel};
use crate::unit::{Container, Origin, ProjectFile, UnitPath};

const DECLARATION: &str = "gens.ncl";
// shortcut: the std library is found in the source tree; ship it with the binary once this leaves the prototype.
const STDLIB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/nickel/std");

/// What each package part declares, with every seeded unit the project changed kept in sync.
// shortcut: registries are local directories; fetch and pin them (phora, gens.lock) once this leaves the prototype.
pub(crate) fn parts(root: &Path, registries: &[PathBuf]) -> Result<Vec<PartDeclaration>> {
    let mut nickel = Nickel::new(std::iter::once(STDLIB.into()).chain(registries.iter().cloned()));
    let declaration = nickel.load(&root.join(DECLARATION))?;
    let files = inputs(&mut nickel, &declaration, root)?;
    let project = project(&mut nickel, root, &files)?;
    let declared = nickel.merge(declaration, project.clone());
    let declared = packages(&mut nickel, declared)?;
    for (name, package) in &declared {
        if let Some(required) = package
            .requires
            .iter()
            .find(|required| !declared.contains_key(*required))
        {
            return Err(
                format!("{name} requires {required}, which gens.ncl does not merge").into(),
            );
        }
    }
    let proposed = proposals(&mut nickel, registries, &declared)?;
    let proposed = nickel.merge(proposed, project);
    let proposed: Vec<PartDeclaration> = packages(&mut nickel, proposed)?
        .into_values()
        .flat_map(|package| package.parts)
        .collect();
    Ok(declared
        .into_values()
        .flat_map(|package| package.parts)
        .map(|mut part| {
            match proposed
                .iter()
                .find(|proposal| proposal.origin == part.origin)
            {
                Some(proposal) => part.note_project_values(proposal),
                None => part.note_unregistered(),
            }
            part
        })
        .collect())
}

/// A package as evaluated: the packages it requires and what its parts declare.
struct Package {
    requires: Vec<String>,
    parts: Vec<PartDeclaration>,
}

/// The packages a record holds. A package lists the packages it `requires` and its `values`:
/// per part, a record of project files.
fn packages(nickel: &mut Nickel, record: NickelValue) -> Result<BTreeMap<String, Package>> {
    let record = nickel.shallow(record)?;
    let mut packages = BTreeMap::new();
    for (name, package) in package_fields(&record)? {
        let package = nickel.shallow(package)?;
        let requires = match nickel::field(&package, "requires") {
            Some(requires) => nickel.shallow(requires)?,
            None => nickel.record([]),
        };
        let requires = nickel::fields(&requires)
            .map(|(required, _)| required.to_owned())
            .collect();
        let values = match nickel::field(&package, "values") {
            Some(values) => nickel.deep(values)?,
            None => nickel.record([]),
        };
        let parts = nickel::fields(&values)
            .map(|(part, files)| {
                let origin = Origin::new(&name, part);
                let files = files.value.as_ref().ok_or(format!("{origin}: no files"))?;
                Ok(PartDeclaration {
                    files: files_declared(files)?,
                    origin,
                })
            })
            .collect::<Result<_>>()?;
        packages.insert(name, Package { requires, parts });
    }
    Ok(packages)
}

/// The packages of an evaluated record: its fields but the hidden `project`.
fn package_fields(record: &NickelValue) -> Result<Vec<(String, NickelValue)>> {
    if record.as_record().is_none() {
        return Err("gens.ncl is a record of packages".into());
    }
    nickel::fields(record)
        .filter(|(_, field)| !nickel::is_hidden(field))
        .map(|(name, field)| {
            let package = field
                .value_with_pending_contracts()
                .ok_or(format!("{name}: no package"))?;
            Ok((name.to_owned(), package))
        })
        .collect()
}

/// What gens knows of the project, as the hidden field `project`: its files, parsed.
fn project(nickel: &mut Nickel, root: &Path, files: &[PathBuf]) -> Result<NickelValue> {
    let mut loaded = Vec::new();
    for file in files {
        loaded.push((
            file.to_string_lossy().into_owned(),
            nickel.load(&root.join(file))?,
        ));
    }
    let files = nickel.record(
        loaded
            .iter()
            .map(|(name, value)| (name.as_str(), value.clone())),
    );
    let project = nickel.record([("files", files)]);
    Ok(nickel.hidden("project", project))
}

/// The registry entries the declaration merges, as the registries write them: a registry's
/// `gens.ncl` names its entries, and an entry is taken when gens.ncl merges all its packages.
fn proposals(
    nickel: &mut Nickel,
    registries: &[PathBuf],
    declared: &BTreeMap<String, Package>,
) -> Result<NickelValue> {
    let mut proposed = nickel.record([]);
    for registry in registries {
        for index in glob::glob(&registry.join("*").join(DECLARATION).to_string_lossy())? {
            let index = nickel.load(&index?)?;
            let index = nickel.shallow(index)?;
            for (_, entry) in nickel::fields(&index) {
                let Some(entry) = entry.value_with_pending_contracts() else {
                    continue;
                };
                let entry = nickel.shallow(entry)?;
                let packages: Vec<&str> = nickel::fields(&entry)
                    .map(|(name, _)| name)
                    .filter(|name| *name != "project")
                    .collect();
                let merged = packages
                    .iter()
                    .all(|package| declared.contains_key(*package));
                if !packages.is_empty() && merged {
                    proposed = nickel.merge(proposed, entry);
                }
            }
        }
    }
    Ok(proposed)
}

/// The packages' input files, relative to the root: each package's `inputs` lists globs over
/// the files loaded so far, until the files they match stop changing.
fn inputs(nickel: &mut Nickel, declaration: &NickelValue, root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for _round in 0..8 {
        let project = project(nickel, root, &files)?;
        let record = nickel.merge(declaration.clone(), project);
        let record = nickel.shallow(record)?;
        let mut matched = BTreeSet::new();
        for (_, package) in package_fields(&record)? {
            let package = nickel.shallow(package)?;
            let Some(globs) = nickel::field(&package, "inputs") else {
                continue;
            };
            let globs = nickel.deep(globs)?;
            let globs = globs.as_array().ok_or("`inputs` is a list of globs")?;
            for glob in globs.iter() {
                let glob = glob.as_string().ok_or("`inputs` is a list of globs")?;
                for file in glob::glob(&root.join(glob.as_str()).to_string_lossy())? {
                    matched.insert(file?.strip_prefix(root)?.to_owned());
                }
            }
        }
        let matched: Vec<_> = matched.into_iter().collect();
        if matched == files {
            return Ok(files);
        }
        files = matched;
    }
    Err("`inputs` did not settle within 8 rounds".into())
}

/// The units one part declares, per file.
fn files_declared(files: &NickelValue) -> Result<BTreeMap<ProjectFile, FileDeclaration>> {
    if files.as_record().is_none() {
        return Err("a part is a record of files".into());
    }
    nickel::fields(files)
        .map(|(file, values)| {
            let values = values.value.as_ref().ok_or(format!("{file}: no values"))?;
            if values.as_record().is_none() {
                return Err(format!("{file}: expected a record").into());
            }
            let mut declaration = FileDeclaration::default();
            for (key, field) in nickel::fields(values) {
                split_field(
                    UnitPath::top(key),
                    field,
                    &Policy::Enforce,
                    &mut declaration,
                )?;
            }
            Ok((ProjectFile::parse(file)?, declaration))
        })
        .collect()
}

/// Splits a field's value under the policy its contracts mark: `core.Seed` writes once.
fn split_field(
    path: UnitPath,
    field: &Field,
    policy: &Policy,
    into: &mut FileDeclaration,
) -> Result<()> {
    let Some(value) = &field.value else {
        return Ok(());
    };
    if nickel::has_contract(field, "Seed") {
        split(path, value, &Policy::CreateOnly, into)
    } else {
        split(path, value, policy, into)
    }
}

/// Splits a declared value into the units it owns: a record's fields and a list's elements one
/// by one, down to plain values. `core.freeze` owns a value as written.
fn split(
    path: UnitPath,
    expr: &NickelValue,
    policy: &Policy,
    into: &mut FileDeclaration,
) -> Result<()> {
    let declared = |value| Declared {
        value,
        policy: policy.clone(),
    };
    if let Some(variant) = expr.as_enum_variant() {
        return match (variant.tag.label(), &variant.arg) {
            ("Freeze", Some(frozen)) => {
                into.units.insert(path, declared(value(frozen)?));
                Ok(())
            }
            (tag, _) => Err(format!("{path}: unknown mark '{tag}").into()),
        };
    }
    if expr.as_record().is_some() {
        into.containers.insert(path.clone(), Container::Members);
        for (key, field) in nickel::fields(expr) {
            split_field(path.child(key), field, policy, into)?;
        }
        return Ok(());
    }
    let value = value(expr)?;
    if let Value::List(items) = &value {
        if items
            .iter()
            .any(|item| matches!(item, Value::Map(_) | Value::List(_)))
        {
            return Err(format!(
                "{path}: elements of a list of tables have no identity; use core.freeze"
            )
            .into());
        }
        into.containers.insert(path.clone(), Container::Set);
    }
    into.units.insert(path, declared(value));
    Ok(())
}

/// Reads an evaluated Nickel value as a meros value.
fn value(expr: &NickelValue) -> Result<Value> {
    if expr.as_record().is_some() {
        nickel::fields(expr)
            .filter_map(|(key, field)| field.value.as_ref().map(|field| (key, field)))
            .map(|(key, field)| Ok((key.to_owned(), value(field)?)))
            .collect::<Result<_>>()
            .map(Value::Map)
    } else if let Some(array) = expr.as_array() {
        array
            .into_opt()
            .into_iter()
            .flat_map(|array| array.array.iter())
            .map(value)
            .collect::<Result<_>>()
            .map(Value::List)
    } else if let Some(text) = expr.as_string() {
        Ok(Value::String(text.as_str().to_owned()))
    } else if let Some(boolean) = expr.as_bool() {
        Ok(Value::Boolean(boolean))
    } else if let Some(number) = expr.as_number() {
        Ok(i64::try_from(number).map_or_else(
            |_| Value::Float(f64::rounding_from(number, RoundingMode::Nearest).0),
            Value::Integer,
        ))
    } else {
        Err("a fragment value has no TOML form".into())
    }
}
