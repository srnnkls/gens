//! gens's core library, built into gens and written into the store for Nickel to import.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::cache;
use crate::text::hash;

/// The core library's files, by their path inside it.
const FILES: [(&str, &str); 6] = [
    ("main.ncl", include_str!("../core/main.ncl")),
    ("facts.ncl", include_str!("../core/facts.ncl")),
    ("host.ncl", include_str!("../core/host.ncl")),
    ("facts/cargo.ncl", include_str!("../core/facts/cargo.ncl")),
    (
        "layouts/cargo.ncl",
        include_str!("../core/layouts/cargo.ncl"),
    ),
    (
        "layouts/rustfmt.ncl",
        include_str!("../core/layouts/rustfmt.ncl"),
    ),
];
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The core library's directory, named by the files' digest.
pub(crate) fn path() -> Result<PathBuf> {
    let bytes: Vec<u8> = FILES
        .iter()
        .flat_map(|(path, text)| [path.as_bytes(), b"\0", text.as_bytes(), b"\0"])
        .flatten()
        .copied()
        .collect();
    Ok(cache::store()?.join(format!("gens-{VERSION}-{}", &hash(&bytes)[..16])))
}

/// Writes the core library to its directory, unless it is there.
pub(crate) fn install(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let partial = dir.with_file_name(format!(".gens-{VERSION}.{}", std::process::id()));
    for (path, text) in FILES {
        let path = partial.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, text)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444))?;
    }
    if let Err(error) = fs::rename(&partial, dir) {
        fs::remove_dir_all(&partial)?;
        if !dir.is_dir() {
            return Err(error.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn sources(core: &Path, dir: &Path, into: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(core, &path, into);
            } else if path.extension().is_some_and(|extension| extension == "ncl") {
                into.insert(path.strip_prefix(core).unwrap().display().to_string());
            }
        }
    }

    #[test]
    fn every_core_file_is_built_in() {
        let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("core");
        let mut files = BTreeSet::new();
        sources(&core, &core, &mut files);
        let built_in: BTreeSet<String> = FILES.iter().map(|(path, _)| (*path).to_owned()).collect();
        assert_eq!(files, built_in);
    }
}
