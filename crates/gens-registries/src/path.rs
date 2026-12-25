//! Paths as a `gens.ncl` writes them, separated by `/`.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

/// The path from a directory to itself or to something below it.
#[derive(Debug, Clone)]
pub struct Below(String);

/// A directory below another one, by its path from there. `in/core` and `in//core/` are one
/// directory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Inside(Below);

/// A path that names no directory below the one it starts from.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is no directory inside")]
pub struct Outside(pub String);

/// The path of a directory, absolute or from the directory of the file naming it.
#[derive(Debug, Clone)]
pub struct LocalPath(String);

/// A directory of this machine, by its absolute path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dir(Vec<u8>);

/// A file of this machine, by its absolute path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePath(Vec<u8>);

/// A path that depends on the directory it is read in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is no absolute path")]
pub struct NotAbsolute(String);

/// A path that is not absolute or names no file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is no absolute path of a file")]
pub struct NoFile(String);

fn joined<'a>(steps: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut path = Vec::new();
    for step in steps {
        path.push(b'/');
        path.extend_from_slice(step);
    }
    path
}

fn steps(path: &[u8]) -> impl Iterator<Item = &[u8]> {
    path.split(|byte| *byte == b'/')
        .filter(|step| !step.is_empty() && *step != b".")
}

impl Below {
    /// The path as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The extension of the name it ends in.
    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        let mut steps = self.0.split('/').rev();
        let name = steps.find(|step| !matches!(*step, "" | "."))?;
        let (stem, extension) = name.rsplit_once('.')?;
        (!stem.is_empty()).then_some(extension)
    }
}

impl TryFrom<String> for Below {
    type Error = Outside;

    fn try_from(path: String) -> Result<Self, Outside> {
        let anchored = path.starts_with('/') || path == "." || path.starts_with("./");
        if anchored || steps(path.as_bytes()).any(|step| step == b"..") {
            return Err(Outside(path));
        }
        Ok(Self(path))
    }
}

impl Ord for Below {
    fn cmp(&self, other: &Self) -> Ordering {
        steps(self.0.as_bytes()).cmp(steps(other.0.as_bytes()))
    }
}

impl PartialOrd for Below {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Below {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Below {}

impl fmt::Display for Below {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Inside {
    /// The path as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl TryFrom<String> for Inside {
    type Error = Outside;

    fn try_from(path: String) -> Result<Self, Outside> {
        let below = Below::try_from(path)?;
        if steps(below.0.as_bytes()).next().is_none() {
            return Err(Outside(below.0));
        }
        Ok(Self(below))
    }
}

impl fmt::Display for Inside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl LocalPath {
    /// The path as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn is_absolute(&self) -> bool {
        self.0.starts_with('/')
    }
}

impl From<&str> for LocalPath {
    fn from(path: &str) -> Self {
        Self(path.to_owned())
    }
}

impl From<String> for LocalPath {
    fn from(path: String) -> Self {
        Self(path)
    }
}

impl PartialEq for LocalPath {
    fn eq(&self, other: &Self) -> bool {
        self.is_absolute() == other.is_absolute()
            && steps(self.0.as_bytes()).eq(steps(other.0.as_bytes()))
    }
}

impl Eq for LocalPath {}

impl TryFrom<&[u8]> for Dir {
    type Error = NotAbsolute;

    fn try_from(path: &[u8]) -> Result<Self, NotAbsolute> {
        if path.starts_with(b"/") {
            Ok(Self::of(steps(path)))
        } else {
            Err(NotAbsolute(String::from_utf8_lossy(path).into_owned()))
        }
    }
}

impl Dir {
    fn of<'a>(steps: impl IntoIterator<Item = &'a [u8]>) -> Self {
        let mut path = joined(steps);
        if path.is_empty() {
            path.push(b'/');
        }
        Self(path)
    }

    fn below<'p>(&self, path: &'p [u8]) -> Option<impl Iterator<Item = &'p [u8]>> {
        let mut below = steps(path);
        steps(&self.0)
            .all(|step| below.next() == Some(step))
            .then_some(below)
    }

    /// The path's bytes, which need not be UTF-8.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// A directory inside this one.
    #[must_use]
    pub fn join(&self, inside: &Inside) -> Self {
        Self::of(steps(&self.0).chain(steps(inside.as_str().as_bytes())))
    }

    /// The directory a file here names by its path, each `..` taking back the step before it.
    #[must_use]
    pub fn resolve(&self, path: &LocalPath) -> Self {
        let from: &[u8] = if path.is_absolute() { b"" } else { &self.0 };
        let mut resolved = Vec::new();
        for step in steps(from).chain(steps(path.0.as_bytes())) {
            if step == b".." {
                resolved.pop();
            } else {
                resolved.push(step);
            }
        }
        Self::of(resolved)
    }

    /// Whether `other` is this directory or lies in it.
    #[must_use]
    pub fn holds(&self, other: &Self) -> bool {
        self.below(&other.0).is_some()
    }

    /// The file `name` in this directory.
    #[must_use]
    pub fn file(&self, name: &str) -> FilePath {
        FilePath(joined(steps(&self.0).chain([name.as_bytes()])))
    }

    /// Whether a file lies in this directory or below it.
    #[must_use]
    pub fn contains(&self, file: &FilePath) -> bool {
        self.below(&file.0).is_some()
    }
}

impl Ord for Dir {
    fn cmp(&self, other: &Self) -> Ordering {
        steps(&self.0).cmp(steps(&other.0))
    }
}

impl PartialOrd for Dir {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl TryFrom<&[u8]> for FilePath {
    type Error = NoFile;

    fn try_from(path: &[u8]) -> Result<Self, NoFile> {
        let named = steps(path).last().is_some_and(|name| name != b"..");
        if path.starts_with(b"/") && named {
            Ok(Self(joined(steps(path))))
        } else {
            Err(NoFile(String::from_utf8_lossy(path).into_owned()))
        }
    }
}

impl FilePath {
    fn name(&self) -> Option<&[u8]> {
        steps(&self.0).last()
    }

    /// The path's bytes, which need not be UTF-8.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The directory it lies in.
    #[must_use]
    pub fn dir(&self) -> Dir {
        let mut above: Vec<&[u8]> = steps(&self.0).collect();
        above.pop();
        Dir::of(above)
    }

    /// Whether it is called `name`.
    #[must_use]
    pub fn is_named(&self, name: &str) -> bool {
        self.name() == Some(name.as_bytes())
    }

    /// Whether `extension` follows its name, as in `a.ncl`.
    #[must_use]
    pub fn has_extension(&self, extension: &str) -> bool {
        let stem = self
            .name()
            .and_then(|name| name.strip_suffix(extension.as_bytes())?.strip_suffix(b"."));
        stem.is_some_and(|stem| !stem.is_empty())
    }

    /// The path leading to it from a directory above it, as text.
    #[must_use]
    pub fn below(&self, dir: &Dir) -> Option<String> {
        let path = joined(dir.below(&self.0)?);
        let path = path.strip_prefix(b"/").unwrap_or(&path);
        Some(String::from_utf8_lossy(path).into_owned())
    }
}

impl Ord for FilePath {
    fn cmp(&self, other: &Self) -> Ordering {
        steps(&self.0).cmp(steps(&other.0))
    }
}

impl PartialOrd for FilePath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for FilePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.0))
    }
}

impl fmt::Display for Dir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;

    fn dir(path: &str) -> Dir {
        path.as_bytes().try_into().unwrap()
    }

    #[test]
    fn a_directory_inside_stays_below_where_it_starts() {
        for path in ["core", "in/core", "in/./core", "in//core", "in/core/"] {
            assert!(Inside::try_from(path.to_owned()).is_ok(), "{path}");
        }
        for path in ["", ".", "./core", "/core", "..", "../core", "in/../core"] {
            assert!(Inside::try_from(path.to_owned()).is_err(), "{path}");
        }
    }

    #[test]
    fn a_path_from_a_directory_may_name_that_directory_itself() {
        for path in ["", "core", "in/./core/"] {
            assert!(Below::try_from(path.to_owned()).is_ok(), "{path}");
        }
        for path in [".", "./core", "/", "/core", "..", "in/../core", "in/.."] {
            assert!(Below::try_from(path.to_owned()).is_err(), "{path}");
        }
    }

    #[test]
    fn an_extension_follows_the_last_name_of_a_path() {
        for (path, extension) in [
            ("in/deny.toml", Some("toml")),
            ("in/deny.toml/", Some("toml")),
            ("in/deny.toml/.", Some("toml")),
            ("a.tar.gz", Some("gz")),
            ("in/.toml", None),
            ("in.d/Makefile", None),
            ("", None),
        ] {
            let below = Below::try_from(path.to_owned()).unwrap();
            assert_eq!(below.extension(), extension, "{path}");
        }
    }

    #[test]
    fn one_directory_written_two_ways_is_one_path() {
        let inside = |path: &str| Inside::try_from(path.to_owned()).unwrap();
        for path in ["in//core", "in/./core", "in/core/"] {
            assert_eq!(inside(path), inside("in/core"));
            assert_eq!(inside(path).as_str(), path);
        }
        assert_ne!(inside("in-core"), inside("in/core"));
        assert_eq!(LocalPath::from("../loqui/"), LocalPath::from("../loqui"));
        assert_ne!(LocalPath::from("/loqui"), LocalPath::from("loqui"));
        assert_ne!(LocalPath::from("a/../loqui"), LocalPath::from("loqui"));
    }

    #[test]
    fn a_path_resolves_dots_lexically() {
        let checkout = dir("/store/abc/core");
        assert_eq!(
            checkout.resolve(&"../base/./x/".into()),
            dir("/store/abc/base/x")
        );
        assert_eq!(checkout.resolve(&"".into()), checkout);
        assert_eq!(checkout.resolve(&"/srv/../loqui".into()), dir("/loqui"));
        assert_eq!(checkout.resolve(&"../../../../..".into()).as_bytes(), b"/");
    }

    #[test]
    fn a_directory_holds_whole_names_below_it() {
        let checkout = dir("/store/abc");
        assert!(checkout.holds(&checkout));
        assert!(checkout.holds(&dir("/store/abc/core")));
        assert!(!checkout.holds(&dir("/store/abcdef")));
        assert!(!checkout.holds(&dir("/store")));
    }

    #[test]
    fn a_directory_keeps_bytes_that_are_no_text() {
        let odd = Dir::try_from(&b"/srv/\xff"[..]).unwrap();
        let inside = Inside::try_from("core".to_owned()).unwrap();
        assert_eq!(odd.join(&inside).as_bytes(), b"/srv/\xff/core");
    }

    fn file(path: &str) -> FilePath {
        path.as_bytes().try_into().unwrap()
    }

    #[test]
    fn a_path_names_a_file_when_it_is_absolute_and_ends_in_a_name() {
        for path in ["", "/", "/.", "main.ncl", "/srv/.."] {
            assert!(FilePath::try_from(path.as_bytes()).is_err(), "{path}");
        }
        let main = file("/srv//loqui/./main.ncl");
        assert_eq!(main.to_string(), "/srv/loqui/main.ncl");
        assert_eq!(main.dir(), dir("/srv/loqui"));
        assert_eq!(dir("/srv/loqui").file("main.ncl"), main);
        assert_eq!(file("/main.ncl"), dir("/").file("main.ncl"));
    }

    #[test]
    fn a_file_keeps_a_name_that_is_not_utf_8() {
        let path = b"/srv/\xff/\xfe.ncl";
        let file = FilePath::try_from(path.as_slice()).unwrap();
        assert_eq!(file.as_bytes(), path);
        assert!(file.has_extension("ncl"));
        assert_eq!(file.to_string(), "/srv/\u{fffd}/\u{fffd}.ncl");
        assert_eq!(file.below(&dir("/srv")).unwrap(), "\u{fffd}/\u{fffd}.ncl");
        assert_ne!(file, self::file("/srv/\u{fffd}/\u{fffd}.ncl"));
    }

    #[test]
    fn a_file_has_an_extension_after_its_name_alone() {
        for (path, nickel) in [
            ("/a.ncl", true),
            ("/a.b.ncl", true),
            ("/.ncl", false),
            ("/ncl", false),
            ("/a.ncl/b", false),
            ("/a.NCL", false),
        ] {
            assert_eq!(file(path).has_extension("ncl"), nickel, "{path}");
        }
    }

    #[test]
    fn a_file_is_below_the_directories_its_path_passes() {
        let main = file("/srv/loqui/rust/main.ncl");
        for (above, below) in [
            ("/", Some("srv/loqui/rust/main.ncl")),
            ("/srv/loqui", Some("rust/main.ncl")),
            ("/srv/loqui/rust", Some("main.ncl")),
            ("/srv/lo", None),
        ] {
            assert_eq!(main.below(&dir(above)).as_deref(), below, "{above}");
            assert_eq!(dir(above).contains(&main), below.is_some(), "{above}");
        }
    }

    #[test]
    fn files_sort_by_the_names_on_their_paths() {
        let mut files = ["/a.ncl", "/a-b/x.ncl", "/a/x.ncl"].map(file);
        files.sort();
        assert_eq!(
            files.map(|file| file.to_string()),
            ["/a/x.ncl", "/a-b/x.ncl", "/a.ncl"]
        );
    }
}
