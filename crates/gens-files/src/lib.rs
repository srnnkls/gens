//! Reads and writes a project's files, and the files gens generates.

#![forbid(unsafe_code)]
#![deny(clippy::wildcard_enum_match_arm)]
#![expect(
    clippy::disallowed_methods,
    reason = "adapter: reads and writes the project's files"
)]
#![expect(
    clippy::disallowed_types,
    reason = "adapter: walks the project's files"
)]

mod look_up;

use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

pub use look_up::{LookUpError, look_up, nickel_files, nickel_names};

/// The bytes a file holds, none when it is absent.
///
/// # Errors
///
/// Fails for a file that cannot be read.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Gives a file a text unless it holds it already: written aside and moved into place, so a
/// reader never sees it partly written. The file keeps its permissions, and a link leads on to
/// the file it names.
///
/// # Errors
///
/// Fails for a file or a directory that cannot be written.
pub fn replace(path: &Path, text: &str) -> io::Result<()> {
    if fs::read(path).is_ok_and(|held| held == text.as_bytes()) {
        return Ok(());
    }
    let real = real(path);
    let dir = real.parent().unwrap_or(Path::new(""));
    fs::create_dir_all(dir)?;
    let mut name = OsString::from(".");
    name.push(real.file_name().unwrap_or_default());
    name.push(format!(".gens-{}", std::process::id()));
    let aside = dir.join(name);
    let placed = fs::write(&aside, text)
        .and_then(|()| match fs::metadata(&real) {
            Ok(held) => fs::set_permissions(&aside, held.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| fs::rename(&aside, &real));
    if placed.is_err() {
        let _ = fs::remove_file(&aside);
    }
    placed
}

/// The file a path leads to through links, though it be absent.
fn real(path: &Path) -> PathBuf {
    match (fs::canonicalize(path), fs::read_link(path)) {
        (Ok(real), _) => real,
        (Err(error), Ok(named)) if error.kind() == ErrorKind::NotFound => {
            real(&path.with_file_name("").join(named))
        }
        (Err(_), _) => path.to_owned(),
    }
}

/// Removes a file, and the directories below `root` it leaves empty.
///
/// # Errors
///
/// Fails for a file that cannot be removed.
pub fn remove(root: &Path, path: &Path) -> io::Result<()> {
    fs::remove_file(path)?;
    let mut dir = path.parent();
    while let Some(parent) = dir.filter(|dir| *dir != root && dir.starts_with(root)) {
        if fs::remove_dir(parent).is_err() {
            break;
        }
        dir = parent.parent();
    }
    Ok(())
}

/// Whether a file carries an execute bit.
///
/// # Errors
///
/// Fails for a file that is absent.
pub fn executes(path: &Path) -> io::Result<bool> {
    Ok(fs::metadata(path)?.permissions().mode() & 0o111 != 0)
}

/// Sets the execute bits wherever the file is readable, as git checks out an executable.
///
/// # Errors
///
/// Fails for a file whose permissions cannot be changed.
pub fn execute(path: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    let mode = permissions.mode();
    permissions.set_mode(mode | (mode & 0o444) >> 2);
    fs::set_permissions(path, permissions)
}

/// Writes a directory of read-only files, by their paths inside it, unless it is there: written
/// aside and moved into place whole, so a reader never sees a partial one.
///
/// # Errors
///
/// Fails for a directory that cannot be written.
pub fn install(dir: &Path, files: &[(&str, &str)]) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let mut name = OsString::from(".");
    name.push(dir.file_name().unwrap_or_default());
    name.push(format!(".{}", std::process::id()));
    let aside = dir.with_file_name(name);
    for (path, text) in files {
        let path = aside.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, text)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444))?;
    }
    if let Err(error) = fs::rename(&aside, dir) {
        fs::remove_dir_all(&aside)?;
        if !dir.is_dir() {
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn names(dir: &Path) -> Vec<PathBuf> {
        let mut names: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into())
            .collect();
        names.sort();
        names
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn an_absent_file_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(&dir.path().join("a")).unwrap(), None);
        assert!(read(dir.path()).is_err());
    }

    #[test]
    fn a_replaced_file_keeps_its_permissions_and_the_links_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let (file, link) = (dir.path().join("real/run.sh"), dir.path().join("run.sh"));
        replace(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
        symlink("real/run.sh", &link).unwrap();
        replace(&link, "new").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(mode(&file), 0o750);
        assert_eq!(names(&dir.path().join("real")), [Path::new("run.sh")]);
    }

    #[test]
    fn a_link_to_an_absent_file_leads_to_the_one_written() {
        let dir = tempfile::tempdir().unwrap();
        let (link, onward) = (dir.path().join("link"), dir.path().join("onward"));
        symlink("onward", &link).unwrap();
        symlink("absent/file", &onward).unwrap();
        replace(&link, "text").unwrap();
        assert!(fs::symlink_metadata(&onward).unwrap().is_symlink());
        assert_eq!(
            fs::read_to_string(dir.path().join("absent/file")).unwrap(),
            "text"
        );
        assert_eq!(fs::read_to_string(&link).unwrap(), "text");
        let (around, about) = (dir.path().join("around"), dir.path().join("about"));
        symlink("about", &around).unwrap();
        symlink("around", &about).unwrap();
        replace(&around, "text").unwrap();
        assert_eq!(fs::read_to_string(&around).unwrap(), "text");
    }

    #[test]
    fn a_file_holding_the_text_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        replace(&file, "text").unwrap();
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        let again = replace(&file, "text");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        again.unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn a_file_that_cannot_be_moved_into_place_leaves_nothing_aside() {
        let dir = tempfile::tempdir().unwrap();
        let taken = dir.path().join("a");
        fs::create_dir(&taken).unwrap();
        assert!(replace(&taken, "text").is_err());
        assert_eq!(names(dir.path()), [Path::new("a")]);
    }

    #[test]
    fn a_removed_file_takes_the_directories_it_leaves_empty() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        replace(&root.join("a/b/c"), "").unwrap();
        replace(&root.join("a/d"), "").unwrap();
        remove(&root, &root.join("a/b/c")).unwrap();
        assert_eq!(names(&root.join("a")), [Path::new("d")]);
        remove(&root, &root.join("a/d")).unwrap();
        assert_eq!(names(&root), [] as [&Path; 0]);
        assert!(remove(&root, &root.join("a/d")).is_err());
    }

    #[test]
    fn whoever_reads_an_executable_may_run_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        for (held, set) in [(0o644, 0o755), (0o600, 0o700), (0o640, 0o750)] {
            fs::write(&file, "").unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(held)).unwrap();
            assert!(!executes(&file).unwrap());
            execute(&file).unwrap();
            assert!(executes(&file).unwrap());
            assert_eq!(mode(&file), set);
        }
    }

    #[test]
    fn a_directory_is_installed_whole_and_once() {
        let dir = tempfile::tempdir().unwrap();
        let core = dir.path().join("store/core");
        install(&core, &[("main.ncl", "1"), ("facts/a.ncl", "2")]).unwrap();
        assert_eq!(fs::read_to_string(core.join("facts/a.ncl")).unwrap(), "2");
        assert_eq!(mode(&core.join("main.ncl")), 0o444);
        install(&core, &[("main.ncl", "3")]).unwrap();
        assert_eq!(fs::read_to_string(core.join("main.ncl")).unwrap(), "1");
        assert_eq!(names(&dir.path().join("store")), [Path::new("core")]);
    }
}
