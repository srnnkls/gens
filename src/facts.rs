//! Facts about the project that file kinds place fragments by, each read by a provider a kind
//! names: `facts = 'cargo_workspace`. A provider reads the project as it is, valid or not, so a
//! sync can repair what it finds, and tells what the project set from what gens last wrote.

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::Result;
use crate::state::State;
use crate::unit::{ProjectFile, UnitPath};

/// A provider of facts about the project.
pub(crate) trait Facts {
    /// The name a kind gives the provider.
    const NAME: &'static str;
    /// The facts, as the kind's rules read them.
    type Data: Serialize;

    fn read(root: &Path, written: &State) -> Result<Self::Data>;
}

/// The facts the named provider reads, as data for the kind's rules.
pub(crate) fn read(name: &str, root: &Path, written: &State) -> Result<serde_json::Value> {
    match name {
        CargoWorkspace::NAME => Ok(serde_json::to_value(CargoWorkspace::read(root, written)?)?),
        RootFiles::NAME => Ok(serde_json::to_value(RootFiles::read(root, written)?)?),
        _ => Err(format!("no provider of facts named '{name}").into()),
    }
}

/// A Cargo project's layout, from its root manifest: whether it is a workspace, the manifests
/// of its member packages, the root's own when it is a package too, and the members whose
/// `[lints]` hold a lint gens did not write, which Cargo refuses beside inherited ones.
pub(crate) struct CargoWorkspace;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Layout {
    workspace: bool,
    members: Vec<String>,
    own_lints: Vec<String>,
}

const MANIFEST: &str = "Cargo.toml";

impl Facts for CargoWorkspace {
    const NAME: &'static str = "cargo_workspace";
    type Data = Layout;

    fn read(root: &Path, written: &State) -> Result<Layout> {
        let manifest = match fs::read_to_string(root.join(MANIFEST)) {
            Ok(text) => text.parse::<toml::Table>()?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(error) => return Err(error.into()),
        };
        let mut members = Vec::new();
        if manifest.contains_key("package") {
            members.push(MANIFEST.to_owned());
        }
        let Some(workspace) = manifest.get("workspace").and_then(toml::Value::as_table) else {
            return Ok(Layout {
                workspace: false,
                members,
                own_lints: Vec::new(),
            });
        };
        let paths = |key: &str| -> Vec<&str> {
            workspace
                .get(key)
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(toml::Value::as_str)
                .collect()
        };
        let excluded = paths("exclude");
        for pattern in paths("members") {
            let pattern = root.join(pattern).join(MANIFEST);
            for found in glob::glob(&pattern.to_string_lossy())? {
                let found = found?;
                let relative = found.strip_prefix(root)?;
                let dir = relative.parent().unwrap_or(Path::new(""));
                if excluded.iter().any(|excluded| dir.starts_with(excluded)) {
                    continue;
                }
                let relative = relative.to_string_lossy().into_owned();
                if !members.contains(&relative) {
                    members.push(relative);
                }
            }
        }
        members.sort();
        let mut own_lints = Vec::new();
        for member in &members {
            let text = fs::read_to_string(root.join(member))?;
            let Some(lints) = text.parse::<toml::Table>()?.remove("lints") else {
                continue;
            };
            let recorded: Vec<UnitPath> = written
                .get(&ProjectFile::parse(member.as_str())?)
                .into_iter()
                .flat_map(|written| written.record.entries.keys().map(UnitPath::recorded))
                .collect();
            let mut leaves = Vec::new();
            leaves_of(UnitPath::top("lints"), &lints, &mut leaves);
            let workspace = UnitPath::top("lints").child("workspace");
            if leaves
                .iter()
                .any(|leaf| *leaf != workspace && !recorded.iter().any(|unit| unit.covers(leaf)))
            {
                own_lints.push(member.clone());
            }
        }
        Ok(Layout {
            workspace: true,
            members,
            own_lints,
        })
    }
}

/// The paths of a value's leaves: what is not a table.
fn leaves_of(path: UnitPath, value: &toml::Value, into: &mut Vec<UnitPath>) {
    match value.as_table() {
        Some(table) => {
            for (key, value) in table {
                leaves_of(path.child(key), value, into);
            }
        }
        None => into.push(path),
    }
}

/// The names of the files in the project root.
pub(crate) struct RootFiles;

impl Facts for RootFiles {
    const NAME: &'static str = "root_files";
    type Data = Vec<String>;

    fn read(root: &Path, _written: &State) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    fn manifest(dir: &Path, text: &str) -> std::result::Result<(), Box<dyn Error>> {
        fs::create_dir_all(dir)?;
        fs::write(dir.join(MANIFEST), text)?;
        Ok(())
    }

    #[test]
    fn a_single_crate_is_its_only_member() -> std::result::Result<(), Box<dyn Error>> {
        let root = tempfile::tempdir()?;
        manifest(root.path(), "[package]\nname = \"a\"\n")?;
        assert_eq!(
            CargoWorkspace::read(root.path(), &State::default())?,
            Layout {
                workspace: false,
                members: vec![MANIFEST.to_owned()],
                own_lints: Vec::new(),
            }
        );
        Ok(())
    }

    #[test]
    fn a_workspace_lists_its_members_but_the_excluded() -> std::result::Result<(), Box<dyn Error>> {
        let root = tempfile::tempdir()?;
        manifest(
            root.path(),
            "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/beta\"]\n",
        )?;
        manifest(
            &root.path().join("crates/alpha"),
            "[package]\nname = \"alpha\"\n\n[lints.clippy]\ntodo = \"deny\"\n",
        )?;
        manifest(
            &root.path().join("crates/beta"),
            "[package]\nname = \"beta\"\n",
        )?;
        fs::create_dir_all(root.path().join("crates/notes"))?;
        assert_eq!(
            CargoWorkspace::read(root.path(), &State::default())?,
            Layout {
                workspace: true,
                members: vec!["crates/alpha/Cargo.toml".to_owned()],
                own_lints: vec!["crates/alpha/Cargo.toml".to_owned()],
            }
        );
        Ok(())
    }
}
