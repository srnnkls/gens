//! `gens init`: writes a project's `gens.ncl`, declaring a registry and merging packages from it,
//! or appends more packages to the `gens.ncl` the project holds. A registry `gens.ncl` declares
//! is found only through `let` bodies and `&`, so appending `& loqui.python` to such a file merges
//! it at the top level.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use gens_registries::{Commit, GitUrl, Registry, RegistryName};
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, Import, Node};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::position::TermPos;
use nickel_lang_core::pretty::{enum_tag_quoted, ident_quoted};
use serde::Serialize;

use crate::Result;
use crate::ask::Prompts;
use crate::data;
use crate::fetch;
use crate::nickel::{self, Nickel};
use crate::registry;
use crate::sources;
use crate::sync::Change;
use crate::unit::{ProjectFile, UnitPath, UnitSite};

/// A value a registry exports, merged into the project as `loqui.rust`; a bare `rust` names one
/// of the registry `gens init` declares.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Entry(Vec<String>);

impl Entry {
    /// The entry `key` of the registry `registry`.
    pub(crate) fn of(registry: &str, key: &str) -> Self {
        Self(vec![registry.to_owned(), key.to_owned()])
    }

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

/// A new project's `gens.ncl`: the oldest gens it allows, this one, and its registry.
#[derive(Serialize)]
struct Project<'a> {
    gens: &'a str,
    registries: BTreeMap<&'a str, &'a Declared>,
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
            GitUrl::expand(url, &fetch::forges())?;
        }
        if let Some(rev) = &self.rev {
            rev.parse::<Commit>()?;
        }
        let text = self.record(NAME)?;
        let mut declared =
            Nickel::new([]).parse_text(Path::new("gens init"), text, sources::declared)?;
        Ok(declared.remove(NAME).ok_or("no registry declared")?)
    }
}

/// What a `gens.ncl` declares and merges at its top level.
struct Top {
    declared: BTreeMap<RegistryName, Registry>,
    /// The names bound to a registry, as `let loqui = import loqui in`.
    imported: BTreeSet<String>,
    merged: BTreeSet<Entry>,
}

fn top(nickel: &mut Nickel, path: &Path, text: String) -> Result<Top> {
    nickel.parse_text(path, text, |ast| {
        let mut imported = BTreeSet::new();
        imports(ast, &mut imported);
        Ok(Top {
            declared: sources::project(ast)?,
            imported,
            merged: merged(ast),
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
pub(crate) fn merged(ast: &Ast<'_>) -> BTreeSet<Entry> {
    let mut merged = BTreeSet::new();
    operands(ast, &mut merged);
    merged
}

fn operands(ast: &Ast<'_>, into: &mut BTreeSet<Entry>) {
    match &ast.node {
        Node::Let { body, .. } => operands(body, into),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().for_each(|arg| operands(arg, into)),
        _ => {
            if let Some(names) = nickel::accessed(ast) {
                into.insert(Entry(names));
            }
        }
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
        let project = Project {
            gens: env!("CARGO_PKG_VERSION"),
            registries: BTreeMap::from([(name, registry)]),
        };
        let text = format!(
            "let {name} = import {name} in\n{}\n{}\n",
            data::print(&project)?,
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

impl Kept {
    /// The unit kept, or the file written whole.
    pub(crate) fn address(&self) -> (ProjectFile, Option<UnitPath>) {
        (self.file.clone(), self.unit.clone())
    }
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let Some(unit) = &self.unit {
            write!(f, "#{unit}")?;
        }
        write!(f, ": kept in gens.ncl as {}", self.at)
    }
}

/// The values gens did not write that `gens.ncl` can keep, as a record overriding each where its
/// package defines it.
pub(crate) fn keep<'a>(
    root: &Path,
    changes: impl IntoIterator<Item = &'a Change>,
) -> Result<(Vec<Kept>, Option<String>)> {
    let mut nickel = Nickel::new([]);
    let mut kept = Vec::new();
    let mut overrides = BTreeMap::new();
    for (file, unit, lineage) in changes.into_iter().filter_map(Change::keepable) {
        let origin = lineage.origin.to_string();
        let at = nickel
            .parse_text(Path::new("lineage"), origin, |ast| {
                Ok(nickel::accessed(ast))
            })
            .ok()
            .flatten();
        let Some(at) = at else { continue };
        let value = match unit {
            None => Term::Data(serde_json::Value::String(fs::read_to_string(
                file.under(root),
            )?)),
            Some(unit) => {
                let UnitPath::Declared(site) = unit else {
                    continue;
                };
                let data = nickel
                    .data_at(&file.under(root), site.keys().as_slice())?
                    .ok_or_else(|| format!("{file}#{unit}: no value"))?;
                Term::Data(match site {
                    UnitSite::Value(_) => data,
                    UnitSite::Listed(listed) => listed
                        .among(data)
                        .ok_or_else(|| format!("{file}#{unit}: no table"))?,
                })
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
        .then(|| Term::Record(overrides).nickel())
        .transpose()?;
    Ok((kept, record))
}

/// Places a value at a path of nested records, unless the path crosses one already placed.
fn insert(into: &mut BTreeMap<String, Term>, path: &[String], value: Term) -> bool {
    let Some((last, parents)) = path.split_last() else {
        return false;
    };
    let mut record = into;
    for name in parents {
        let entry = record
            .entry(name.clone())
            .or_insert_with(|| Term::Record(BTreeMap::new()));
        let Term::Record(inner) = entry else {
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

/// The path and value `--set` gives: `PATH:=TERM` a Nickel term, `PATH=VALUE` a string as
/// written, or the one the environment variable `@env:NAME` names.
pub(crate) fn set_value(path: String, value: String) -> Result<(String, Term)> {
    if let Some(path) = path.strip_suffix(':') {
        Nickel::new([])
            .parse_text(Path::new("--set"), value.clone(), |_| Ok(()))
            .map_err(|error| format!("--set {path}: {error}"))?;
        return Ok((path.to_owned(), Term::Source(value)));
    }
    let value = match value.strip_prefix("@env:") {
        Some(name) => std::env::var(name)
            .map_err(|_| format!("--set {path}=@env:{name}: {name} is not set"))?,
        None => value,
    };
    Ok((path, Term::Data(serde_json::Value::String(value))))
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
pub(crate) fn with_sets(base: &str, sets: &[(String, Term)]) -> Result<String> {
    Ok(format!("{}\n& {}\n", base.trim_end(), assign(sets)?))
}

/// A record setting each path to its value.
pub(crate) fn assign(sets: &[(String, Term)]) -> Result<String> {
    let mut record = BTreeMap::new();
    for (path, value) in sets {
        let Entry(names) = path.parse()?;
        if !insert(&mut record, &names, value.clone()) {
            return Err(format!("--set {path}: set twice, or inside another value set").into());
        }
    }
    Term::Record(record).nickel()
}

/// A value `gens init` writes into `gens.ncl`, as Nickel: plain data, a record, array or enum
/// variant of values, or a term as `--set` gives it.
#[derive(Debug, Clone)]
pub(crate) enum Term {
    Data(serde_json::Value),
    Record(BTreeMap<String, Term>),
    Array(Vec<Term>),
    Variant(String, Option<Box<Term>>),
    Source(String),
}

impl Term {
    /// A completely evaluated value.
    pub(crate) fn evaluated(value: &NickelValue) -> Result<Self> {
        if let Some(variant) = value.as_enum_variant() {
            let data = variant.arg.as_ref().map(Self::evaluated).transpose()?;
            return Ok(Self::Variant(
                variant.tag.label().to_owned(),
                data.map(Box::new),
            ));
        }
        if value.as_record().is_some() {
            return nickel::fields(value)
                .filter_map(|(name, field)| Some((name, field.value.as_ref()?)))
                .map(|(name, value)| Ok((name.to_owned(), Self::evaluated(value)?)))
                .collect::<Result<_>>()
                .map(Self::Record);
        }
        if let Some(array) = value.as_array() {
            return array
                .into_opt()
                .into_iter()
                .flat_map(|array| array.array.iter())
                .map(Self::evaluated)
                .collect::<Result<_>>()
                .map(Self::Array);
        }
        Ok(Self::Data(serde_json::to_value(value)?))
    }

    /// The term as `gens.ncl` holds it, a record or array over indented lines.
    pub(crate) fn nickel(&self) -> Result<String> {
        let mut out = String::new();
        self.write(&mut out, Some(0))?;
        Ok(out)
    }

    /// Writes the term over indented lines at `depth`, or on one line without one.
    fn write(&self, out: &mut String, depth: Option<usize>) -> Result<()> {
        let line = |out: &mut String, depth: usize| {
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
        };
        let (open, close, items): (char, char, Vec<(Option<&str>, &Self)>) = match self {
            Self::Data(data) => {
                let indent = format!("\n{}", "  ".repeat(depth.unwrap_or(0)));
                out.push_str(&data::print(data)?.replace('\n', &indent));
                return Ok(());
            }
            Self::Source(source) => {
                out.push_str(source);
                return Ok(());
            }
            Self::Variant(tag, data) => {
                out.push('\'');
                out.push_str(&enum_tag_quoted(Ident::new(tag)));
                if let Some(data) = data {
                    let atom = matches!(
                        **data,
                        Self::Record(_) | Self::Array(_) | Self::Data(serde_json::Value::String(_))
                    );
                    out.push_str(if atom { " " } else { " (" });
                    data.write(out, depth)?;
                    if !atom {
                        out.push(')');
                    }
                }
                return Ok(());
            }
            Self::Record(fields) => (
                '{',
                '}',
                fields
                    .iter()
                    .map(|(name, value)| (Some(name.as_str()), value))
                    .collect(),
            ),
            Self::Array(elements) => (
                '[',
                ']',
                elements.iter().map(|value| (None, value)).collect(),
            ),
        };
        out.push(open);
        if items.is_empty() {
            out.push(close);
            return Ok(());
        }
        for (index, (name, value)) in items.iter().enumerate() {
            match depth {
                Some(depth) => line(out, depth + 1),
                None => out.push_str(if index == 0 { " " } else { ", " }),
            }
            if let Some(name) = name {
                out.push_str(&ident_quoted(Ident::new(name)));
                out.push_str(" = ");
            }
            value.write(out, depth.map(|depth| depth + 1))?;
            if depth.is_some() {
                out.push(',');
            }
        }
        match depth {
            Some(depth) => line(out, depth),
            None => out.push(' '),
        }
        out.push(close);
        Ok(())
    }
}

impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        self.write(&mut out, None).map_err(|_| fmt::Error)?;
        f.write_str(&out)
    }
}

/// A value `gens init` filled, from its default or an answer.
#[derive(Debug)]
pub(crate) struct Captured {
    pub(crate) path: String,
    pub(crate) value: Term,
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

/// The values `gens init` fills, warning of each optional one it leaves out.
pub(crate) fn capture(root: &Path, prompts: Option<&mut dyn Prompts>) -> Result<Vec<Captured>> {
    let asked = prompts.is_some();
    let captures = registry::captured(root, prompts)?;
    for left in &captures.left {
        eprintln!("warning: {left}");
    }
    Ok(captures
        .filled
        .into_iter()
        .map(|(unset, value)| Captured {
            from: match unset.from() {
                Some(from) if !asked => from.to_owned(),
                _ => "your answer".to_owned(),
            },
            path: unset.path,
            value,
        })
        .collect())
}
