//! The meros targets a declaration and the last state make together.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use meros::{
    Cause, Comment, Declared, Force, Outcome, Policy, Schema, Target, TargetPlan, UnitKey, Value,
    ValueCause, Within,
};

use crate::Result;
use crate::declaration::{ClaimedFile, Declaration};
use crate::state::{State, Written};
use crate::trace::Held;
use crate::unit::{Container, Keys, ProjectFile, UnitPath, UnitSite};

/// Pairs each file's declared units with what was last written there; a file that is only
/// recorded gets an empty declaration, so the units still mine are removed. Files written whole
/// are left to [`crate::text`].
pub(crate) fn targets(
    root: &Path,
    declaration: &Declaration,
    state: &State,
) -> Result<Vec<Target>> {
    let files: BTreeSet<&ProjectFile> = declaration.files().chain(state.files()).collect();
    files
        .into_iter()
        .filter(|file| match declaration.file(file) {
            Some(_) => declaration.text_lineage(file).is_none(),
            None => state.get(file).is_some_and(|last| last.text.is_none()),
        })
        .map(|file| {
            let declared = declaration.file(file);
            let last = state.get(file);
            let schema = schema(containers(declared, last))?;
            let declaration = declared
                .map_or_else(BTreeMap::new, whole)
                .into_iter()
                .map(|(keys, mut declared)| {
                    if !file.holds_comments() {
                        declared.comments.clear();
                    }
                    Ok((keys.to_meros()?, declared))
                })
                .collect::<Result<_>>()?;
            Ok(Target {
                format: file.format()?,
                file: file.under(root),
                schema,
                declaration,
                record: last.map_or_default(|last| last.record.clone()),
            })
        })
        .collect()
}

/// The state with each list or table gens wrote whole, and now declares in parts, in parts.
pub(crate) fn apart(
    root: &Path,
    declaration: &Declaration,
    mut state: State,
    read: impl Fn(&ProjectFile) -> Result<Option<Vec<u8>>>,
) -> Result<State> {
    for target in targets(root, declaration, &state)? {
        let file = ProjectFile::within(root, &target.file)?;
        let (Some(claimed), Some(last)) = (declaration.file(&file), state.get(&file)) else {
            continue;
        };
        let split = |key: &UnitKey| match UnitPath::try_from(key) {
            Ok(UnitPath::Declared(UnitSite::Value(keys))) => {
                let kind = claimed.containers.get(&keys)?;
                Some((UnitPath::from(keys), kind))
            }
            _ => None,
        };
        if !last.record.entries.keys().any(|key| split(key).is_some()) {
            continue;
        }
        let bytes = read(&file)?;
        let text = bytes.as_deref().map(str::from_utf8).transpose()?;
        let mut held = Held::read(
            &target.file,
            target.format,
            &target.schema,
            bytes.as_deref(),
            text,
        )?;
        let whole: Vec<(UnitKey, UnitPath)> = as_written(&target, last, bytes.clone())?
            .into_iter()
            .filter_map(|key| {
                let (unit, kind) = split(&key)?;
                let value = held.at(&unit)?;
                kind.holds(&value).then_some((key, unit))
            })
            .collect();
        let part_of = |key: &UnitKey| {
            let part = UnitPath::try_from(key).ok()?;
            let (_, unit) = whole.iter().find(|(_, unit)| unit.covers(&part))?;
            (*unit != part).then_some((unit, part))
        };
        let path = target.file.clone();
        let snapshot = meros::read_bytes(vec![(target, bytes)])?;
        let mut last = last.clone();
        last.record = meros::adopt(&snapshot, &path, |key, _| {
            part_of(key).is_some().then_some(Policy::Enforce)
        })?;
        let parts: Vec<_> = last.record.entries.keys().filter_map(part_of).collect();
        for (unit, part) in parts {
            if let Some(origin) = last.origins.get(unit).cloned() {
                last.origins.insert(part.clone(), origin);
            }
            if let Some(source) = last.sources.get(unit).copied() {
                last.sources.insert(part.clone(), source);
            }
            if last.adopted.contains(unit) {
                last.adopted.insert(part);
            }
        }
        for (key, unit) in &whole {
            last.record.entries.remove(key);
            last.record.comments.remove(key);
            last.origins.remove(unit);
            last.sources.remove(unit);
            if !last.adopted.remove(unit) {
                last.record.containers.insert(key.clone());
            }
        }
        state.insert(file, last);
    }
    Ok(state)
}

/// The recorded units still as gens wrote them, which declaring nothing would remove.
fn as_written(target: &Target, last: &Written, bytes: Option<Vec<u8>>) -> Result<Vec<UnitKey>> {
    let undeclared = Target {
        schema: schema(last.containers.clone())?,
        declaration: meros::Declaration::default(),
        ..target.clone()
    };
    let plan = meros::plan(&meros::read_bytes(vec![(undeclared, bytes)])?, &Force::Off)?;
    let written = |outcome: &Outcome| match outcome {
        Outcome::Removed => true,
        Outcome::Conflict(conflict) => conflict.cause == Cause::Value(ValueCause::InnerComment),
        _ => false,
    };
    Ok(plan
        .targets()
        .flat_map(TargetPlan::outcomes)
        .filter(|(_, outcome)| written(outcome))
        .map(|(key, _)| key.clone())
        .collect())
}

fn schema(containers: BTreeMap<Keys, Container>) -> Result<Schema> {
    containers
        .into_iter()
        .map(|(path, container)| Ok((path.to_meros()?, container.identity())))
        .collect()
}

/// The declared units with the tables of each keyed list gathered into it, as meros takes them.
fn whole(claimed: &ClaimedFile) -> BTreeMap<Keys, Declared> {
    let mut whole = BTreeMap::new();
    let mut lists: BTreeMap<&Keys, (Vec<Value>, Vec<Comment>)> = BTreeMap::new();
    for (site, claim) in &claimed.units {
        let declared = claim.declared.clone();
        match site {
            UnitSite::Value(keys) => {
                whole.insert(keys.clone(), declared);
            }
            UnitSite::Listed(_) => {
                let (tables, comments) = lists.entry(site.keys()).or_default();
                let index = Within::Index(tables.len());
                comments.extend(declared.comments.into_iter().map(|comment| Comment {
                    within: [index.clone()].into_iter().chain(comment.within).collect(),
                    ..comment
                }));
                tables.push(declared.value);
            }
        }
    }
    whole.extend(lists.into_iter().map(|(keys, (tables, comments))| {
        let list = Declared {
            value: Value::List(tables),
            policy: Policy::Enforce,
            comments,
        };
        (keys.clone(), list)
    }));
    whole
}

/// The containers of one file: those declared now, and those last written that no declared
/// unit has since taken over whole.
pub(crate) fn containers(
    declared: Option<&ClaimedFile>,
    last: Option<&Written>,
) -> BTreeMap<Keys, Container> {
    let mut containers = last.map_or_default(|last| last.containers.clone());
    if let Some(declared) = declared {
        containers.retain(|path, _| {
            !declared
                .units
                .keys()
                .any(|unit| matches!(unit, UnitSite::Value(keys) if keys.covers(path)))
        });
        containers.extend(declared.containers.clone());
    }
    containers
}

#[cfg(test)]
mod tests {
    use meros::{Entry, Format, Record};

    use super::*;
    use crate::declaration::{FileDeclaration, OutputDeclaration};
    use crate::unit::Origin;

    fn text(text: &str) -> Value {
        Value::String(text.to_owned())
    }

    fn table(fields: &[(&str, Value)]) -> Value {
        let fields = fields.iter().cloned();
        Value::Map(fields.map(|(key, value)| (key.to_owned(), value)).collect())
    }

    /// Declares `pins` in parts of a kind, one part named `a`.
    fn in_parts(kind: &Container) -> Result<Declaration> {
        let pins = Keys::top("pins");
        let (part, value) = match kind {
            Container::Members => (pins.child("a").into(), Value::Integer(1)),
            Container::Set => (pins.clone().into(), Value::List(vec![text("a")])),
            Container::Keyed(by) => {
                let mut held = BTreeMap::new();
                let listed = pins.listed(by, "a", &mut held)?;
                (UnitSite::from(listed), Value::Map(held))
            }
        };
        let declared = Declared {
            value,
            policy: Policy::Enforce,
            comments: Vec::new(),
        };
        let file = FileDeclaration {
            units: BTreeMap::from([(part, declared)]),
            containers: BTreeMap::from([(pins, kind.clone())]),
            ..FileDeclaration::default()
        };
        Ok(Declaration::combine(vec![OutputDeclaration {
            origin: Origin::new("own", "own.pins"),
            registry: None,
            files: BTreeMap::from([(ProjectFile::parse("own.toml")?, file)]),
        }])?)
    }

    /// The units recorded of `held` once `pins`, written whole as `written`, is declared in parts.
    fn recorded(held: &str, written: &Value, kind: &Container) -> Result<Vec<String>> {
        let file = ProjectFile::parse("own.toml")?;
        let entry = Entry::owned(written, Format::Toml).ok_or("a value has a hash")?;
        let last = Written {
            record: Record {
                entries: BTreeMap::from([(UnitKey::try_from("pins".to_owned())?, entry)]),
                ..Record::default()
            },
            ..Written::default()
        };
        let state = apart(
            Path::new("/project"),
            &in_parts(kind)?,
            State::from_iter([(file.clone(), last)]),
            |_| Ok(Some(held.as_bytes().to_vec())),
        )?;
        let written = state.get(&file).ok_or("the file stays recorded")?;
        let units = written.record.entries.keys();
        Ok(units.map(|unit| unit.as_str().to_owned()).collect())
    }

    #[test]
    fn a_value_goes_apart_only_where_it_holds_parts_of_the_declared_kind() -> Result<()> {
        let keyed = Container::Keyed("id".to_owned());
        let off = Value::Boolean(false);
        let list = Value::List(vec![text("a"), text("b")]);
        let members = table(&[("a", Value::Integer(1)), ("b", Value::Integer(2))]);
        let tables = Value::List(vec![
            table(&[("id", text("a"))]),
            table(&[("id", text("b"))]),
        ]);
        let (list_held, members_held) = (r#"pins = ["a", "b"]"#, "pins = { a = 1, b = 2 }");
        let tables_held = r#"pins = [{ id = "a" }, { id = "b" }]"#;
        let whole = &["pins"][..];
        let cases = [
            ("pins = false", &off, Container::Set, whole),
            ("pins = false", &off, Container::Members, whole),
            ("pins = false", &off, keyed.clone(), whole),
            (list_held, &list, Container::Members, whole),
            (members_held, &members, Container::Set, whole),
            (members_held, &members, keyed.clone(), whole),
            (
                list_held,
                &list,
                Container::Set,
                &[r#"pins[="a"]"#, r#"pins[="b"]"#],
            ),
            (
                members_held,
                &members,
                Container::Members,
                &["pins.a", "pins.b"],
            ),
            (
                tables_held,
                &tables,
                keyed,
                &[r#"pins[id="a"]"#, r#"pins[id="b"]"#],
            ),
        ];
        for (held, written, kind, units) in cases {
            assert_eq!(recorded(held, written, &kind)?, units, "{held} as {kind:?}");
        }
        Ok(())
    }

    #[test]
    fn a_value_edited_since_gens_wrote_it_stays_recorded_whole() -> Result<()> {
        let list = Value::List(vec![text("a")]);
        for held in [r#"pins = ["a", "mine"]"#, "pins = true", ""] {
            assert_eq!(recorded(held, &list, &Container::Set)?, ["pins"], "{held}");
        }
        Ok(())
    }
}
