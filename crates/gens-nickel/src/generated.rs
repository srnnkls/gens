//! The packages gens generates for Nickel to import, as text.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use gens_project::{FILES, Found, GLOB, PATHS, field_name};
use gens_registries::MinVersion;
use serde::{Serialize, Serializer};

use crate::data::{self, Printed};
use crate::nickel::INDEX;

/// The texts of `gens.files`, `gens.glob` and `gens.paths`, by name.
///
/// # Errors
///
/// A text has no Nickel form.
pub fn lookups(found: &Found) -> Printed<[(&'static str, String); 3]> {
    let paths: BTreeMap<&String, Listed<'_>> = found
        .paths
        .iter()
        .map(|(pattern, paths)| (pattern, Listed(paths)))
        .collect();
    let files = found.files.iter();
    let files: BTreeMap<&String, &String> = files
        .filter_map(|(file, text)| Some((file, text.as_ref()?)))
        .collect();
    Ok([
        (FILES, data::print(&files)?),
        (GLOB, data::print(&found.texts)?),
        (PATHS, data::print(&paths)?),
    ])
}

/// Paths as `gens.paths` holds them: a record of each to an empty one.
struct Listed<'a>(&'a BTreeSet<String>);

#[derive(Serialize)]
struct Empty {}

impl Serialize for Listed<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|path| (path, Empty {})))
    }
}

/// A registry's `main.ncl`: a record importing each entry's.
///
/// # Errors
///
/// A directory has no Nickel form.
pub fn index<'a, D: Display>(
    entries: impl IntoIterator<Item = (&'a String, D)>,
) -> Printed<String> {
    let entries: Vec<String> = entries
        .into_iter()
        .map(|(entry, dir)| {
            let file = data::print(&format!("{dir}/{INDEX}"))?;
            Ok(format!("  {} = import {file},\n", field_name(entry)))
        })
        .collect::<Printed<_>>()?;
    Ok(format!("{{\n{}}}\n", entries.concat()))
}

/// The text of `gens.min_version`: the newest of the minimums the project and its registries name,
/// or a failure when none does.
///
/// # Errors
///
/// The version has no Nickel form.
pub fn min_version(newest: Option<&MinVersion>) -> Printed<String> {
    Ok(match newest {
        Some(newest) => data::print(&newest.to_string())?,
        None => format!(
            "std.fail_with {}",
            data::print(
                &"gens.min_version: neither gens.ncl nor a registry names the oldest gens it allows, as `gens = \"0.3.0\"`"
            )?
        ),
    })
}
