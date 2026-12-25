//! What the project's flags take of the values a file holds, before the sync is planned.

use alloc::collections::{BTreeMap, BTreeSet};

use crate::address::Address;
use crate::declaration::ClaimedValues;
use crate::file::ProjectFile;
use crate::plan::{Cause, Outcome, Planned};
use crate::record::{Record, UnitKey};
use crate::sync::{Settle, SyncError};
use crate::target::Target;
use crate::unit::UnitPath;
use crate::value::{HeldValue, Value};

/// What a file holds where a sync addresses values, with the plan as it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    /// The plan.
    pub planned: Planned,
    /// The values the file holds.
    pub held: BTreeMap<UnitKey, HeldValue>,
}

/// The values of a file a sync records as gens's for the project's flags.
#[derive(Debug)]
pub struct Taken {
    pub(crate) file: ProjectFile,
    pub(crate) record: Record,
}

/// A file whose values the flags may take; it waits for an offer of what the file holds.
#[derive(Debug)]
#[must_use]
pub struct Taking<'a> {
    claimed: &'a ClaimedValues,
    settle: &'a Settle,
    target: Target,
    anew: BTreeSet<UnitKey>,
}

/// Where taking the values of a file stands.
#[derive(Debug)]
#[must_use]
pub enum TakeStep<'a> {
    /// Look what the file holds.
    Look {
        /// What to plan as it stands.
        target: Target,
        /// Takes the offer.
        next: Taking<'a>,
    },
    /// The flags take no more.
    Done {
        /// What to plan.
        target: Target,
        /// What was taken.
        taken: Taken,
    },
}

impl<'a> TakeStep<'a> {
    pub(crate) fn first(
        target: Target,
        claimed: Option<&'a ClaimedValues>,
        settle: &'a Settle,
    ) -> Self {
        let anew = BTreeSet::new();
        match claimed {
            Some(claimed) => look(Taking {
                claimed,
                settle,
                target,
                anew,
            }),
            None => done(target, &anew),
        }
    }
}

impl<'a> Taking<'a> {
    /// The values to record as gens's: those the flags take of the ones in conflict, or unchanged
    /// and not gens's. Any other is gens's already or the project's, as an element it added to a
    /// list.
    #[must_use]
    pub fn chosen(&self, offer: &Offer) -> BTreeSet<UnitKey> {
        let Offer { planned, held } = offer;
        let open = |key: &UnitKey| match planned.outcomes.get(key) {
            Some(Outcome::Conflict(_)) => true,
            Some(Outcome::Unchanged) => !planned.record.entries.contains_key(key),
            Some(Outcome::Created | Outcome::Replaced | Outcome::Removed | Outcome::Released)
            | None => false,
        };
        let taken = |key: &UnitKey, value: &HeldValue| {
            let unit = UnitPath::try_from(key).ok()?;
            let declared = self.claimed.claim(&unit)?.value.as_ref().ok()?;
            let agrees = agrees(declared, &unit, value);
            let address = Address::unit(self.target.file.clone(), unit);
            Some(open(key) && self.settle.takes(&address, agrees))
        };
        held.iter()
            .filter(|(key, value)| taken(key, value).unwrap_or(false))
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Goes on with the `record` that holds the chosen values. It forgets the recorded ones the
    /// flags take that the project edited or deleted and that are no value in the file now.
    ///
    /// # Errors
    ///
    /// Fails for a conflict over something gens writes no value at.
    pub fn recorded(
        mut self,
        offer: &Offer,
        mut record: Record,
    ) -> Result<TakeStep<'a>, SyncError> {
        for outcome in offer.planned.outcomes.values() {
            let Outcome::Conflict(conflict) = outcome else {
                continue;
            };
            let changed = matches!(conflict.cause, Cause::Another | Cause::Gone);
            let unit = UnitPath::try_from(&conflict.unit)?;
            let address = Address::unit(self.target.file.clone(), unit);
            let held = offer.held.contains_key(&conflict.unit);
            if changed && !held && self.settle.takes(&address, false) {
                record.entries.remove(&conflict.unit);
            }
        }
        if record == self.target.record {
            return Ok(done(self.target, &self.anew));
        }
        let last = &self.target.record.entries;
        let changed = record.entries.iter();
        let changed = changed.filter(|(key, entry)| last.get(*key) != Some(*entry));
        self.anew.extend(changed.map(|(key, _)| key.clone()));
        self.target.record = record;
        Ok(look(self))
    }
}

fn look(next: Taking<'_>) -> TakeStep<'_> {
    TakeStep::Look {
        target: next.target.clone(),
        next,
    }
}

fn done(target: Target, anew: &BTreeSet<UnitKey>) -> TakeStep<'static> {
    let Record {
        mut entries,
        made: _,
        mut comments,
    } = target.record.clone();
    entries.retain(|key, _| anew.contains(key));
    comments.retain(|key, _| anew.contains(key));
    let taken = Taken {
        file: target.file.clone(),
        record: Record {
            entries,
            made: BTreeSet::new(),
            comments,
        },
    };
    TakeStep::Done { target, taken }
}

/// Whether a unit holding `held` holds what its package declares.
fn agrees(declared: &Value, unit: &UnitPath, held: &HeldValue) -> bool {
    Value::try_from(held).is_ok_and(|held| match (unit, declared) {
        (UnitPath::Element { .. }, Value::List(items)) => items.contains(&held),
        (UnitPath::Element { .. }, _) => false,
        (UnitPath::Declared(_), declared) => held == *declared,
    })
}
