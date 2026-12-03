//! Prototype: a project's `gens.ncl` merges packages from registries and customizes them; each
//! package reads project files and declares values for them; meros writes those values into
//! the files the user also edits, and each owned value keeps the package part it came from.
//!
//! Usage: `gens sync PROJECT [--registry DIR]... [--check] [--adopt]`
//!        `gens explain PROJECT FILE#UNIT`

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use meros::{
    Cause, Force, Format, Identity, Outcome, Plan, Policy, Record, Schema, Target, Value,
    ValueCause,
};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

// Domain

/// A file path relative to the project root.
type ProjectFile = PathBuf;

/// One unit a fragment declares.
#[derive(Debug, Clone)]
struct Declared {
    value: Value,
    /// `CreateOnly` for a seed the project owns once written, else `Enforce`.
    policy: Policy,
}

/// How a declared table or list is owned: each member, or each element, on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Container {
    Members,
    Set,
}

impl Container {
    fn identity(self) -> Identity {
        match self {
            Self::Members => Identity::Members,
            Self::Set => Identity::Set,
        }
    }
}

/// What fragments declare for one file: units by path, and the containers they lie in.
#[derive(Debug, Default)]
struct FileDeclaration {
    units: BTreeMap<String, Declared>,
    containers: BTreeMap<String, Container>,
}

/// The values fragments want, per file.
type Desired = BTreeMap<ProjectFile, FileDeclaration>;

/// The package part a unit's value comes from, as `package/part`.
type Origin = String;

/// Per file, per unit, the package part that declares it.
type Origins = BTreeMap<ProjectFile, BTreeMap<String, Origin>>;

/// What was last written in one file: meros's record, the origin of each unit, and the
/// containers the units lay in, which meros needs again to retire them.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Written {
    record: Record,
    origins: BTreeMap<String, Origin>,
    #[serde(default)]
    containers: BTreeMap<String, Container>,
}

/// Persisted between runs.
type State = BTreeMap<ProjectFile, Written>;

const STATE: &str = ".gens/state.json";
const DECLARATION: &str = "gens.ncl";
const USAGE: &str = "usage: gens sync PROJECT [--registry DIR]... [--check] [--adopt]\n       gens explain PROJECT FILE#UNIT";
// shortcut: the std library is found in the source tree; ship it with the binary once this leaves the prototype.
const STDLIB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/nickel/std");

// Core

/// Pairs each file's desired values with what was last written there; a file that is only
/// recorded gets an empty declaration, so the units still mine are removed.
fn targets(root: &Path, desired: &Desired, state: &State) -> Result<Vec<Target>> {
    let files: BTreeSet<&ProjectFile> = desired.keys().chain(state.keys()).collect();
    files
        .into_iter()
        .map(|file| {
            let declared = desired.get(file);
            let last = state.get(file).cloned().unwrap_or_default();
            let schema = containers(declared, &last)
                .into_iter()
                .map(|(path, container)| Ok((meros::Path::parse(&path)?, container.identity())))
                .collect::<Result<Schema>>()?;
            let declaration = declared
                .into_iter()
                .flat_map(|declared| &declared.units)
                .map(|(unit, declared)| {
                    Ok((
                        meros::Path::parse(unit)?,
                        declared.value.clone(),
                        declared.policy.clone(),
                    ))
                })
                .collect::<Result<_>>()?;
            Ok(Target {
                format: format(file)?,
                file: root.join(file),
                schema,
                declaration,
                record: last.record,
            })
        })
        .collect()
}

/// The containers of one file: those declared now, and those last written that no declared
/// unit has since taken over whole.
fn containers(declared: Option<&FileDeclaration>, last: &Written) -> BTreeMap<String, Container> {
    let mut containers = last.containers.clone();
    if let Some(declared) = declared {
        containers.retain(|path, _| {
            !declared
                .units
                .keys()
                .any(|unit| path == unit || inside(path, unit))
        });
        containers.extend(declared.containers.clone());
    }
    containers
}

/// A unit key split before its first selector: `a.b[="x"]` into `a.b` and `[="x"]`.
fn split_selector(key: &str) -> (&str, &str) {
    key.split_at(key.find('[').unwrap_or(key.len()))
}

/// Combines the fragments' values; two fragments writing the same or nested units is an error
/// naming both.
fn combine(outputs: Vec<(Origin, Desired)>) -> Result<(Desired, Origins)> {
    let mut desired = Desired::new();
    let mut origins = Origins::new();
    for (origin, files) in outputs {
        for (file, declaration) in files {
            let claimed = origins.entry(file.clone()).or_default();
            let combined = desired.entry(file.clone()).or_default();
            for (unit, declared) in declaration.units {
                if let Some((other, owner)) =
                    claimed.iter().find(|(other, _)| overlap(&unit, other))
                {
                    let file = file.display();
                    return Err(format!(
                        "{file}#{unit}: written by {origin} and by {owner} as {other}"
                    )
                    .into());
                }
                claimed.insert(unit.clone(), origin.clone());
                combined.units.insert(unit, declared);
            }
            combined.containers.extend(declaration.containers);
        }
    }
    Ok((desired, origins))
}

/// Whether `inner` lies inside `outer`.
fn inside(inner: &str, outer: &str) -> bool {
    inner
        .strip_prefix(outer)
        .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
}

/// Whether two units are the same or one lies inside the other.
fn overlap(unit: &str, other: &str) -> bool {
    unit == other || inside(unit, other) || inside(other, unit)
}

/// Where a unit comes from: the fragment declaring it now, else the one that wrote it.
fn origin<'a>(file: &Path, unit: &str, origins: &'a Origins, state: &'a State) -> &'a str {
    let (path, _) = split_selector(unit);
    let declared =
        |units: &'a BTreeMap<String, Origin>| units.get(unit).or_else(|| units.get(path));
    origins
        .get(file)
        .and_then(declared)
        .or_else(|| {
            state
                .get(file)
                .and_then(|written| declared(&written.origins))
        })
        .map_or("unknown", String::as_str)
}

/// A meros path for the keys, quoting those that are not bare.
fn render(keys: &[String]) -> String {
    let bare = |key: &String| {
        !key.is_empty()
            && key
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '-')
    };
    keys.iter()
        .map(|key| {
            if bare(key) {
                key.clone()
            } else {
                serde_json::Value::String(key.clone()).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The format a file's extension names.
fn format(file: &Path) -> Result<Format> {
    match file.extension().and_then(|extension| extension.to_str()) {
        Some("toml") => Ok(Format::Toml),
        Some("json") => Ok(Format::Json),
        Some("yaml" | "yml") => Ok(Format::Yaml),
        _ => Err(format!("{}: no format for this extension", file.display()).into()),
    }
}

/// Whether applying the plan would change a file or a record.
fn changes(plan: &Plan) -> bool {
    plan.targets()
        .flat_map(|target| target.outcomes().values())
        .any(|outcome| *outcome != Outcome::Unchanged)
}

// Edges

/// Evaluates a Nickel source, importing from the std library and the registries, and renders
/// its error as text.
// shortcut: registries are local directories; fetch and pin them (phora, gens.lock) once this leaves the prototype.
fn eval(source: &str, registries: &[PathBuf]) -> Result<nickel_lang::Expr> {
    let paths = std::iter::once(STDLIB.into())
        .chain(registries.iter().map(Into::into))
        .collect();
    nickel_lang::Context::new()
        .with_added_import_paths(paths)
        .eval_deep_for_export(source)
        .map_err(|error| {
            let mut text = Vec::new();
            match error.format(&mut text, nickel_lang::ErrorFormat::Text) {
                Ok(()) => String::from_utf8_lossy(&text).into_owned(),
                Err(_) => format!("{error:?}"),
            }
            .into()
        })
}

// shortcut: paths are quoted, not escaped; a `"` or `%{` in a path fails evaluation.
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

/// A Nickel record holding each file, parsed by Nickel's own import.
fn imports(root: &Path, files: &[ProjectFile]) -> String {
    let fields = files
        .iter()
        .map(|file| format!("{} = import {}", quoted(file), quoted(&root.join(file))))
        .collect::<Vec<_>>();
    format!("{{ {} }}", fields.join(", "))
}

/// The project's declaration with what gens knows of the project merged in as `project`, the
/// packages only.
fn declared(root: &Path, files: &[ProjectFile]) -> String {
    format!(
        "std.record.remove \"project\" ((import {}) & {{ project = {{ files = {} }} }})",
        quoted(&root.join(DECLARATION)),
        imports(root, files)
    )
}

/// The packages' input files: each package's `inputs` lists globs over the files loaded so far,
/// until the files they match stop changing.
fn inputs(root: &Path, registries: &[PathBuf]) -> Result<Vec<ProjectFile>> {
    let mut files = Vec::new();
    for _round in 0..8 {
        let source = format!(
            "{} |> std.record.values |> std.array.flat_map (fun package => std.record.get_or \"inputs\" [] package)",
            declared(root, &files)
        );
        let globs = eval(&source, registries)?;
        let globs = globs.as_array().ok_or("`inputs` is a list of globs")?;
        let mut matched = BTreeSet::new();
        for glob in globs.iter() {
            let glob = glob.as_str().ok_or("`inputs` is a list of globs")?;
            for file in glob::glob(&root.join(glob).to_string_lossy())? {
                matched.insert(file?.strip_prefix(root)?.to_owned());
            }
        }
        let matched: Vec<_> = matched.into_iter().collect();
        if matched == files {
            return Ok(files);
        }
        files = matched;
    }
    Err("`inputs` did not settle within 8 rounds".into())
}

/// What each package part declares, by origin. A package lists the packages it `requires` and
/// its `values`: per part, a record of project files.
fn packages(root: &Path, registries: &[PathBuf]) -> Result<Vec<(Origin, Desired)>> {
    let source = format!(
        "{} |> std.record.map (fun _ package => {{ \
         requires = std.record.get_or \"requires\" {{}} package, \
         values = std.record.get_or \"values\" {{}} package }})",
        declared(root, &inputs(root, registries)?)
    );
    let output = eval(&source, registries)?;
    let packages = output
        .as_record()
        .ok_or("gens.ncl is a record of packages")?;
    let names: BTreeSet<String> = packages.iter().map(|(name, _)| name.to_owned()).collect();
    let mut outputs = Vec::new();
    for (name, package) in packages.iter() {
        let package = package.ok_or(format!("{name}: no package"))?;
        let field = |key| {
            package
                .as_record()
                .and_then(|package| package.value_by_name(key))
        };
        let requires = field("requires").ok_or(format!("{name}: no `requires`"))?;
        for (required, _) in requires
            .as_record()
            .ok_or(format!("{name}: `requires` is a record"))?
            .iter()
        {
            if !names.contains(required) {
                return Err(
                    format!("{name} requires {required}, which gens.ncl does not merge").into(),
                );
            }
        }
        let values = field("values").ok_or(format!("{name}: no `values`"))?;
        for (part, files) in values
            .as_record()
            .ok_or(format!("{name}: `values` is a record"))?
            .iter()
        {
            let files = files.ok_or(format!("{name}/{part}: no files"))?;
            outputs.push((format!("{name}/{part}"), desired(&files)?));
        }
    }
    Ok(outputs)
}

/// The units one part declares, per file.
fn desired(files: &nickel_lang::Expr) -> Result<Desired> {
    let files = files.as_record().ok_or("a part is a record of files")?;
    let mut desired = Desired::new();
    for (file, values) in files.iter() {
        let values = values.ok_or(format!("{file}: no values"))?;
        if values.as_record().is_none() {
            return Err(format!("{file}: expected a record").into());
        }
        let declared = desired.entry(PathBuf::from(file)).or_default();
        split(&mut Vec::new(), &values, &Policy::Enforce, declared)?;
    }
    Ok(desired)
}

/// Splits a declared value into the units it owns: a record's fields and a list's elements one
/// by one, down to plain values. `core.freeze` owns a value as written; `core.seed` writes once.
fn split(
    keys: &mut Vec<String>,
    expr: &nickel_lang::Expr,
    policy: &Policy,
    into: &mut FileDeclaration,
) -> Result<()> {
    let path = render(keys);
    let unit = |value| Declared {
        value,
        policy: policy.clone(),
    };
    match expr.as_enum_variant() {
        Some(("Freeze", frozen)) => {
            into.units.insert(path, unit(value(&frozen)?));
            return Ok(());
        }
        Some(("Seed", seeded)) => return split(keys, &seeded, &Policy::CreateOnly, into),
        Some((tag, _)) => return Err(format!("{path}: unknown mark '{tag}").into()),
        None => {}
    }
    if let Some(record) = expr.as_record() {
        if !keys.is_empty() {
            into.containers.insert(path, Container::Members);
        }
        for (key, field) in record.iter() {
            let Some(field) = field else { continue };
            keys.push(key.to_owned());
            split(keys, &field, policy, into)?;
            keys.pop();
        }
        return Ok(());
    }
    let value = value(expr)?;
    if let Value::List(items) = &value {
        if items
            .iter()
            .any(|item| matches!(item, Value::Map(_) | Value::List(_)))
        {
            return Err(format!(
                "{path}: elements of a list of tables have no identity; use core.freeze"
            )
            .into());
        }
        into.containers.insert(path.clone(), Container::Set);
    }
    into.units.insert(path, unit(value));
    Ok(())
}

/// Reads an evaluated Nickel value as a meros value.
fn value(expr: &nickel_lang::Expr) -> Result<Value> {
    if let Some(record) = expr.as_record() {
        record
            .iter()
            .filter_map(|(key, field)| field.map(|field| (key, field)))
            .map(|(key, field)| Ok((key.to_owned(), value(&field)?)))
            .collect::<Result<_>>()
            .map(Value::Map)
    } else if let Some(array) = expr.as_array() {
        array
            .iter()
            .map(|item| value(&item))
            .collect::<Result<_>>()
            .map(Value::List)
    } else if let Some(text) = expr.as_str() {
        Ok(Value::String(text.to_owned()))
    } else if let Some(boolean) = expr.as_bool() {
        Ok(Value::Boolean(boolean))
    } else if let Some(number) = expr.as_number() {
        Ok(number
            .as_i64()
            .map_or_else(|| Value::Float(number.as_f64()), Value::Integer))
    } else {
        Err("a fragment value has no TOML form".into())
    }
}

fn load(root: &Path) -> Result<State> {
    match fs::read(root.join(STATE)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(State::new()),
        Err(error) => Err(error.into()),
    }
}

fn save(
    root: &Path,
    applied: meros::Applied,
    desired: &Desired,
    origins: &Origins,
    before: &State,
) -> Result<()> {
    let mut state = State::new();
    for target in applied.targets {
        if target.record.entries.is_empty() {
            continue;
        }
        let file = target.file.strip_prefix(root)?.to_owned();
        let containers = containers(
            desired.get(&file),
            &before.get(&file).cloned().unwrap_or_default(),
        );
        let units = target.record.entries.keys().map(meros::UnitKey::as_str);
        let origins = units
            .map(|unit| {
                (
                    unit.to_owned(),
                    origin(&file, unit, origins, before).to_owned(),
                )
            })
            .collect();
        state.insert(
            file,
            Written {
                record: target.record,
                origins,
                containers,
            },
        );
    }
    let path = root.join(STATE);
    fs::create_dir_all(path.parent().ok_or("state path has a parent")?)?;
    fs::write(path, serde_json::to_vec_pretty(&state)?)?;
    Ok(())
}

fn report(root: &Path, plan: &Plan, origins: &Origins, state: &State) {
    for target in plan.targets() {
        let file = target.file().strip_prefix(root).unwrap_or(target.file());
        for (unit, outcome) in target.outcomes() {
            if *outcome != Outcome::Unchanged {
                let origin = origin(file, unit.as_str(), origins, state);
                println!(
                    "{}#{}: {} ← {origin}",
                    file.display(),
                    unit.as_str(),
                    described(outcome)
                );
            }
        }
    }
}

fn described(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Unchanged => "unchanged".to_owned(),
        Outcome::Created => "created".to_owned(),
        Outcome::Replaced => "replaced".to_owned(),
        Outcome::Removed => "removed".to_owned(),
        Outcome::Released => "released".to_owned(),
        Outcome::Forced(cause) => format!("forced, {}", value_cause(*cause)),
        Outcome::Conflict(conflict) => format!("conflict, {}", cause(conflict.cause)),
    }
}

fn cause(cause: Cause) -> &'static str {
    match cause {
        Cause::Value(cause) => value_cause(cause),
        Cause::Duplicate => "several entries share its key",
        Cause::ScalarParent => "a parent is not a table",
        Cause::WrongContainerKind => "its container is the wrong kind",
        Cause::Unhashable => "the current value has no canonical form",
    }
}

fn value_cause(cause: ValueCause) -> &'static str {
    match cause {
        ValueCause::ForeignEdit => "edited since written",
        ValueCause::ForeignDeletion => "deleted since written",
        ValueCause::InnerComment => "holds a comment",
    }
}

/// What a sync does besides applying: only report (`check`), or first take over the values
/// the project already holds where packages declare units (`adopt`).
#[derive(Debug, Default)]
struct Mode {
    check: bool,
    adopt: bool,
}

fn sync(root: &Path, registries: &[PathBuf], mode: &Mode) -> Result<ExitCode> {
    let (desired, origins) = combine(packages(root, registries)?)?;
    let state = load(root)?;
    let mut targets = targets(root, &desired, &state)?;
    if mode.adopt {
        let snapshot = meros::read(targets.clone())?;
        for target in &mut targets {
            let declared = origins.get(target.file.strip_prefix(root)?);
            target.record = meros::adopt(&snapshot, &target.file, |unit, _| {
                let (path, _) = split_selector(unit.as_str());
                declared
                    .is_some_and(|units| {
                        units.contains_key(unit.as_str()) || units.contains_key(path)
                    })
                    .then_some(Policy::Enforce)
            })?;
        }
    }
    let plan = meros::plan(&meros::read(targets)?, Force::Off)?;
    report(root, &plan, &origins, &state);
    if plan.conflicts().next().is_some() || (mode.check && changes(&plan)) {
        return Ok(ExitCode::FAILURE);
    }
    if !mode.check {
        save(root, meros::apply(plan)?, &desired, &origins, &state)?;
    }
    Ok(ExitCode::SUCCESS)
}

/// Names the fragment a unit came from and whether the file still holds what it wrote.
fn explain(root: &Path, address: &str) -> Result<ExitCode> {
    let (file, unit) = address.split_once('#').ok_or("expected FILE#UNIT")?;
    let file = PathBuf::from(file);
    let mut state = load(root)?;
    let written = state
        .remove(&file)
        .ok_or(format!("{}: nothing written", file.display()))?;
    let origin = written
        .origins
        .get(unit)
        .ok_or(format!("{address}: not owned"))?
        .clone();
    // Retiring the unit in a dry plan tells mine from foreign: meros would remove only a unit
    // still holding what it wrote.
    let state = State::from([(file, written)]);
    let plan = meros::plan(
        &meros::read(targets(root, &Desired::new(), &state)?)?,
        Force::Off,
    )?;
    let as_written = plan
        .targets()
        .flat_map(meros::TargetPlan::outcomes)
        .any(|(key, outcome)| key.as_str() == unit && *outcome == Outcome::Removed);
    let status = if as_written {
        "as written"
    } else {
        "edited since written"
    };
    println!("{address} ← {origin} ({status})");
    Ok(ExitCode::SUCCESS)
}

fn run(args: &[String]) -> Result<ExitCode> {
    match args {
        [command, project, address] if command == "explain" => {
            explain(&fs::canonicalize(project)?, address)
        }
        [command, project, rest @ ..] if command == "sync" => {
            let mut mode = Mode::default();
            let mut registries = Vec::new();
            let mut rest = rest.iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--check" => mode.check = true,
                    "--adopt" => mode.adopt = true,
                    "--registry" => {
                        let dir = rest.next().ok_or(USAGE)?;
                        registries.push(fs::canonicalize(dir)?);
                    }
                    _ => return Err(USAGE.into()),
                }
            }
            sync(&fs::canonicalize(project)?, &registries, &mode)
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run(&args).unwrap_or_else(|error| {
        eprintln!("error: {error}");
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_quotes_keys_that_are_not_bare() {
        let keys = ["lint", "per-file-ignores", "test_*.py"].map(str::to_owned);
        assert_eq!(render(&keys), r#"lint.per-file-ignores."test_*.py""#);
    }

    #[test]
    fn units_overlap_when_equal_or_nested() {
        assert!(overlap("lints", "lints"));
        assert!(overlap("lints.workspace", "lints"));
        assert!(overlap("lints", "lints.workspace"));
        assert!(!overlap("lints", "lints_extra"));
        assert!(!overlap("workspace.lints", "lints"));
    }
}
