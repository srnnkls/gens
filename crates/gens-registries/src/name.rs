//! What registries are called.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use core::borrow::Borrow;
use core::fmt;

/// The name every registry imports gens's core library by.
pub const CORE: &str = "gens";
/// The package serving `gens.min_version`.
pub const MIN_VERSION: &str = "min_version";
/// The packages gens writes for each project, which the core library imports by these names.
pub const GENERATED: [&str; 5] = ["files", "glob", "paths", "host", MIN_VERSION];

macro_rules! text {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            /// The text as written.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                Self(text)
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }

        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

text! {
    /// What a `gens.ncl` calls a registry.
    RegistryName
}

text! {
    /// The path of names from a project's `gens.ncl` to a registry, as `loqui/base`.
    RegistryKey
}

/// A name that finds what gens provides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reserved {
    /// gens's core library.
    Core,
    /// A package gens writes for each project.
    Generated,
}

impl RegistryName {
    /// What gens itself provides under this name.
    #[must_use]
    pub fn reserved(&self) -> Option<Reserved> {
        if self.0 == CORE {
            Some(Reserved::Core)
        } else if GENERATED.contains(&self.as_str()) {
            Some(Reserved::Generated)
        } else {
            None
        }
    }
}

impl From<RegistryName> for RegistryKey {
    fn from(name: RegistryName) -> Self {
        Self(name.0)
    }
}

impl RegistryKey {
    /// The key of the registry this one imports by a name.
    #[must_use]
    pub fn import(&self, name: &RegistryName) -> Self {
        Self(format!("{self}/{name}"))
    }

    /// The name the importing `gens.ncl` gives the registry.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.rsplit_once('/').map_or(&self.0, |(_, name)| name)
    }

    /// Whether the project's own `gens.ncl` names the registry.
    #[must_use]
    pub fn is_top_level(&self) -> bool {
        !self.0.contains('/')
    }

    /// Whether this is the registry a project calls `name`, or one it leads to.
    #[must_use]
    pub fn is_within(&self, name: &RegistryName) -> bool {
        self.0
            .strip_prefix(name.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registry_leads_to_those_it_imports_alone() {
        let loqui = RegistryName::from("loqui");
        let key = RegistryKey::from(loqui.clone());
        assert!(key.is_within(&loqui));
        assert!(key.import(&"base".into()).is_within(&loqui));
        assert!(!RegistryKey::from("loqui-extra").is_within(&loqui));
        assert!(!RegistryKey::from("base/loqui").is_within(&loqui));
    }
}
