//! The project the Nickel language server asks gens for: how gens resolves the imports of a
//! file's `gens.ncl`, as resolved paths. What gens generates is written to disk, so the language
//! server, and a definition into it, reads a file:
//!
//! - a registry index goes into the registry's store checkout;
//! - a path registry's index goes into the project's directory in gens's cache, and stands in for
//!   the registry's directory;
//! - the virtual files go into the project's directory in gens's cache.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::Result;
use crate::fetch::{self, LOCK, Pins};
use crate::graph::{self, INDEX};
use crate::host::Access;
use crate::registry::{self, DECLARATION};
use crate::sources::MANIFEST;

/// What gens answers for a file: its project, or `"NotHandled"`, which leaves the file to the
/// language server.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Answer {
    NotHandled(&'static str),
    Project(Project),
}

#[derive(Debug, Serialize)]
pub(crate) struct Project {
    root: PathBuf,
    packages: Packages,
    virtual_files: BTreeMap<String, PathBuf>,
    watch: Vec<PathBuf>,
    evaluate: bool,
}

#[derive(Debug, Serialize)]
struct Packages {
    top_level: BTreeMap<String, PathBuf>,
    packages: Vec<Dependency>,
}

#[derive(Debug, Serialize)]
struct Dependency {
    parent: PathBuf,
    name: String,
    path: PathBuf,
}

/// The project of the nearest `gens.ncl` above `file`. A file in gens's store belongs to the
/// project that imported it, so gens leaves it to the language server, as a file under no
/// `gens.ncl`.
pub(crate) fn answer(file: &Path) -> Result<Answer> {
    let file = std::path::absolute(file)?;
    let store = fetch::store()?;
    if file.starts_with(&store) {
        return Ok(Answer::NotHandled("NotHandled"));
    }
    let Some(root) = file.parent().and_then(crate::root_of) else {
        return Ok(Answer::NotHandled("NotHandled"));
    };
    let imports = registry::imports(
        &root,
        &BTreeMap::new(),
        &Pins::Offline,
        Access::Denied,
        None,
    )?;
    let generated = fetch::cache()?.join("projects").join(directory_name(&root));
    let (mut top_level, mut packages) = imports.graph.package_map();
    for (dir, entries) in &imports.graph.indexes {
        if dir.starts_with(&store) {
            write(&dir.join(INDEX), &graph::index(entries)?)?;
            continue;
        }
        let stand_in = generated.join("registries").join(directory_name(dir));
        let absolute = entries
            .iter()
            .map(|(name, entry)| (name.clone(), dir.join(entry)))
            .collect();
        write(&stand_in.join(INDEX), &graph::index(&absolute)?)?;
        stand_in_for(dir, &stand_in, &mut top_level, &mut packages);
    }
    let mut virtual_files = BTreeMap::new();
    let served = imports.served.virtual_files.iter();
    for (name, text) in served.chain([&imports.host]) {
        let relative = name.trim_start_matches(nickel_lang_core::cache::VIRTUAL_PATH_PREFIX);
        let path = generated.join("virtual").join(relative);
        write(&path, text)?;
        virtual_files.insert((*name).to_owned(), path);
    }
    let mut watch = vec![
        root.join(DECLARATION),
        root.join(LOCK),
        std::env::current_exe()?,
    ];
    watch.extend(
        imports
            .graph
            .dirs
            .values()
            .filter(|dir| !dir.starts_with(&store))
            .map(|dir| dir.join(MANIFEST)),
    );
    watch.extend(imports.served.files.iter().map(|name| root.join(name)));
    watch.sort();
    watch.dedup();
    Ok(Answer::Project(Project {
        root,
        packages: Packages {
            top_level,
            packages: packages
                .into_iter()
                .map(|((parent, name), path)| Dependency { parent, name, path })
                .collect(),
        },
        virtual_files,
        watch,
        evaluate: false,
    }))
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

/// Writes `text` to `path` unless it holds it already, through a file beside it moved into place.
/// A different read-only file there came with its registry, which gens leaves alone.
fn write(path: &Path, text: &str) -> Result<()> {
    if let Ok(existing) = fs::read_to_string(path) {
        if existing == text {
            return Ok(());
        }
        if fs::metadata(path)?.permissions().readonly() {
            return Err(format!(
                "{}: the registry ships its own {INDEX}, and its {MANIFEST} names its packages too",
                path.display()
            )
            .into());
        }
    }
    let parent = path.parent().ok_or("a generated file has no directory")?;
    fs::create_dir_all(parent)?;
    let partial = parent.join(format!(".{}.{}", INDEX, std::process::id()));
    fs::write(&partial, text)?;
    fs::set_permissions(&partial, fs::Permissions::from_mode(0o644))?;
    fs::rename(&partial, path)?;
    Ok(())
}

/// A directory name standing for `path`.
fn directory_name(path: &Path) -> String {
    path.to_string_lossy().trim_matches('/').replace('/', "-")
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
