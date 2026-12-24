//! What a package's `outputs` writes into the project's files, and where each value is defined.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gens_outputs::{
    FileError, Keys, NoFormat, Origin, Output, OutputFile, Package, PackageName, ProjectFile,
    Reach, Text,
};
use gens_project::FieldPath;
use meros::Policy;
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::{FieldDef, FieldPathElem};
use nickel_lang_core::ast::{Ast, Node};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::pretty::ident_quoted;
use nickel_lang_core::traverse::{TraverseAlloc as _, TraverseControl};

use crate::error::{Error, Result};
use crate::nickel::{self, Nickel, source_text};
use crate::sources;
use crate::units::{BadUnit, files_declared};

/// The field of a package that names the values it writes into which files.
pub(crate) const OUTPUTS: &str = "outputs";
pub(crate) const REQUIRES: &str = "requires";
/// The field of `gens.ncl` that sets the layouts' options.
pub(crate) const LAYOUTS_FIELD: &str = "layouts";

/// An output of a package gens cannot write.
#[derive(Debug, thiserror::Error)]
pub enum BadOutput {
    /// A package's `outputs` has no value at a name in it.
    #[error("{package}: no output {key}")]
    Missing {
        /// The package.
        package: String,
        /// The output's name.
        key: String,
    },
    /// A file a layout owns is given a text.
    #[error("{package}: {file} has a layout, which places values into it; its output is a record")]
    Placed {
        /// The package.
        package: String,
        /// The file.
        file: String,
    },
    /// A file written by its values is marked executable.
    #[error(
        "{package}: {file} is marked gens.Executable, which marks only a file written whole as text"
    )]
    Executable {
        /// The package.
        package: String,
        /// The file.
        file: String,
    },
    /// An output is something else than a record of files.
    #[error("an output is a record of files")]
    NoFiles,
    /// A file is declared and given no values.
    #[error("{0}: no values")]
    NoValues(String),
    /// A file is given neither a record of values nor a text.
    #[error("{0}: expected a record of values, or text")]
    NoRecord(String),
    /// A name is no file of the project.
    #[error(transparent)]
    File(#[from] FileError),
    /// A file written by its values has no format gens writes.
    #[error(transparent)]
    Format(#[from] NoFormat),
    /// A value of a file has a form gens cannot write.
    #[error("{file}#{why}")]
    Unit {
        /// The file.
        file: ProjectFile,
        /// The value, and what is wrong with it.
        why: BadUnit,
    },
}

/// How outputs are placed into the project's files: `gens.place` given the core library's layouts,
/// with the options `gens.ncl` sets for them; and the files the layouts own.
pub(crate) struct Placement {
    place: NickelValue,
    owned: BTreeSet<String>,
}

pub(crate) fn placement(
    nickel: &mut Nickel,
    declaration: &NickelValue,
    core: &Path,
) -> Result<Placement> {
    let core = nickel.load_package(core)?;
    let core = nickel.shallow(core)?;
    let layouts = nickel::field(&core, LAYOUTS_FIELD).ok_or(Error::Core(LAYOUTS_FIELD))?;
    let declaration = nickel.shallow(declaration.clone())?;
    let layouts = match nickel::field(&declaration, LAYOUTS_FIELD) {
        Some(options) => nickel.merge(layouts, options),
        None => layouts,
    };
    let layouts = nickel.shallow(layouts)?;
    let owned = nickel::fields(&layouts)
        .map(|(file, _)| file.to_owned())
        .collect();
    let place = nickel::field(&core, "place").ok_or(Error::Core("place"))?;
    Ok(Placement {
        place: nickel.apply(place, [layouts]),
        owned,
    })
}

/// Whether a value that fails to evaluate fails the whole evaluation, or leaves out the output
/// binding it belongs to: the registries' entries alone lack the values a project must set.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Evaluation {
    Whole,
    Partial,
}

/// The packages a record holds. A package lists the packages it `requires` and its `outputs`:
/// per output, a record of files, which `place` puts into the project's files.
pub(crate) fn packages(
    nickel: &mut Nickel,
    record: NickelValue,
    place: &Placement,
    evaluation: Evaluation,
) -> Result<BTreeMap<PackageName, Package>> {
    let record = nickel.shallow(record)?;
    let mut packages = BTreeMap::new();
    let fields = package_fields(&record)?;
    let names: BTreeSet<String> = fields.iter().map(|(name, _)| name.clone()).collect();
    for (name, package) in fields {
        let package = nickel.shallow(package)?;
        let requires = match nickel::field(&package, REQUIRES) {
            Some(requires) => nickel.shallow(requires)?,
            None => nickel.record([]),
        };
        let requires = nickel::fields(&requires)
            .map(|(required, _)| required.into())
            .collect();
        let mut declared = Vec::new();
        if let Some(outputs) = nickel::field(&package, OUTPUTS) {
            for binding in bindings(nickel, &name, &package, &outputs, evaluation, &names)? {
                match declare(nickel, &name, &outputs, &binding, place) {
                    Ok(output) => declared.push(output),
                    Err(_) if evaluation == Evaluation::Partial => {}
                    Err(error) => return Err(error),
                }
            }
        }
        packages.insert(
            name.into(),
            Package {
                requires,
                outputs: declared,
            },
        );
    }
    Ok(packages)
}

/// One value an output writes: the file, the path inside it, and where the value is defined.
struct Binding {
    keys: Vec<String>,
    origin: String,
    reach: Reach,
}

/// The values a package's `outputs` writes, read from where `outputs` is defined: each file's
/// record literal down to the values in it, through `&`. A value written as a reference is defined
/// where the reference points, `rust.lints`; any other value is defined in `outputs` itself. A
/// file the literals miss part of, as one an `if` or another definition of `outputs` adds to, is
/// one binding.
fn bindings(
    nickel: &mut Nickel,
    package: &str,
    record: &NickelValue,
    outputs: &NickelValue,
    evaluation: Evaluation,
    packages: &BTreeSet<String>,
) -> Result<Vec<Binding>> {
    let at = nickel::name_position(record, OUTPUTS);
    let found = nickel
        .parts(at, |parts, text| {
            let mut found = Vec::new();
            let mut walk = Walk {
                text,
                package,
                packages,
                into: &mut found,
            };
            for part in parts {
                walk.field(part.below, part.def, &mut Vec::new());
            }
            found
        })?
        .unwrap_or_default();
    let found = tabled(nickel, package, outputs, found);
    let evaluated = match nickel.deep(outputs.clone()) {
        Ok(evaluated) => evaluated,
        Err(_) if evaluation == Evaluation::Partial => return Ok(found),
        Err(error) => return Err(error),
    };
    let mut bindings = Vec::new();
    for (file, field) in nickel::fields(&evaluated) {
        let path = vec![file.to_owned()];
        let mine: Vec<&Binding> = found
            .iter()
            .filter(|binding| binding.keys.first() == Some(&path[0]))
            .collect();
        let whole = field
            .value
            .as_ref()
            .is_some_and(|value| covered(value, &mut path.clone(), &mine));
        if whole {
            bindings.extend(mine.into_iter().map(|binding| Binding {
                keys: binding.keys.clone(),
                origin: binding.origin.clone(),
                reach: binding.reach,
            }));
        } else {
            bindings.push(Binding {
                origin: defined_in(package, &path),
                keys: path,
                reach: Reach::Direct,
            });
        }
    }
    Ok(bindings)
}

/// The bindings with those of the values in one table of a keyed list joined into the table's.
fn tabled(
    nickel: &mut Nickel,
    package: &str,
    outputs: &NickelValue,
    found: Vec<Binding>,
) -> Vec<Binding> {
    let mut tabled: Vec<Binding> = Vec::new();
    for binding in found {
        let Some(table) = table_of(nickel, outputs, &binding.keys) else {
            tabled.push(binding);
            continue;
        };
        if tabled.iter().any(|other| other.keys == table) {
            continue;
        }
        tabled.push(if table.len() == binding.keys.len() {
            binding
        } else {
            Binding {
                origin: defined_in(package, table),
                keys: table.to_vec(),
                reach: Reach::Direct,
            }
        });
    }
    tabled
}

/// The keys leading to the table of a keyed list that `keys` lead to or into.
fn table_of<'k>(
    nickel: &mut Nickel,
    outputs: &NickelValue,
    keys: &'k [String],
) -> Option<&'k [String]> {
    let mut value = outputs.clone();
    for (depth, key) in keys.iter().enumerate() {
        let (by, record) = nickel.opened(value).ok()?;
        if by.is_some() {
            return Some(&keys[..=depth]);
        }
        value = nickel::field(&record, key)?;
    }
    None
}

/// Whether bindings reach every value an evaluated value holds at a path.
fn covered(value: &NickelValue, path: &mut Vec<String>, bindings: &[&Binding]) -> bool {
    if bindings
        .iter()
        .any(|binding| path.starts_with(&binding.keys))
    {
        return true;
    }
    if let Some((_, tables)) = nickel::keyed(value) {
        let bound = |name: &str| {
            let table = [path.as_slice(), &[name.to_owned()]].concat();
            bindings.iter().any(|binding| binding.keys == table)
        };
        return tables.as_record().is_some() && nickel::fields(tables).all(|(name, _)| bound(name));
    }
    if value.as_record().is_none() {
        return false;
    }
    nickel::fields(value).all(|(key, field)| {
        field.value.as_ref().is_none_or(|value| {
            path.push(key.to_owned());
            let covered = covered(value, path, bindings);
            path.pop();
            covered
        })
    })
}

/// Reads where the values a package's `outputs` writes are defined, from its source: `text`,
/// in the package `package`, among the declared `packages`.
struct Walk<'w> {
    text: &'w str,
    package: &'w str,
    packages: &'w BTreeSet<String>,
    into: &'w mut Vec<Binding>,
}

impl Walk<'_> {
    /// The bindings of what a field is defined as, under the names in `path`.
    fn field(&mut self, path: &[FieldPathElem<'_>], def: &FieldDef<'_>, keys: &mut Vec<String>) {
        let names: Option<Vec<String>> = path
            .iter()
            .map(|element| match element {
                FieldPathElem::Ident(ident) => Some(ident.label().to_owned()),
                FieldPathElem::Expr(expr) => match &expr.node {
                    Node::String(name) => Some((*name).to_owned()),
                    _ => None,
                },
            })
            .collect();
        let (Some(value), Some(names)) = (&def.value, names) else {
            return;
        };
        let depth = keys.len();
        keys.extend(names);
        self.value(value, keys);
        keys.truncate(depth);
    }

    /// The bindings of a value at `keys` in `outputs`: a reference is defined where it points; a
    /// value computed from exactly one package path is derived from that path; any other value
    /// is defined in `outputs` itself.
    fn value(&mut self, ast: &Ast<'_>, keys: &mut Vec<String>) {
        match &ast.node {
            Node::PrimOpApp {
                op: PrimOp::Merge(_),
                args,
            } => {
                for arg in *args {
                    if matches!(arg.node, Node::Record(_)) {
                        self.value(arg, keys);
                    }
                }
            }
            Node::Record(record) if record.includes.is_empty() => {
                for def in record.field_defs {
                    self.field(def.path, def, keys);
                }
            }
            _ if keys.is_empty() => {}
            _ if is_reference(ast) => self.into.push(Binding {
                keys: keys.clone(),
                origin: source_text(ast, self.text)
                    .unwrap_or_else(|| defined_in(self.package, keys)),
                reach: Reach::Direct,
            }),
            _ => {
                let read = self.reads(ast);
                let binding = match read.iter().next() {
                    Some(path) if read.len() == 1 => Binding {
                        keys: keys.clone(),
                        origin: path.to_string(),
                        reach: Reach::Computed,
                    },
                    _ => Binding {
                        keys: keys.clone(),
                        origin: defined_in(self.package, keys),
                        reach: Reach::Direct,
                    },
                };
                self.into.push(binding);
            }
        }
    }

    /// The package paths an expression reads, as `github.rulesets`: each field access rooted at
    /// a declared package's name, whole.
    fn reads(&self, ast: &Ast<'_>) -> BTreeSet<FieldPath> {
        let mut read = BTreeSet::new();
        ast.traverse_ref(
            &mut |node: &Ast<'_>, (): &()| -> TraverseControl<(), ()> {
                match nickel::accessed(node) {
                    Some(path) if !path.is_top_level() && self.packages.contains(path.first()) => {
                        read.insert(path);
                        TraverseControl::SkipBranch
                    }
                    Some(_) => TraverseControl::SkipBranch,
                    None => TraverseControl::Continue,
                }
            },
            &(),
        );
        read
    }
}

/// A variable or a field of one, as `rust.lints`.
fn is_reference(ast: &Ast<'_>) -> bool {
    match &ast.node {
        Node::Var(_) => true,
        Node::PrimOpApp {
            op: PrimOp::RecordStatAccess(_),
            args: [record],
        } => is_reference(record),
        _ => false,
    }
}

/// The path of a value written in a package's `outputs`.
fn defined_in(package: &str, keys: &[String]) -> String {
    std::iter::once(package.to_owned())
        .chain(std::iter::once(OUTPUTS.to_owned()))
        .chain(keys.iter().map(|key| ident_quoted(Ident::new(key))))
        .collect::<Vec<_>>()
        .join(".")
}

/// What one binding declares, placed into the project's files, each unit with its path inside the
/// binding's value. Text for a file writes the file whole. A value marked `gens.Seed` is written
/// once, and so is everything inside it.
fn declare(
    nickel: &mut Nickel,
    package: &str,
    outputs: &NickelValue,
    binding: &Binding,
    place: &Placement,
) -> Result<Output> {
    let mut value = outputs.clone();
    let mut policy = Policy::Enforce;
    let mut executable = false;
    let mut steps = Vec::new();
    for key in &binding.keys {
        let (by, record) = nickel.opened(value)?;
        steps.push((by, key));
        for (_, field) in nickel::fields(&record).filter(|(name, _)| name == key) {
            if nickel::has_contract(field, "Seed") {
                policy = Policy::CreateOnly;
            }
            executable |= nickel::has_contract(field, "Executable");
        }
        value = nickel::field(&record, key).ok_or_else(|| BadOutput::Missing {
            package: package.to_owned(),
            key: key.clone(),
        })?;
    }
    let origin = Origin::new(package.into(), binding.origin.clone());
    let evaluated = nickel.deep(value.clone())?;
    if let ([file], Some(text)) = (binding.keys.as_slice(), evaluated.as_string()) {
        let sources = nickel.sources();
        let defined = sources.definition(sources.position(&evaluated));
        if place.owned.contains(file) {
            return Err(BadOutput::Placed {
                package: package.to_owned(),
                file: file.clone(),
            }
            .into());
        }
        let text = OutputFile::Whole(Text {
            body: text.as_str().to_owned(),
            policy,
            defined,
            executable,
        });
        return Ok(Output {
            origin,
            reach: binding.reach,
            files: BTreeMap::from([(ProjectFile::parse(file).map_err(BadOutput::File)?, text)]),
        });
    }
    if executable {
        return Err(BadOutput::Executable {
            package: package.to_owned(),
            file: binding.keys.first().cloned().unwrap_or_default(),
        }
        .into());
    }
    let inner = inner_paths(&evaluated, None);
    let nested = steps.into_iter().rev().fold(value, |value, (by, key)| {
        let record = nickel.record([(key.as_str(), value)]);
        match by {
            Some(by) => nickel.list(&by, record),
            None => record,
        }
    });
    let placed = nickel.apply(place.place.clone(), [nested]);
    let placed = nickel.deep(placed)?;
    let mut files = files_declared(&placed, &policy, nickel.sources())?;
    for (site, unit) in files.values_mut().flat_map(|values| &mut values.units) {
        let at = site.declared_at();
        unit.inner = inner
            .iter()
            .filter(|inner| at.as_slice().ends_with(inner.as_slice()))
            .max_by_key(|inner| inner.as_slice().len())
            .cloned();
    }
    Ok(Output {
        origin,
        reach: binding.reach,
        files: files
            .into_iter()
            .map(|(file, values)| (file, OutputFile::Values(values)))
            .collect(),
    })
}

/// The keys to every value inside an evaluated value's records.
fn inner_paths(value: &NickelValue, under: Option<&Keys>) -> Vec<Keys> {
    let record = nickel::keyed(value).map_or(value, |(_, tables)| tables);
    nickel::fields(record)
        .flat_map(|(key, field)| {
            let path = under.map_or_else(|| Keys::top(key), |under| under.child(key));
            let deeper = field
                .value
                .as_ref()
                .map_or_else(Vec::new, |value| inner_paths(value, Some(&path)));
            std::iter::once(path).chain(deeper)
        })
        .collect()
}

/// A record's fields and their values, unevaluated.
pub(crate) fn fields(record: &NickelValue) -> Result<Vec<(String, NickelValue)>> {
    nickel::fields(record)
        .map(|(name, field)| {
            let value = field
                .value_with_pending_contracts()
                .ok_or_else(|| Error::NoValue(name.to_owned()))?;
            Ok((name.to_owned(), value))
        })
        .collect()
}

/// The packages of an evaluated record: its fields but the manifest's, `layouts` and hidden ones.
pub(crate) fn package_fields(record: &NickelValue) -> Result<Vec<(String, NickelValue)>> {
    if record.as_record().is_none() {
        return Err(Error::NoPackages);
    }
    nickel::fields(record)
        .filter(|(name, field)| {
            !sources::FIELDS.contains(name) && *name != LAYOUTS_FIELD && !nickel::is_hidden(field)
        })
        .map(|(name, field)| {
            let package = field
                .value_with_pending_contracts()
                .ok_or_else(|| Error::NoPackage(name.to_owned()))?;
            Ok((name.to_owned(), package))
        })
        .collect()
}
