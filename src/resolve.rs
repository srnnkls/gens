//! The package driver the Nickel language server runs for `gens.ncl`: `gens resolve FILE`
//! resolves the imports of the file's project to package roots, offline, and prints them with the
//! files whose change makes them stale. What gens generates is written to disk, so the language
//! server, and a definition into it, reads a file:
//!
//! - a registry index goes into the registry's store checkout;
//! - a path registry's index, and the packages serving the project's files and the host, go into
//!   the project's directory in gens's cache.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::defaults;
use crate::fetch::{self, Fetcher, LOCK, Pins};
use crate::graph::{self, INDEX};
use crate::host::Access;
use crate::registry::{self, DECLARATION};
use crate::sources::{MANIFEST, Registry};

/// What gens answers for a file: its project's resolution, or `"NotHandled"`, which leaves the
/// file to the language server.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Answer {
    NotHandled(&'static str),
    Resolved(Resolved),
}

#[derive(Debug, Serialize)]
pub(crate) struct Resolved {
    packages: Packages,
    watch: Vec<PathBuf>,
    evaluate: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Packages {
    top_level: BTreeMap<String, PathBuf>,
    packages: Vec<Dependency>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Dependency {
    parent: PathBuf,
    name: String,
    path: PathBuf,
}

/// Where gens keeps the packages a project last resolved to, in the project's directory in its cache.
const LAST: &str = "resolved.json";

/// The resolution of the nearest `gens.ncl` above `file`. A file in gens's store belongs to the
/// project that imported it, so gens leaves it to the language server, as a file under no
/// `gens.ncl`. A project gens cannot resolve now, as one whose `gens.ncl` does not parse or whose
/// registries are not fetched yet, is answered with the packages it last resolved to that remain,
/// its error printed, and with the files whose change may resolve it watched.
pub(crate) fn answer(file: &Path) -> Result<Answer> {
    let file = std::path::absolute(file)?;
    let store = fetch::store()?;
    if file.starts_with(&store) {
        return Ok(Answer::NotHandled("NotHandled"));
    }
    let Some(root) = file.parent().and_then(crate::root_of) else {
        return Ok(Answer::NotHandled("NotHandled"));
    };
    let mut watch = vec![
        root.join(DECLARATION),
        root.join(LOCK),
        std::env::current_exe()?,
    ];
    let last = registry::project_dir(&root)?.join(LAST);
    let packages = match resolve(&root, &store) {
        Ok((packages, inputs)) => {
            watch.extend(inputs);
            write(&last, &serde_json::to_string_pretty(&packages)?)?;
            packages
        }
        Err(error) => {
            eprintln!("error: {error}");
            let pinned = Fetcher::open(&root, Pins::Offline).map(|fetcher| fetcher.before());
            watch.extend(
                pinned
                    .unwrap_or_default()
                    .into_values()
                    .map(|commit| store.join(commit)),
            );
            watch.extend(path_registries(&root));
            remaining(&last)
        }
    };
    watch.sort();
    watch.dedup();
    Ok(Answer::Resolved(Resolved {
        packages,
        watch,
        evaluate: false,
    }))
}

/// The packages written to `path` whose directories remain.
fn remaining(path: &Path) -> Packages {
    let mut packages: Packages = fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    packages.top_level.retain(|_, dir| dir.is_dir());
    packages
        .packages
        .retain(|dependency| dependency.path.is_dir());
    packages
}

/// The directories of the path registries `gens.ncl` declares, as far as it parses.
fn path_registries(root: &Path) -> Vec<PathBuf> {
    let Ok(registries) = registry::registries(root) else {
        return Vec::new();
    };
    registries
        .into_values()
        .filter_map(|registry| match registry {
            Registry::Path(dir) => {
                let dir = root.join(dir);
                Some(fs::canonicalize(&dir).unwrap_or(dir))
            }
            Registry::Git { .. } => None,
        })
        .collect()
}

/// The package map of the project at `root`, with what gens generates for it written, and the
/// files besides `gens.ncl`, `gens.lock` and gens itself whose change makes it stale.
fn resolve(root: &Path, store: &Path) -> Result<(Packages, Vec<PathBuf>)> {
    let imports = registry::imports(
        root,
        &BTreeMap::new(),
        &Pins::Offline,
        Access::Denied,
        &registry::Drafts::new(),
    )?;
    let project = registry::project_dir(root)?;
    let (mut top_level, mut packages) = (imports.top_level, imports.packages);
    for (dir, entries) in &imports.graph.indexes {
        if dir.starts_with(store) {
            write_index(&dir.join(INDEX), &graph::index(entries)?)?;
            continue;
        }
        let stand_in = project
            .join("registries")
            .join(&crate::text::hash(dir.as_os_str().as_encoded_bytes())[..16]);
        let absolute = entries
            .iter()
            .map(|(name, entry)| (name.clone(), dir.join(entry)))
            .collect();
        write_index(&stand_in.join(INDEX), &graph::index(&absolute)?)?;
        stand_in_for(dir, &stand_in, &mut top_level, &mut packages);
    }
    for package in &imports.generated {
        write(&package.dir.join(INDEX), &package.text)?;
    }
    let mut watch = Vec::new();
    for dir in imports.graph.dirs.values() {
        if !dir.starts_with(store) {
            watch.push(dir.join(MANIFEST));
            watch.extend(defaults::sources(dir)?);
        }
    }
    watch.extend(imports.read.iter().map(|name| root.join(name)));
    let packages = Packages {
        top_level,
        packages: packages
            .into_iter()
            .map(|((parent, name), path)| Dependency { parent, name, path })
            .collect(),
    };
    Ok((packages, watch))
}

/// Makes `stand_in` take the place of `dir` in the package map: imports of the registry load the
/// stand-in, and files the stand-in imports resolve their packages as the registry's own do.
fn stand_in_for(
    dir: &Path,
    stand_in: &Path,
    top_level: &mut BTreeMap<String, PathBuf>,
    packages: &mut BTreeMap<(PathBuf, String), PathBuf>,
) {
    for path in top_level.values_mut().chain(packages.values_mut()) {
        if path == dir {
            stand_in.clone_into(path);
        }
    }
    let own: Vec<_> = packages
        .iter()
        .filter(|((parent, _), _)| parent == dir)
        .map(|((_, name), path)| ((stand_in.to_owned(), name.clone()), path.clone()))
        .collect();
    packages.extend(own);
}

/// Writes a registry's index, unless the registry ships a different, read-only one.
fn write_index(path: &Path, text: &str) -> Result<()> {
    if let Ok(existing) = fs::read_to_string(path)
        && existing != text
        && fs::metadata(path)?.permissions().readonly()
    {
        return Err(format!(
            "{}: the registry ships its own {INDEX}, and its {MANIFEST} names its packages too",
            path.display()
        )
        .into());
    }
    write(path, text)
}

/// Writes `text` to `path` unless it holds it already, through a file beside it moved into place.
fn write(path: &Path, text: &str) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|existing| existing == text) {
        return Ok(());
    }
    let parent = path.parent().ok_or("a generated file has no directory")?;
    fs::create_dir_all(parent)?;
    let name = path.file_name().ok_or("a generated file has no name")?;
    let partial = parent.join(format!(
        ".{}.{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    fs::write(&partial, text)?;
    fs::set_permissions(&partial, fs::Permissions::from_mode(0o644))?;
    fs::rename(&partial, path)?;
    Ok(())
}

/// Registers `gens resolve` as the Nickel language server's package driver for `gens.ncl`, when
/// the registration is missing or differs. A failure is a warning.
pub(crate) fn register() {
    if let Err(error) = registration().and_then(|(path, text)| write(&path, &text)) {
        eprintln!("warning: registering gens with the Nickel language server: {error}");
    }
}

/// The registration's path in the drivers directory of Nickel's data directory, where the
/// language server reads it, and its text. The command is gens as `PATH` finds it, so a version
/// manager's shim keeps choosing the version per project.
fn registration() -> Result<(PathBuf, String)> {
    let data = dirs::data_dir().ok_or("no data directory")?;
    let nickel = if cfg!(target_os = "macos") {
        data.join("org.nickel-lang.nickel")
    } else {
        data.join("nickel")
    };
    let program = on_path("gens").map_or_else(std::env::current_exe, Ok)?;
    let driver = serde_json::json!({
        "marker": DECLARATION,
        "command": [program, "resolve"],
    });
    let text = serde_json::to_string_pretty(&driver)? + "\n";
    Ok((nickel.join("nls/drivers/gens.json"), text))
}

/// The executable `name` the directories of `PATH` hold first.
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| {
            fs::metadata(path)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_takes_a_path_registrys_place() {
        let dir = PathBuf::from("/repo");
        let stand_in = PathBuf::from("/cache/repo");
        let core = PathBuf::from("/store/core");
        let mut top_level = BTreeMap::from([
            ("loqui".to_owned(), dir.clone()),
            ("gens".to_owned(), core.clone()),
        ]);
        let mut packages = BTreeMap::from([((dir.clone(), "gens".to_owned()), core.clone())]);
        stand_in_for(&dir, &stand_in, &mut top_level, &mut packages);
        assert_eq!(top_level["loqui"], stand_in);
        assert_eq!(top_level["gens"], core);
        assert_eq!(packages[&(dir, "gens".to_owned())], core);
        assert_eq!(packages[&(stand_in, "gens".to_owned())], core);
    }

    #[test]
    fn not_handled_prints_as_its_name() {
        let printed = serde_json::to_string(&Answer::NotHandled("NotHandled")).unwrap();
        assert_eq!(printed, r#""NotHandled""#);
    }
}
