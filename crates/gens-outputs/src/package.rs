//! The packages a project merges, and the registries' entries that provide them.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::declaration::{Declaration, Overlap};
use crate::origin::{PackageName, Provenance};
use crate::output::{Output, Provider};
use crate::places::Places;

/// A package as a project evaluates it.
#[derive(Debug)]
pub struct Package {
    /// The packages it needs beside it.
    pub requires: Vec<PackageName>,
    /// What it writes.
    pub outputs: Vec<Output>,
}

/// The packages a project merges, with every package they require.
#[derive(Debug)]
pub struct Packages(BTreeMap<PackageName, Package>);

/// A required package the project does not merge.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{package} requires {required}, which gens.ncl does not merge")]
pub struct NotMerged {
    package: PackageName,
    required: PackageName,
}

/// What the registries' entries a project merges write alone.
#[derive(Debug)]
pub struct Proposals {
    /// What they write.
    pub outputs: Vec<Output>,
    /// The registry providing each of their packages.
    pub registries: BTreeMap<PackageName, Provenance>,
}

impl TryFrom<BTreeMap<PackageName, Package>> for Packages {
    type Error = NotMerged;

    fn try_from(packages: BTreeMap<PackageName, Package>) -> Result<Self, NotMerged> {
        for (name, package) in &packages {
            let missing = |required: &&PackageName| !packages.contains_key(*required);
            if let Some(required) = package.requires.iter().find(missing) {
                return Err(NotMerged {
                    package: name.clone(),
                    required: required.clone(),
                });
            }
        }
        Ok(Self(packages))
    }
}

impl Packages {
    /// What the packages declare together, whose values are written in `places`; the proposals
    /// tell the registries' values from the project's.
    ///
    /// # Errors
    ///
    /// Fails for a unit two outputs would share.
    pub fn declared(
        self,
        proposals: &Proposals,
        places: Places,
    ) -> Result<Declaration, Box<Overlap>> {
        let claims: Vec<_> = self
            .0
            .into_iter()
            .flat_map(|(name, package)| {
                let provider = proposals.registries.get(&name).map(|registry| Provider {
                    registry,
                    proposed: &proposals.outputs,
                    places: &places,
                });
                let claims = move |output: Output| output.claims(provider);
                package.outputs.into_iter().map(claims)
            })
            .collect();
        Declaration::combine(claims, places)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;

    fn merged(packages: &[(&str, &[&str])]) -> Result<Packages, NotMerged> {
        let packages = packages.iter().map(|(name, requires)| {
            let requires = requires.iter().map(|name| PackageName::from(*name));
            let package = Package {
                requires: requires.collect(),
                outputs: Vec::new(),
            };
            (PackageName::from(*name), package)
        });
        Packages::try_from(packages.collect::<BTreeMap<_, _>>())
    }

    #[test]
    fn a_package_needs_those_it_requires_beside_it() {
        assert!(merged(&[("go", &["golangci"]), ("golangci", &[])]).is_ok());
        let refused = merged(&[("cargo", &[]), ("go", &["cargo", "golangci"])]).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "go requires golangci, which gens.ncl does not merge"
        );
    }
}
