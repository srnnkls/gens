//! The values packages leave to the project that `gens.ncl` does not set.

use std::path::Path;

use gens_project::{Asking, Captured, Failure, FieldPath, Filled, FromHost, Giver, Step, settable};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::term::record::Field;

use crate::answers::{self, Known};
use crate::error::{Error, Result};
use crate::nickel::{self, Nickel, source_text};
use crate::outputs::{OUTPUTS, package_fields};
use crate::project;

/// The marker of a value `gens init` fills from its default.
pub(crate) const INIT: &str = "Init";

/// A value a package leaves to the project that `gens.ncl` does not set: its path, its field, and,
/// for one marked `gens.Init`, its default and the default's source.
pub(crate) struct Unset {
    pub(crate) path: FieldPath,
    field: Field,
    init: Option<(String, NickelValue)>,
}

impl Unset {
    fn from(&self) -> Option<&str> {
        self.init.as_ref().map(|(from, _)| from.as_str())
    }

    /// Whether the value is left out of every output when `gens.ncl` leaves it out: one marked
    /// `gens.Init` and `| optional`, whose default reads the host.
    pub(crate) fn may_stay_absent(&self) -> bool {
        nickel::is_optional(&self.field) && self.init.is_some()
    }
}

/// The declaration with each value of `absent` left out of every output, and failing, naming it,
/// where a value reads it; what says so is reported as the file at `path`.
pub(crate) fn without(
    nickel: &mut Nickel,
    path: &Path,
    declaration: NickelValue,
    absent: &[&Unset],
) -> Result<NickelValue> {
    if absent.is_empty() {
        return Ok(declaration);
    }
    let mut fields = Vec::new();
    for unset in absent {
        let keys: Vec<String> = unset.path.names().map(gens_project::string).collect();
        let reason = format!(
            "{} is absent: gens.ncl leaves it out, and only gens init reads {}; {}",
            unset.path.dotted(),
            unset.from().unwrap_or("the host"),
            settable(&unset.path)
        );
        fields.push(format!(
            "{} | not_exported | priority -1 = std.fail_with {}",
            keys.join("."),
            gens_project::string(&reason)
        ));
    }
    nickel.source(path, format!("{{ {} }}", fields.join(", ")));
    let absence = nickel.load(path)?;
    Ok(nickel.merge(declaration, absence))
}

impl std::fmt::Display for Unset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: ", self.path.dotted())?;
        if let Some(doc) = nickel::doc(&self.field) {
            write!(f, "{}; ", doc.trim_end_matches('.'))?;
        }
        match self.from() {
            Some(from) => write!(f, "`gens init` fills it with {from}"),
            None => f.write_str(&settable(&self.path)),
        }
    }
}

/// The values `gens.ncl` leaves out, with the Nickel that evaluated it.
pub struct Unfilled {
    pub(crate) nickel: Nickel,
    pub(crate) unset: Vec<Unset>,
}

impl Unfilled {
    /// What the host gives each value marked `gens.Init`.
    ///
    /// # Errors
    ///
    /// The host has nothing for a value the project needs.
    pub fn filled(mut self) -> Result<Vec<Filled>> {
        let mut filled = Vec::new();
        for unset in self.unset {
            let optional = unset.may_stay_absent();
            let Some((default, value)) = unset.init else {
                continue;
            };
            let given = self.nickel.deep(value);
            let given = given.and_then(|value| project::evaluated(&unset.path, &value));
            let given = given.map_err(|error| {
                let report = error.to_string();
                let headline = nickel::headline(&report).to_owned();
                Failure { headline, report }
            });
            let value = FromHost {
                path: unset.path,
                default,
                optional,
            };
            filled.push(value.filled(given)?);
        }
        Ok(filled)
    }

    /// What `ask` answers for each value.
    ///
    /// # Errors
    ///
    /// `ask` fails, or a value's default does not evaluate.
    pub fn answered<E: From<Error>>(
        mut self,
        mut ask: impl FnMut(Asking<Known>) -> Result<Step<Known>, E>,
    ) -> Result<Vec<Captured>, E> {
        let mut captured = Vec::new();
        for Unset { path, field, init } in self.unset {
            let suggested = init.map(|(_, default)| default);
            let wanted = answers::wanted(&mut self.nickel, path.clone(), field, suggested);
            if let Some(value) = answers::answered(&mut self.nickel, wanted, &mut ask)? {
                captured.push(Captured {
                    path,
                    value,
                    from: Giver::Answer,
                });
            }
        }
        Ok(captured)
    }
}

pub(crate) fn unset(nickel: &mut Nickel, declaration: NickelValue) -> Result<Vec<Unset>> {
    let declaration = nickel.shallow(declaration)?;
    let mut found = Vec::new();
    for (name, package) in package_fields(&declaration)? {
        unset_in(nickel, package, &FieldPath::top(&name), &mut found)?;
    }
    Ok(found)
}

fn unset_in(
    nickel: &mut Nickel,
    value: NickelValue,
    path: &FieldPath,
    found: &mut Vec<Unset>,
) -> Result<()> {
    nickel::within_depth(path)?;
    let Ok((_, record)) = nickel.opened(value) else {
        return Ok(());
    };
    let fields: Vec<(String, Field)> = nickel::fields(&record)
        .filter(|(name, _)| !path.is_top_level() || *name != OUTPUTS)
        .map(|(name, field)| (name.to_owned(), field.clone()))
        .collect();
    for (name, field) in fields {
        let init = nickel::has_contract(&field, INIT) && nickel::is_default(&field);
        let optional = nickel::is_optional(&field);
        if optional && !init {
            continue;
        }
        let at = nickel::name_position(&record, &name);
        let path = path.child(&name);
        match field.value_with_pending_contracts() {
            None if optional => {}
            None => found.push(Unset {
                path,
                field,
                init: None,
            }),
            Some(value) if init => {
                let from = nickel
                    .definition(at, source_text)?
                    .flatten()
                    .unwrap_or_else(|| "its default".to_owned());
                found.push(Unset {
                    path,
                    field,
                    init: Some((from, value)),
                });
            }
            Some(value) => unset_in(nickel, value, &path, found)?,
        }
    }
    Ok(())
}
