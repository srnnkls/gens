//! The units an output declares in each file, with the comments written beside them.

use std::collections::{BTreeMap, BTreeSet};

use gens_outputs::{
    Comment, Container, DataFormat, Definition, HeldValue, Holds, Keys, ListSite, Listed,
    ListedField, Misnamed, OutputUnit, OutputValues, Policy, ProjectFile, Refusal, Slot, UnitSite,
    Within,
};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::position::TermPos;
use nickel_lang_core::pretty::enum_tag_quoted;
use nickel_lang_core::term::Number;
use nickel_lang_core::term::record::Field;

use crate::nickel::{self, Line, Sources};
use crate::outputs::BadOutput;

/// A value of a file in a form gens cannot write.
#[derive(Debug, thiserror::Error)]
#[error("{at}: {why}")]
pub struct BadUnit {
    at: Keys,
    why: Unfit,
}

#[derive(Debug, thiserror::Error)]
enum Unfit {
    #[error("a refusal gives its reason")]
    NoReason,
    #[error("a refusal has a value")]
    NothingRefused,
    #[error(
        "elements of a list of tables have no identity; declare them as a record marked \
         gens.Keyed with the field that tells them apart, or use gens.freeze"
    )]
    Tables,
    #[error(
        "gens.Keyed {0:?} marks a record holding each table under its {0}; for a list as written, \
         use gens.freeze"
    )]
    KeyedList(String),
    #[error("gens.Keyed {0:?} marks a record of tables")]
    KeyedValue(String),
    #[error(
        "gens.Seed marks no table of a list marked gens.Keyed, nor a value in one; gens keeps \
         each such table in sync"
    )]
    SeededTable,
    #[error(transparent)]
    Misnamed(#[from] Misnamed),
    #[error("gens.Keyed marks no list inside a value written whole; write the list")]
    KeyedInside,
    #[error(
        "another table of the list holds this field marked otherwise; mark it gens.Keyed with one \
         field in every table, or in none"
    )]
    ToldApartTwice,
    #[error("'{0} has no form in a data file; match it to plain data")]
    Tag(String),
    #[error("holds a value no data file can, such as a function")]
    NotData,
}

impl Unfit {
    fn at(self, at: &Keys) -> BadUnit {
        BadUnit {
            at: at.clone(),
            why: self,
        }
    }
}

/// The units one output declares, per file.
pub(crate) fn files_declared(
    files: &NickelValue,
    policy: Policy,
    sources: Sources<'_>,
) -> Result<BTreeMap<ProjectFile, OutputValues>, BadOutput> {
    let mut comments = Comments {
        sources,
        claimed: BTreeSet::new(),
    };
    if files.as_record().is_none() {
        return Err(BadOutput::NoFiles);
    }
    nickel::fields(files)
        .map(|(file, values)| {
            let values = values
                .value
                .as_ref()
                .filter(|values| values.as_record().is_some())
                .ok_or_else(|| BadOutput::NoRecord(file.to_owned()))?;
            let file = ProjectFile::parse(file)?;
            let mut split = Split {
                into: OutputValues {
                    format: DataFormat::of(&file)?,
                    units: BTreeMap::new(),
                    containers: BTreeMap::new(),
                    refused: BTreeMap::new(),
                },
                comments: &mut comments,
                lists: BTreeMap::new(),
            };
            for (key, name, field) in nickel::named_fields(values) {
                if let Err(why) = split.field(Keys::top(key), name, field, policy) {
                    return Err(BadOutput::Unit { file, why });
                }
            }
            Ok((file, split.into))
        })
        .collect()
}

/// Splits an output's values into the units one file declares, with the comments written
/// beside them in data files.
struct Split<'s, 'n> {
    into: OutputValues,
    comments: &'s mut Comments<'n>,
    /// The field telling apart the tables of each list in a table, by its address with no table
    /// picked; none for a value owned whole.
    lists: BTreeMap<String, Option<String>>,
}

impl Split<'_, '_> {
    /// Splits a field's value, whose name is written at `name`, under the policy its contracts
    /// mark: `gens.Seed` writes once.
    fn field(
        &mut self,
        path: Keys,
        name: TermPos,
        field: &Field,
        policy: Policy,
    ) -> Result<(), BadUnit> {
        let Some(value) = &field.value else {
            return Ok(());
        };
        let policy = if nickel::has_contract(field, "Seed") {
            Policy::Seed
        } else {
            policy
        };
        self.value(path, name, value, policy)
    }

    /// Splits a declared value into the units it owns: a record's fields and a list's elements
    /// one by one, down to plain values. `gens.freeze` owns a value as written; `gens.refuse`
    /// declares one and notes why it may not be written, `gens.alone` why not beside values gens
    /// did not write.
    fn value(
        &mut self,
        path: Keys,
        name: TermPos,
        expr: &NickelValue,
        policy: Policy,
    ) -> Result<(), BadUnit> {
        if let Some((by, tables)) = nickel::keyed(expr) {
            return self.tables(&path.into(), by, tables, policy);
        }
        if let Some(variant) = expr.as_enum_variant() {
            return match (variant.tag.label(), &variant.arg) {
                ("Freeze", Some(frozen)) => {
                    let declared = value(&path, frozen)?;
                    let own = self.comments.sources.written_at(frozen);
                    let own = own.into_iter().collect();
                    self.unit(path.into(), name, frozen, own, declared, policy);
                    Ok(())
                }
                (tag @ ("Refuse" | "Alone"), Some(refused)) => {
                    let holds = if tag == "Alone" {
                        Holds::WhileCrowded
                    } else {
                        Holds::Always
                    };
                    let field = |field_name| {
                        nickel::fields(refused)
                            .find(|(key, _)| *key == field_name)
                            .and_then(|(_, field)| field.value.as_ref())
                    };
                    let reason = field("reason")
                        .and_then(NickelValue::as_string)
                        .ok_or_else(|| Unfit::NoReason.at(&path))?;
                    self.into.refused.insert(
                        path.clone(),
                        Refusal {
                            reason: reason.as_str().to_owned(),
                            holds,
                        },
                    );
                    let value = field("value").ok_or_else(|| Unfit::NothingRefused.at(&path))?;
                    self.value(path, name, value, policy)
                }
                _ => value(&path, expr).map(|_| ()),
            };
        }
        if expr.as_record().is_some() {
            self.into
                .containers
                .insert(path.clone(), Container::Members);
            for (key, key_name, field) in nickel::named_fields(expr) {
                self.field(path.child(key), key_name, field, policy)?;
            }
            return Ok(());
        }
        let declared = value(&path, expr)?;
        if let HeldValue::List(items) = &declared {
            if items
                .iter()
                .any(|item| matches!(item, HeldValue::Table(_) | HeldValue::List(_)))
            {
                return Err(Unfit::Tables.at(&path));
            }
            self.into.containers.insert(path.clone(), Container::Set);
        }
        let own = self.comments.sources.written_at(expr);
        let own = own.into_iter().collect();
        self.unit(path.into(), name, expr, own, declared, policy);
        Ok(())
    }

    /// Splits the record declaring a keyed list into its tables, each into its fields, and those
    /// that are keyed lists too.
    fn tables(
        &mut self,
        list: &ListSite,
        by: &str,
        tables: &NickelValue,
        policy: Policy,
    ) -> Result<(), BadUnit> {
        let at = list.declared_at();
        if tables.as_record().is_none() {
            return Err(Unfit::KeyedList(by.to_owned()).at(&at));
        }
        self.told_apart(list.path(), Some(by), &at)?;
        for (name, named, field) in nickel::named_fields(tables) {
            let Some(expr) = &field.value else { continue };
            let path = at.child(name);
            if policy == Policy::Seed || seeded(field) {
                return Err(Unfit::SeededTable.at(&path));
            }
            if expr.as_record().is_none() {
                value(&path, expr)?;
                return Err(Unfit::KeyedValue(by.to_owned()).at(&path));
            }
            let own = nickel::fields(expr)
                .find(|(key, _)| *key == by)
                .and_then(|(_, field)| field.value.as_ref())
                .map(|own| value(&path.child(by), own))
                .transpose()?;
            let listed = list
                .listed(by, name, own.as_ref())
                .map_err(|why| Unfit::from(why).at(&path))?;
            self.table(&listed, named, expr, policy);
            for (key, key_name, field) in nickel::named_fields(expr) {
                if let Some(site) = listed.field(key)
                    && let Some(expr) = &field.value
                {
                    self.table_field(site, key_name, expr, policy)?;
                }
            }
        }
        Ok(())
    }

    /// Declares a field of a table, or splits the keyed list in it.
    fn table_field(
        &mut self,
        field: ListedField,
        name: TermPos,
        expr: &NickelValue,
        policy: Policy,
    ) -> Result<(), BadUnit> {
        if let Some((by, tables)) = nickel::keyed(expr) {
            return self.tables(&field.into(), by, tables, policy);
        }
        let at = field.declared_at();
        self.told_apart(field.path(), None, &at)?;
        let declared = value(&at, expr)?;
        let own = written(&self.comments.sources, name, expr);
        self.unit(field.into(), name, expr, own, declared, policy);
        Ok(())
    }

    /// Notes the field telling apart the tables of the list at `path`, none for a value owned
    /// whole, declared `at` in one table: every table of a list holds it the same way.
    fn told_apart(&mut self, path: String, by: Option<&str>, at: &Keys) -> Result<(), BadUnit> {
        let by = by.map(ToOwned::to_owned);
        let before = self.lists.entry(path).or_insert_with(|| by.clone());
        if *before == by {
            Ok(())
        } else {
            Err(Unfit::ToldApartTwice.at(at))
        }
    }

    /// Declares a table of a keyed list, read from `expr` and named at `name`, with nothing but
    /// the field telling it apart.
    fn table(&mut self, listed: &Listed, name: TermPos, expr: &NickelValue, policy: Policy) {
        let mut comments = Vec::new();
        self.comments.line(name, expr, &[], &mut comments);
        for (key, key_name, field) in nickel::named_fields(expr) {
            if key == listed.key()
                && let Some(id) = &field.value
            {
                self.comments
                    .member(key, key_name, id, &mut Vec::new(), &mut comments);
            }
        }
        let sources = &self.comments.sources;
        let named = sources.definition(name);
        let unit = OutputUnit {
            value: listed.identity().try_into(),
            policy,
            comments,
            inner: None,
            own: named
                .clone()
                .map_or_else(|| written(sources, name, expr), |named| vec![named]),
            named,
        };
        self.into.units.insert(listed.clone().into(), unit);
    }

    /// Declares one unit, `declared`, read from `expr`, written at `own` and named at `name`.
    fn unit(
        &mut self,
        path: UnitSite,
        name: TermPos,
        expr: &NickelValue,
        own: Vec<Definition>,
        declared: HeldValue,
        policy: Policy,
    ) {
        let mut comments = Vec::new();
        self.comments.line(name, expr, &[], &mut comments);
        self.comments.inside(expr, &mut Vec::new(), &mut comments);
        let unit = OutputUnit {
            value: declared.try_into(),
            policy,
            comments,
            inner: None,
            own,
            named: self.comments.sources.definition(name),
        };
        self.into.units.insert(path, unit);
    }
}

/// Whether a field, or any inside its value, is marked `gens.Seed`.
fn seeded(field: &Field) -> bool {
    let mut inside = field.value.iter().flat_map(nickel::fields);
    nickel::has_contract(field, "Seed") || inside.any(|(_, field)| seeded(field))
}

/// Where a value in a keyed list, named at `name`, is written: one position per value in it, or
/// else its own.
fn written(sources: &Sources<'_>, name: TermPos, value: &NickelValue) -> Vec<Definition> {
    let mut own = Vec::new();
    written_in(sources, value, &mut own);
    if own.is_empty() {
        own.extend(
            sources
                .definition(name)
                .or_else(|| sources.written_at(value)),
        );
    }
    own.sort_by(|one, other| (&one.file, one.span.start).cmp(&(&other.file, other.span.start)));
    own
}

/// The positions of the values in a record, whose own a merge or `gens.defaults` gives away.
fn written_in(sources: &Sources<'_>, value: &NickelValue, into: &mut Vec<Definition>) {
    let value = nickel::keyed(value).map_or(value, |(_, tables)| tables);
    if value.as_record().is_none() {
        into.extend(sources.written_at(value));
    }
    for (_, field) in nickel::fields(value) {
        if let Some(value) = &field.value {
            written_in(sources, value, into);
        }
    }
}

/// Reads the comments written beside values in YAML and TOML data files: the comment ending a
/// scalar's line, and the comment lines above a line, which go to the outermost value whose
/// name or first line is there.
struct Comments<'n> {
    sources: Sources<'n>,
    claimed: BTreeSet<Line>,
}

impl Comments<'_> {
    /// The comment lines above the line holding `name`, or a scalar `expr` when its name is
    /// written outside a data file, once per line; a record or list starts on the line of its
    /// first member or element.
    fn line(
        &mut self,
        name: TermPos,
        expr: &NickelValue,
        within: &[Within],
        into: &mut Vec<Comment>,
    ) {
        let scalar = expr.as_record().is_none() && expr.as_array().is_none();
        let above = self
            .sources
            .above(name)
            .or_else(|| scalar.then(|| self.sources.above(self.sources.position(expr)))?);
        if let Some((line, lines)) = above
            && self.claimed.insert(line)
        {
            into.extend(lines.into_iter().map(|text| Comment {
                within: within.to_vec(),
                slot: Slot::Above,
                text,
            }));
        }
    }

    /// The comments beside and inside the `member` under `key`, named at `name`.
    fn member(
        &mut self,
        key: &str,
        name: TermPos,
        member: &NickelValue,
        within: &mut Vec<Within>,
        into: &mut Vec<Comment>,
    ) {
        within.push(Within::Key(key.to_owned()));
        self.line(name, member, within, into);
        self.inside(member, within, into);
        within.pop();
    }

    /// The comments inside `expr`, at their positions below `within`.
    fn inside(&mut self, expr: &NickelValue, within: &mut Vec<Within>, into: &mut Vec<Comment>) {
        if expr.as_record().is_some() {
            for (key, name, field) in nickel::named_fields(expr) {
                if let Some(member) = &field.value {
                    self.member(key, name, member, within, into);
                }
            }
        } else if let Some(array) = expr.as_array() {
            let elements = array
                .into_opt()
                .into_iter()
                .flat_map(|array| array.array.iter());
            for (index, element) in elements.enumerate() {
                within.push(Within::Index(index));
                self.line(self.sources.position(element), element, within, into);
                self.inside(element, within, into);
                within.pop();
            }
        } else if let Some(text) = self.sources.trailing(expr) {
            into.push(Comment {
                within: within.clone(),
                slot: Slot::Trailing,
                text,
            });
        }
    }
}

/// A Nickel number: an integer where it is one that fits.
pub(crate) fn from_number(number: &Number) -> HeldValue {
    i64::try_from(number).map_or_else(|_| HeldValue::Float(number.to_f64()), HeldValue::Integer)
}

/// Reads an evaluated Nickel value, declared at `path`, as a file would hold it.
pub(crate) fn value(path: &Keys, expr: &NickelValue) -> Result<HeldValue, BadUnit> {
    if expr.as_record().is_some() {
        nickel::fields(expr)
            .filter_map(|(key, field)| field.value.as_ref().map(|field| (key, field)))
            .map(|(key, field)| Ok((key.to_owned(), value(&path.child(key), field)?)))
            .collect::<Result<_, _>>()
            .map(HeldValue::Table)
    } else if let Some(array) = expr.as_array() {
        array
            .into_opt()
            .into_iter()
            .flat_map(|array| array.array.iter())
            .map(|item| value(path, item))
            .collect::<Result<_, _>>()
            .map(HeldValue::List)
    } else if let Some(text) = expr.as_string() {
        Ok(HeldValue::Text(text.as_str().to_owned()))
    } else if let Some(boolean) = expr.as_bool() {
        Ok(HeldValue::Boolean(boolean))
    } else if let Some(number) = expr.as_number() {
        Ok(from_number(number))
    } else if expr.is_null() {
        Ok(HeldValue::Null)
    } else if nickel::keyed(expr).is_some() {
        Err(Unfit::KeyedInside.at(path))
    } else if let Some(variant) = expr.as_enum_variant() {
        let tag = enum_tag_quoted(variant.tag.ident());
        Err(Unfit::Tag(tag).at(path))
    } else {
        Err(Unfit::NotData.at(path))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::nickel::Nickel;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn declared(
        output: &str,
        policy: Policy,
    ) -> crate::error::Result<Result<BTreeMap<ProjectFile, OutputValues>, BadOutput>> {
        let mut nickel = Nickel::default();
        let files = nickel.load_text(Path::new("/p/output.ncl"), output.to_owned())?;
        let files = nickel.deep(files)?;
        Ok(files_declared(&files, policy, nickel.sources()))
    }

    #[test]
    fn an_output_no_file_can_hold_is_refused_by_the_value_at_fault() -> TestResult {
        let keyed = r#"'Keyed { by = "id", tables = {} }"#;
        for (output, said) in [
            ("1", "an output is a record of files"),
            (
                r#"{ "a.toml" = 1 }"#,
                "a.toml: expected a record of values, or text",
            ),
            (
                r#"{ "a.toml" = { t = { x = 'Refuse { value = 1 } } } }"#,
                "a.toml#t.x: a refusal gives its reason",
            ),
            (
                r#"{ "a.toml" = { t = { x = 'Alone { reason = "r" } } } }"#,
                "a.toml#t.x: a refusal has a value",
            ),
            (
                &format!(r#"{{ "a.toml" = {{ t = 'Freeze {{ x = {keyed} }} }} }}"#),
                "a.toml#t.x: gens.Keyed marks no list inside a value written whole; write the list",
            ),
            (
                r#"{ "a.toml" = { x = fun y => y } }"#,
                "a.toml#x: holds a value no data file can, such as a function",
            ),
        ] {
            let refused = declared(output, Policy::Enforce)?.unwrap_err();
            assert_eq!(refused.to_string(), said);
        }
        Ok(())
    }

    #[test]
    fn an_output_written_once_holds_no_table_of_a_keyed_list() -> TestResult {
        let output = r#"{ "a.toml".t = 'Keyed { by = "id", tables.one.v = 1 } }"#;
        let refused = declared(output, Policy::Seed)?.unwrap_err();
        assert!(
            refused
                .to_string()
                .starts_with("a.toml#t.one: gens.Seed marks no table")
        );
        Ok(())
    }

    #[test]
    fn a_table_without_values_is_written_where_it_is_named() -> TestResult {
        let output = r#"{ "a.toml".t = 'Keyed { by = "id", tables = { one = {} } } }"#;
        let files = declared(output, Policy::Enforce)??;
        let units = files.values().flat_map(|file| file.units.values());
        let own: Vec<&str> = units
            .flat_map(|unit| &unit.own)
            .map(|defined| &output[defined.span.clone()])
            .collect();
        assert_eq!(own, ["one"]);
        Ok(())
    }
}
