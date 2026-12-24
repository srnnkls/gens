//! Where a unit's value comes from.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use core::borrow::Borrow;
use core::fmt;
use core::str::FromStr;

use gens_registries::{Commit, RegistryName};

use crate::unit::Keys;

/// What a `gens.ncl` calls a package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PackageName(String);

impl PackageName {
    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for PackageName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl From<&str> for PackageName {
    fn from(name: &str) -> Self {
        Self(name.to_owned())
    }
}

impl Borrow<str> for PackageName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PackageName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a unit's value is defined: the package declaring it, and the Nickel path a project
/// overrides it at, such as `rust.lints.clippy.todo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    package: PackageName,
    path: String,
}

/// Text without a `/` between package and path.
#[derive(Debug, thiserror::Error)]
#[error("{0}: an origin is written package/path")]
pub struct MalformedOrigin(String);

impl Origin {
    /// The origin of the value at `path`.
    #[must_use]
    pub fn new(package: PackageName, path: String) -> Self {
        Self { package, path }
    }

    /// The package declaring the value.
    #[must_use]
    pub fn package(&self) -> &PackageName {
        &self.package
    }

    /// The Nickel path to the value.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The origin of the value at `inner` inside this one.
    #[must_use]
    pub fn inside(&self, inner: &Keys) -> Self {
        Self {
            package: self.package.clone(),
            path: format!("{}.{}", self.path, inner.nickel()),
        }
    }
}

impl FromStr for Origin {
    type Err = MalformedOrigin;

    /// Reads `package/path`.
    fn from_str(text: &str) -> Result<Self, MalformedOrigin> {
        match text.split_once('/') {
            Some((package, path)) => Ok(Self::new(package.into(), path.to_owned())),
            None => Err(MalformedOrigin(text.to_owned())),
        }
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.path)
    }
}

/// How an override at a value's origin reaches the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// It is the value.
    Direct,
    /// The package computes the value from it.
    Computed,
}

/// The registry a package comes from, and the commit it was pinned to; a registry read
/// from a directory has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    /// The registry's name in `gens.ncl`.
    pub registry: RegistryName,
    /// The commit.
    pub commit: Option<Commit>,
}

/// Who set a unit's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    /// The registry, as its entry for the package writes the value.
    #[default]
    Registry,
    /// The project's `gens.ncl`, overriding or extending the registry's entry.
    Project,
    /// Nobody gens can name: no registry entry provides the package.
    Unregistered,
}

/// Where a unit's value comes from: where it is defined, the registry providing its package, and
/// who set the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineage {
    /// Where it is defined.
    pub origin: Origin,
    /// What overriding it there does.
    pub reach: Reach,
    /// The registry providing the package.
    pub registry: Option<Provenance>,
    /// Who set the value.
    pub source: Source,
}

impl Lineage {
    /// Whether `gens.ncl` can keep another value for the unit: a registry sets it, at a field of
    /// its package that an override in `gens.ncl` replaces, not computed in `outputs`, from that
    /// field or any other.
    #[must_use]
    pub fn keepable(&self) -> bool {
        self.source == Source::Registry
            && self.reach == Reach::Direct
            && self.origin.path.split('.').nth(1) != Some("outputs")
    }
}
