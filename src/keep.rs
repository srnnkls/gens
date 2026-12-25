//! Keeps the values gens did not write: as overrides in `gens.ncl`, recorded as gens's.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use gens_nickel::project;
use gens_outputs::{Address, Change, DataFormat, Extent, Settle, Value};
use gens_project::{DECLARATION, Held, Kept, Term};
use gens_registries::{Dir, RegistryName};

use crate::Result;
use crate::change;
use crate::cli::Settling;
use crate::paths;
use crate::sync::{self, Action, Failed, Synced};

/// Syncs; to keep the values gens did not write, writes those `gens.ncl` can keep into it as
/// overrides and syncs again, recording them as gens's; the first sync, in conflict, wrote nothing.
pub(crate) fn sync(
    root: &Path,
    registries: &BTreeMap<RegistryName, Dir>,
    settle: Settling,
) -> Result<(Synced, Vec<Kept>), Failed> {
    let synced = sync::sync(root, registries, Action::Apply, &settle.first())?;
    if settle != Settling::Keep {
        return Ok((synced, Vec::new()));
    }
    let (kept, overrides) = gens_project::keep(held(root, &synced.changes)?);
    if overrides.is_empty() {
        return Ok((synced, kept));
    }
    let current = fs::read_to_string(root.join(DECLARATION)).map_err(Box::from)?;
    let kept_in = gens_project::merged(&current, &overrides);
    change::replace(root, DECLARATION, &kept_in)?;
    let taken = Settle::Keep(kept.iter().map(|kept| kept.address().clone()).collect());
    let again = sync::sync(root, registries, Action::Apply, &taken)?;
    Ok((again, kept))
}

/// The values gens did not write that the project's files hold where `gens.ncl` can override
/// their packages.
fn held(root: &Path, changes: &[Change]) -> Result<Vec<Held>> {
    let mut held = Vec::new();
    for (address, lineage) in changes.iter().filter_map(Change::keepable) {
        if let Some(at) = project::field_path(lineage.origin.path())
            && let Some(value) = value(root, &address)?
        {
            held.push(Held { address, at, value });
        }
    }
    Ok(held)
}

/// The value a project's file holds at an address; none at an element of a list, which no
/// override names, and none for a value no package can declare.
fn value(root: &Path, address: &Address) -> Result<Option<Term>> {
    let file = paths::under(root, &address.file);
    let unit = match &address.extent {
        Extent::Whole => return Ok(Some(Term::Text(fs::read_to_string(file)?))),
        Extent::Unit(unit) => unit,
    };
    let Some(site) = unit.site() else {
        return Ok(None);
    };
    let bytes = fs::read(file)?;
    let format = DataFormat::of(&address.file)?;
    let held = gens_formats::held(format, Some(&bytes), &BTreeSet::from([unit.clone()]))?;
    let held = held.at(unit).map(|held| site.declares(held.clone()));
    let value = held.and_then(|held| Value::try_from(held).ok());
    Ok(value.map(Term::from))
}
