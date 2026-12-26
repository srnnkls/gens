//! The packages gens generates for Nickel to import, as text.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use gens_project::{Date, FILES, Found, GLOB, GitSetting, Host, PATHS, field_name};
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

/// The index as gens evaluates it, with `inputs` and `outputs` hidden in every package: one taken
/// as a field keeps the reference `"tool.toml" = tool` to the entry's package.
///
/// # Errors
///
/// A directory has no Nickel form.
pub fn hiding_index<'a, D: Display>(
    entries: impl IntoIterator<Item = (&'a String, D)>,
) -> Printed<String> {
    Ok(format!(
        "{HIDING}in\n{}|> std.record.map (fun _ => hiding)\n",
        index(entries)?
    ))
}

const HIDING: &str = r#"let hidden = fun package =>
  if std.is_record package then
    ["inputs", "outputs"]
    |> std.array.filter (fun name => std.record.has_field name package)
    |> std.array.fold_left (fun hidden name => hidden & { "%{name}" | not_exported }) {}
  else
    package
in
let hiding = fun entry =>
  std.record.fields entry
  |> std.array.filter (fun name => %record/field_is_defined% name entry)
  |> std.array.fold_left (fun hiding name => hiding & { "%{name}" = hidden entry."%{name}" }) entry
"#;

/// The text of `gens.host`: what `gens init` read, with a failure for each setting git
/// lacks, or for any other command, which reads nothing, a failure for all of it.
///
/// # Errors
///
/// A setting has no Nickel form.
pub fn host(read: Option<&Host>) -> Printed<String> {
    let Some(Host {
        user,
        email,
        remote,
        today,
    }) = read
    else {
        return Ok(
            "let unread = std.fail_with \"gens.host is read by gens init only, through a value \
             marked gens.Init\" in { git = unread, date = unread }"
                .to_owned(),
        );
    };
    let Date { year, .. } = today;
    Ok(format!(
        "{{ git = {{ user = {}, email = {}, remote = {} }}, date = {{ today = \"{today}\", year = \"{year:04}\" }} }}",
        git(GitSetting::User, user.as_deref())?,
        git(GitSetting::Email, email.as_deref())?,
        git(GitSetting::Remote, remote.as_deref())?,
    ))
}

fn git(setting: GitSetting, value: Option<&str>) -> Printed<String> {
    if let Some(value) = value {
        return data::print(value);
    }
    let (key, remedy) = (setting.key(), setting.remedy());
    let reason = data::print(&format!("git has no {key}; add it with `{remedy}`"))?;
    Ok(format!("std.fail_with {reason}"))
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
