//! Paths as a `gens.ncl` writes them, separated by `/`.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

/// A directory below another one, by its path from there. `in/core` and `in//core/` are one
/// directory.
#[derive(Debug, Clone)]
pub struct Inside(String);

/// A path that names no directory below the one it starts from.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is no directory inside")]
pub struct Outside(String);

/// The path of a directory, absolute or from the directory of the file naming it.
#[derive(Debug, Clone)]
pub struct LocalPath(String);

/// A directory of this machine, by its absolute path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dir(Vec<u8>);

/// A path that depends on the directory it is read in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is no absolute path")]
pub struct NotAbsolute(String);

fn steps(path: &[u8]) -> impl Iterator<Item = &[u8]> {
    path.split(|byte| *byte == b'/')
        .filter(|step| !step.is_empty() && *step != b".")
}

impl Inside {
    /// The path as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Inside {
    type Error = Outside;

    fn try_from(path: String) -> Result<Self, Outside> {
        let anchored = path.starts_with('/') || path == "." || path.starts_with("./");
        let below = steps(path.as_bytes()).next().is_some()
            && steps(path.as_bytes()).all(|step| step != b"..");
        if anchored || !below {
            return Err(Outside(path));
        }
        Ok(Self(path))
    }
}

impl Ord for Inside {
    fn cmp(&self, other: &Self) -> Ordering {
        steps(self.0.as_bytes()).cmp(steps(other.0.as_bytes()))
    }
}

impl PartialOrd for Inside {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Inside {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Inside {}

impl fmt::Display for Inside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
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

impl<'a> FromIterator<&'a [u8]> for Dir {
    fn from_iter<I: IntoIterator<Item = &'a [u8]>>(steps: I) -> Self {
        let mut path = Vec::new();
        for step in steps {
            path.push(b'/');
            path.extend_from_slice(step);
        }
        if path.is_empty() {
            path.push(b'/');
        }
        Self(path)
    }
}

impl TryFrom<&[u8]> for Dir {
    type Error = NotAbsolute;

    fn try_from(path: &[u8]) -> Result<Self, NotAbsolute> {
        if path.starts_with(b"/") {
            Ok(steps(path).collect())
        } else {
            Err(NotAbsolute(String::from_utf8_lossy(path).into_owned()))
        }
    }
}

impl Dir {
    /// The path's bytes, which need not be UTF-8.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// A directory inside this one.
    #[must_use]
    pub fn join(&self, inside: &Inside) -> Self {
        steps(&self.0).chain(steps(inside.0.as_bytes())).collect()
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
        resolved.into_iter().collect()
    }

    /// Whether `other` is this directory or lies in it.
    #[must_use]
    pub fn holds(&self, other: &Self) -> bool {
        let mut below = steps(&other.0);
        steps(&self.0).all(|step| below.next() == Some(step))
    }
}

impl fmt::Display for Dir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.0))
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(checkout.resolve(&"../../../../..".into()), dir("/"));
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
}
