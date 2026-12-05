//! `gens init`: writes a project's `gens.ncl`, declaring a registry and merging packages from it,
//! or appends more packages to the `gens.ncl` the project holds. A registry `gens.ncl` declares
//! is found only through `let` bodies and `&`, so appending `& loqui.python` to such a file merges
//! it at the top level.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, Import, Node};
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::position::TermPos;
use nickel_lang_core::pretty::ident_quoted;
use serde::Serialize;

use crate::Result;
use crate::data;
use crate::nickel::Nickel;
use crate::registry;
use crate::sources::{self, Registry};
use crate::sync::Change;
use crate::unit::{ProjectFile, UnitPath};

/// A value a registry exports, merged into the project as `loqui.rust`; a bare `rust` names one
/// of the registry `gens init` declares.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Entry(Vec<String>);

impl Entry {
    fn registry(&self) -> &str {
        &self.0[0]
    }

    /// The entry, a bare one as one of the named registry's.
    pub(crate) fn within(mut self, registry: Option<&str>) -> Result<Self> {
        if self.0.len() > 1 {
            return Ok(self);
        }
        let registry = registry.ok_or_else(|| {
            format!(
                "{self}: name its registry, as `loqui.{self}`, or declare one with --git or --path"
            )
        })?;
        self.0.insert(0, registry.to_owned());
        Ok(self)
    }
}

impl FromStr for Entry {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        let names: Vec<String> = text.split('.').map(str::to_owned).collect();
        if names.iter().any(String::is_empty) {
            return Err(format!(
                "expected PACKAGE or REGISTRY.PACKAGE, got `{text}`"
            ));
        }
        Ok(Self(names))
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<String> = self
            .0
            .iter()
            .map(|name| ident_quoted(Ident::new(name)))
            .collect();
        f.write_str(&names.join("."))
    }
}

/// A registry name `import` takes as written.
pub(crate) fn identifier(name: &str) -> Result<()> {
    if ident_quoted(Ident::new(name)) == name {
        Ok(())
    } else {
        Err(format!("`{name}` is no registry name: `import {name}` needs an identifier").into())
    }
}

/// A registry declaration, as `gens.ncl` holds it under `registries`.
#[derive(Debug, Default, Serialize)]
pub(crate) struct Declared {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) git: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rev: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) dir: Option<String>,
}

impl Declared {
    /// `{ registries = { <name> = … } }`.
    fn record(&self, name: &str) -> Result<String> {
        Ok(data::print(&BTreeMap::from([(
            sources::FIELD,
            BTreeMap::from([(name, self)]),
        )]))?)
    }

    /// The registry as gens reads it from `gens.ncl`.
    pub(crate) fn registry(&self) -> Result<Registry> {
        const NAME: &str = "registry";
        if let Some(url) = &self.git {
            sources::expand(url)?;
        }
        let text = self.record(NAME)?;
        let mut declared =
            Nickel::new([]).parse_text(Path::new("gens init"), text, sources::declared)?;
        Ok(declared.remove(NAME).ok_or("no registry declared")?)
    }
}

/// What a `gens.ncl` declares and merges at its top level.
struct Top {
    declared: BTreeMap<String, Registry>,
    /// The names bound to a registry, as `let loqui = import loqui in`.
    imported: BTreeSet<String>,
    merged: BTreeSet<Entry>,
}

fn top(nickel: &mut Nickel, path: &Path, text: String) -> Result<Top> {
    nickel.parse_text(path, text, |ast| {
        let mut imported = BTreeSet::new();
        imports(ast, &mut imported);
        let mut merged = BTreeSet::new();
        operands(ast, &mut merged);
        Ok(Top {
            declared: sources::project(ast)?,
            imported,
            merged,
        })
    })
}

fn imports(ast: &Ast<'_>, into: &mut BTreeSet<String>) {
    if let Node::Let { bindings, body, .. } = &ast.node {
        for binding in *bindings {
            if let Node::Import(Import::Package { id }) = &binding.value.node
                && binding
                    .pattern
                    .try_as_any()
                    .is_some_and(|name| name.ident() == *id)
            {
                into.insert(id.label().to_owned());
            }
        }
        imports(body, into);
    }
}

/// The values a file's top level merges by name, through `let` bodies and both sides of `&`.
fn operands(ast: &Ast<'_>, into: &mut BTreeSet<Entry>) {
    match &ast.node {
        Node::Let { body, .. } => operands(body, into),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().for_each(|arg| operands(arg, into)),
        _ => {
            if let Some(names) = accessed(ast) {
                into.insert(Entry(names));
            }
        }
    }
}

/// `loqui.rust` as its names.
fn accessed(ast: &Ast<'_>) -> Option<Vec<String>> {
    match &ast.node {
        Node::Var(name) => Some(vec![name.label().to_owned()]),
        Node::PrimOpApp {
            op: PrimOp::RecordStatAccess(field),
            args: [record],
        } => {
            let mut names = accessed(record)?;
            names.push(field.label().to_owned());
            Some(names)
        }
        _ => None,
    }
}

/// What `gens.ncl` reads once it merges `entries`, from the text it holds, if any; nothing when
/// it already merges them all.
pub(crate) fn declaration(
    path: &Path,
    held: Option<&str>,
    registry: Option<(&str, &Declared)>,
    entries: &[Entry],
) -> Result<Option<String>> {
    let mut nickel = Nickel::new([]);
    let Some(held) = held else {
        let (name, registry) = registry.ok_or(
            "the project holds no gens.ncl yet; declare its registry with --git or --path",
        )?;
        if let Some(entry) = entries.iter().find(|entry| entry.registry() != name) {
            return Err(format!(
                "{entry}: gens.ncl would declare no registry {}",
                entry.registry()
            )
            .into());
        }
        let text = format!(
            "let {name} = import {name} in\n{}\n{}\n",
            registry.record(name)?,
            merges(entries.iter())
        );
        top(&mut nickel, path, text.clone())?;
        return Ok(Some(text));
    };
    let before = top(&mut nickel, path, held.to_owned())?;
    if let Some((name, registry)) = registry {
        match before.declared.get(name) {
            None => {
                return Err(format!(
                    "gens.ncl declares no registry {name}; declare it there, or init without \
                     --git and --path"
                )
                .into());
            }
            Some(declared) if *declared != registry.registry()? => {
                return Err(format!(
                    "gens.ncl declares registry {name} differently; change it there"
                )
                .into());
            }
            Some(_) => {}
        }
    }
    if let Some(entry) = entries.iter().find(|entry| {
        !(before.declared.contains_key(entry.registry())
            && before.imported.contains(entry.registry()))
    }) {
        let name = entry.registry();
        return Err(format!(
            "{entry}: gens.ncl imports no registry {name}; declare it under `registries` and \
             bind it with `let {name} = import {name} in`"
        )
        .into());
    }
    let mut missing: Vec<&Entry> = Vec::new();
    for entry in entries {
        if !before.merged.contains(entry) && !missing.contains(&entry) {
            missing.push(entry);
        }
    }
    if missing.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "{}\n{}\n",
        held.trim_end(),
        merges(missing.iter().copied())
    )))
}

fn merges<'a>(entries: impl Iterator<Item = &'a Entry>) -> String {
    entries
        .map(|entry| format!("& {entry}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A value the project held where a package declares another, kept as an override in `gens.ncl`.
pub(crate) struct Kept {
    file: ProjectFile,
    unit: Option<UnitPath>,
    at: Entry,
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let Some(unit) = &self.unit {
            write!(f, "#{}", unit.as_str())?;
        }
        write!(f, ": kept in gens.ncl as {}", self.at)
    }
}

/// The values set outside gens, as a record overriding each where its package defines it.
pub(crate) fn keep<'a>(
    root: &Path,
    changes: impl IntoIterator<Item = &'a Change>,
) -> Result<(Vec<Kept>, Option<String>)> {
    let mut nickel = Nickel::new([]);
    let mut kept = Vec::new();
    let mut overrides = serde_json::Map::new();
    for (file, unit, lineage) in changes.into_iter().filter_map(Change::foreign) {
        let origin = lineage.origin.to_string();
        let at = nickel
            .parse_text(Path::new("lineage"), origin, |ast| Ok(accessed(ast)))
            .ok()
            .flatten()
            .filter(|names| names.get(1).is_none_or(|name| name != "outputs"));
        let Some(at) = at else { continue };
        let value = match unit {
            None => serde_json::Value::String(fs::read_to_string(file.under(root))?),
            Some(unit) => {
                let Some(keys) = unit.keys() else {
                    continue;
                };
                nickel
                    .data_at(&file.under(root), &keys)?
                    .ok_or_else(|| format!("{file}#{}: no value", unit.as_str()))?
            }
        };
        if insert(&mut overrides, &at, value) {
            kept.push(Kept {
                file: file.clone(),
                unit: unit.cloned(),
                at: Entry(at),
            });
        }
    }
    let record = (!overrides.is_empty())
        .then(|| data::print(&overrides))
        .transpose()?;
    Ok((kept, record))
}

/// Places a value at a path of nested records, unless the path crosses one already placed.
fn insert(
    into: &mut serde_json::Map<String, serde_json::Value>,
    path: &[String],
    value: serde_json::Value,
) -> bool {
    let Some((last, parents)) = path.split_last() else {
        return false;
    };
    let mut record = into;
    for name in parents {
        let entry = record
            .entry(name.clone())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        let serde_json::Value::Object(inner) = entry else {
            return false;
        };
        record = inner;
    }
    if record.contains_key(last) {
        return false;
    }
    record.insert(last.clone(), value);
    true
}

/// The string `--set` gives a path: as written, or the environment variable `@env:NAME` names.
pub(crate) fn set_value(path: &str, value: String) -> Result<serde_json::Value> {
    let value = match value.strip_prefix("@env:") {
        Some(name) => std::env::var(name)
            .map_err(|_| format!("--set {path}=@env:{name}: {name} is not set"))?,
        None => value,
    };
    Ok(serde_json::Value::String(value))
}

/// A declaration's text without the fields setting `paths`, so `gens init` fills them again.
pub(crate) fn without(path: &Path, text: &str, paths: &[String]) -> Result<String> {
    let mut nickel = Nickel::new([]);
    let mut spans = Vec::new();
    for refreshed in paths {
        let Entry(names) = refreshed.parse()?;
        let mut found = Vec::new();
        nickel.parse_text(path, text.to_owned(), |ast| {
            setting(ast, &names, &mut found);
            Ok(())
        })?;
        if found.is_empty() {
            return Err(format!("--refresh {refreshed}: gens.ncl sets no {refreshed}").into());
        }
        spans.extend(found);
    }
    spans.sort_unstable_by(|left: &(usize, usize), right| right.cmp(left));
    let mut text = text.to_owned();
    for (start, end) in spans {
        let rest = &text[end..];
        let end = end + rest.len() - rest.trim_start_matches([',', ' ']).len();
        let end = end + usize::from(text[end..].starts_with('\n'));
        text.replace_range(start..end, "");
    }
    Ok(text)
}

/// The spans of the field definitions setting a path, through `let` bodies, `&` and records.
fn setting(ast: &Ast<'_>, path: &[String], into: &mut Vec<(usize, usize)>) {
    match &ast.node {
        Node::Let { body, .. } => setting(body, path, into),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().for_each(|arg| setting(arg, path, into)),
        Node::Record(record) => {
            for def in record.field_defs {
                let names: Option<Vec<&str>> = def
                    .path
                    .iter()
                    .map(|element| match element {
                        FieldPathElem::Ident(ident) => Some(ident.label()),
                        FieldPathElem::Expr(expr) => match &expr.node {
                            Node::String(name) => Some(*name),
                            _ => None,
                        },
                    })
                    .collect();
                let Some(names) = names else { continue };
                if names.len() > path.len()
                    || !names.iter().zip(path).all(|(name, key)| name == key)
                {
                    continue;
                }
                if names.len() == path.len() {
                    if let TermPos::Original(span) | TermPos::Inherited(span) = def.pos {
                        into.push((span.start.to_usize(), span.end.to_usize()));
                    }
                } else if let Some(value) = &def.value {
                    setting(value, &path[names.len()..], into);
                }
            }
        }
        _ => {}
    }
}

/// A declaration's text with a record setting each path to its value merged after it.
pub(crate) fn with_sets(base: &str, sets: &[(String, serde_json::Value)]) -> Result<String> {
    Ok(format!("{}\n& {}\n", base.trim_end(), assign(sets)?))
}

/// A record setting each path to its value.
pub(crate) fn assign(sets: &[(String, serde_json::Value)]) -> Result<String> {
    let mut record = serde_json::Map::new();
    for (path, value) in sets {
        let Entry(names) = path.parse()?;
        if !insert(&mut record, &names, value.clone()) {
            return Err(format!("--set {path}: set twice, or inside another value set").into());
        }
    }
    Ok(data::print(&record)?)
}

/// A value marked `gens.Init` that `gens init` filled from its default.
#[derive(Debug)]
pub(crate) struct Captured {
    pub(crate) path: String,
    pub(crate) value: serde_json::Value,
    from: String,
}

impl fmt::Display for Captured {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} = {}: set in gens.ncl from {}",
            self.path, self.value, self.from
        )
    }
}

/// The values marked `gens.Init` that `gens.ncl` leaves out, evaluated with the host.
pub(crate) fn capture(root: &Path) -> Result<Vec<Captured>> {
    Ok(registry::captured(root)?
        .into_iter()
        .map(|(unset, value)| Captured {
            from: unset.from().unwrap_or_default().to_owned(),
            path: unset.path,
            value,
        })
        .collect())
}
