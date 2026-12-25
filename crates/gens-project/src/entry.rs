//! The packages a project's `gens.ncl` merges.

use core::fmt;
use core::str::FromStr;

use gens_registries::RegistryName;

use crate::nickel::field_name;
use crate::path::{FieldPath, MalformedPath};

/// A value a registry exports, merged into the project as `loqui.rust`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    registry: RegistryName,
    path: FieldPath,
}

/// A package as the command line names it: `loqui.rust`, or `rust` alone, one of the registry
/// `gens init` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requested(FieldPath);

/// A package named alone, with no registry declared beside it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}: name its registry, as `loqui.{0}`, or declare one with --git or --path")]
pub struct NoRegistry(FieldPath);

impl Entry {
    /// The entry a registry exports under `key`.
    #[must_use]
    pub fn of(registry: RegistryName, key: &str) -> Self {
        Self {
            registry,
            path: FieldPath::top(key),
        }
    }

    /// The entry a path in `gens.ncl` leads to; none for a variable alone.
    #[must_use]
    pub fn at(path: FieldPath) -> Option<Self> {
        let (registry, path) = path.split_first();
        Some(Self {
            registry: registry.into(),
            path: path?,
        })
    }

    /// The registry exporting it.
    #[must_use]
    pub fn registry(&self) -> &RegistryName {
        &self.registry
    }

    /// Its path in the registry.
    #[must_use]
    pub fn path(&self) -> &FieldPath {
        &self.path
    }

    /// The registry's own field holding it; none when it is one itself.
    #[must_use]
    pub fn holder(&self) -> Option<Self> {
        (!self.path.is_top_level()).then(|| Self::of(self.registry.clone(), self.path.first()))
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", field_name(self.registry.as_str()), self.path)
    }
}

impl Requested {
    /// The entry meant, a package named alone being one of `registry`'s.
    ///
    /// # Errors
    /// The package is named alone, and there is no `registry`.
    pub fn within(self, registry: Option<&RegistryName>) -> Result<Entry, NoRegistry> {
        if let Some(entry) = Entry::at(self.0.clone()) {
            return Ok(entry);
        }
        match registry {
            Some(registry) => Ok(Entry {
                registry: registry.clone(),
                path: self.0,
            }),
            None => Err(NoRegistry(self.0)),
        }
    }
}

impl FromStr for Requested {
    type Err = MalformedPath;

    fn from_str(text: &str) -> Result<Self, MalformedPath> {
        text.parse().map(Self)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;

    #[test]
    fn a_package_named_alone_is_the_declared_registrys() {
        let loqui = RegistryName::from("loqui");
        let entry = |text: &str, registry| text.parse::<Requested>().unwrap().within(registry);
        assert_eq!(
            entry("rust", Some(&loqui)),
            Ok(Entry::of(loqui.clone(), "rust"))
        );
        assert_eq!(
            entry("tools.rust", Some(&loqui)),
            Ok(Entry::of("tools".into(), "rust"))
        );
        assert_eq!(
            entry("a b", None).unwrap_err().to_string(),
            r#""a b": name its registry, as `loqui."a b"`, or declare one with --git or --path"#
        );
    }

    #[test]
    fn a_package_holds_every_field_below_it() {
        let git = Entry::of("loqui".into(), "git");
        let hooks = Entry::at("loqui.git.hk.hooks".parse().unwrap()).unwrap();
        assert_eq!(hooks.holder(), Some(git.clone()));
        assert_eq!(git.holder(), None);
    }

    #[test]
    fn a_variable_alone_is_no_entry() {
        assert_eq!(Entry::at(FieldPath::top("shared")), None);
    }
}
