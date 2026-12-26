//! What a package's `outputs` writes into the project's files, and where each value is defined.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gens_outputs::{
    FileError, Keys, NoFormat, Origin, Output, OutputFile, Package, PackageName, Policy,
    ProjectFile, Reach, Text,
};
use gens_project::{DECLARATION, FieldPath};
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::{FieldDef, FieldPathElem, Record};
use nickel_lang_core::ast::{Ast, Node};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::pretty::ident_quoted;

use crate::error::{Error, Result};
use crate::nickel::{self, Nickel};
use crate::project::Part;
use crate::scope::{Meaning, Scope};
use crate::sources;
use crate::units::{BadUnit, files_declared};

/// The field of a package that names the values it writes into which files.
pub(crate) const OUTPUTS: &str = "outputs";
pub(crate) const REQUIRES: &str = "requires";
/// The field of a package that names what it needs from other packages.
const INPUTS: &str = "inputs";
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
/// per output, a record of files, which `place` puts into the project's files. `parts` are those
/// `gens.ncl` takes as fields.
pub(crate) fn packages(
    nickel: &mut Nickel,
    record: NickelValue,
    parts: &BTreeMap<PackageName, Part>,
    place: &Placement,
    evaluation: Evaluation,
) -> Result<BTreeMap<PackageName, Package>> {
    let record = nickel.shallow(record)?;
    let record = without_routing(nickel, record)?;
    let mut packages = BTreeMap::new();
    let fields = package_fields(&record)?;
    let merged = Scope::of_packages(fields.iter().map(|(name, _)| name.as_str()));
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
            let taken = parts.contains_key(&PackageName::from(name.as_str()));
            let outside = if taken && !written_in_declaration(nickel, &package) {
                Scope::default()
            } else {
                merged.clone()
            };
            for binding in bindings(nickel, &name, &package, &outputs, evaluation, &outside)? {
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

/// The declaration with `inputs` and `outputs` left out of what each package holds, so that one
/// written whole into a file, `"rustfmt.toml" = rustfmt`, writes its data alone.
fn without_routing(nickel: &mut Nickel, declaration: NickelValue) -> Result<NickelValue> {
    let mut hidden = Vec::new();
    for (name, package) in package_fields(&declaration)? {
        let Ok(package) = nickel.shallow(package) else {
            continue;
        };
        let mut routing = nickel::fields(&package)
            .filter(|(name, field)| {
                [INPUTS, OUTPUTS].contains(name)
                    && field.value.is_some()
                    && !nickel::is_hidden(field)
            })
            .map(|(name, _)| name)
            .peekable();
        if routing.peek().is_some() {
            hidden.push((name, Nickel::hiding(routing)));
        }
    }
    if hidden.is_empty() {
        return Ok(declaration);
    }
    let hidden = nickel.record(
        hidden
            .iter()
            .map(|(name, routing)| (name.as_str(), routing.clone())),
    );
    let merged = nickel.merge(declaration, hidden);
    nickel.shallow(merged)
}

/// Whether a package's `outputs` is the project's own. In an entry's, what a part reads of the
/// packages around it is the entry's value, which nothing in `gens.ncl` changes once the part is
/// taken out.
fn written_in_declaration(nickel: &Nickel, package: &NickelValue) -> bool {
    let at = nickel::name_position(package, OUTPUTS).into_opt();
    at.is_some_and(|at| nickel.file(at).ends_with(DECLARATION))
}

/// One value an output writes: the file, the path inside it, and where the value is defined.
struct Binding {
    keys: Vec<String>,
    origin: String,
    reach: Reach,
}

/// The values a package's `outputs` writes, read from where `outputs` is defined: each file's
/// record literal down to the values in it, through `&`. A value written as a reference is defined
/// where the reference points, `rust.lints`, in the package or `outside`; any other value is
/// defined in `outputs` itself. A file the literals miss part of, as one an `if` or another
/// definition of `outputs` adds to, is one binding.
fn bindings(
    nickel: &mut Nickel,
    package: &str,
    record: &NickelValue,
    outputs: &NickelValue,
    evaluation: Evaluation,
    outside: &Scope,
) -> Result<Vec<Binding>> {
    let at = nickel::name_position(record, OUTPUTS);
    let found = nickel
        .parts(at, |parts, _| {
            let mut found = Vec::new();
            let mut walk = Walk {
                package,
                into: &mut found,
            };
            for part in parts {
                let in_package = part.def.path.len() == part.below.len() + 1;
                let scope = if in_package {
                    outside.inside_package(package, part.record)
                } else {
                    outside.clone()
                };
                walk.field(part.below, part.def, &scope, &mut Vec::new());
            }
            found
        })?
        .unwrap_or_default();
    let found = tabled(nickel, package, outputs, found);
    let at = FieldPath::top(package).child(OUTPUTS);
    match nickel.bounded(outputs.clone(), &at) {
        Ok(()) => {}
        Err(_) if evaluation == Evaluation::Partial => return Ok(Vec::new()),
        Err(endless) => return Err(endless),
    }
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

/// Reads where the values the `outputs` of `package` writes are defined, from its source.
struct Walk<'w> {
    package: &'w str,
    into: &'w mut Vec<Binding>,
}

impl Walk<'_> {
    /// The bindings of what a field is defined as, under the names in `path`.
    fn field(
        &mut self,
        path: &[FieldPathElem<'_>],
        def: &FieldDef<'_>,
        scope: &Scope,
        keys: &mut Vec<String>,
    ) {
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
        self.value(value, scope, keys);
        keys.truncate(depth);
    }

    /// The bindings of a value at `keys` in `outputs`: a reference is defined where it points; a
    /// value computed from exactly one package path is derived from that path; any other value
    /// is defined in `outputs` itself.
    fn value(&mut self, ast: &Ast<'_>, scope: &Scope, keys: &mut Vec<String>) {
        match &ast.node {
            Node::PrimOpApp {
                op: PrimOp::Merge(_),
                args,
            } => {
                for arg in *args {
                    if matches!(arg.node, Node::Record(_)) {
                        self.value(arg, scope, keys);
                    }
                }
            }
            Node::Let {
                bindings,
                body,
                rec,
            } => self.value(body, &scope.inside_let(bindings, *rec), keys),
            Node::Record(record) => self.record(record, scope, keys),
            _ if keys.is_empty() => {}
            _ => {
                let named = nickel::accessed(ast).and_then(|path| scope.meaning(&path));
                let meaning = named.unwrap_or_else(|| Meaning::ComputedFrom(scope.reads(ast)));
                let binding = self.binding(keys, meaning);
                self.into.push(binding);
            }
        }
    }

    fn record(&mut self, record: &Record<'_>, scope: &Scope, keys: &mut Vec<String>) {
        for include in record.includes {
            let name = include.ident.label();
            let meaning = scope
                .meaning(&FieldPath::top(name))
                .unwrap_or_else(|| Meaning::ComputedFrom(BTreeSet::new()));
            keys.push(name.to_owned());
            let binding = self.binding(keys, meaning);
            self.into.push(binding);
            keys.pop();
        }
        let inside = scope.inside_record(record);
        for def in record.field_defs {
            self.field(def.path, def, &inside, keys);
        }
    }

    fn binding(&self, keys: &[String], meaning: Meaning) -> Binding {
        let (origin, reach) = match meaning {
            Meaning::Field(path) => (path.to_string(), Reach::Direct),
            Meaning::ComputedFrom(read) => match read.first() {
                Some(path) if read.len() == 1 => (path.to_string(), Reach::Computed),
                _ => (defined_in(self.package, keys), Reach::Direct),
            },
        };
        Binding {
            keys: keys.to_vec(),
            origin,
            reach,
        }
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
                policy = Policy::Seed;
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
    let mut files = files_declared(&placed, policy, nickel.sources())?;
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

#[cfg(test)]
mod tests {
    use gens_outputs::OutputUnit;

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    /// What the package `p` of a `gens.ncl` writes, with the files left where they are.
    fn written(declaration: &str) -> TestResult<Vec<Output>> {
        let mut nickel = Nickel::default();
        let declaration = nickel.load_text(Path::new("/p/gens.ncl"), declaration.to_owned())?;
        let place = Placement {
            place: nickel.load_text(Path::new("/core/place.ncl"), "fun files => files".into())?,
            owned: BTreeSet::new(),
        };
        let taken = BTreeMap::new();
        let mut packages = packages(&mut nickel, declaration, &taken, &place, Evaluation::Whole)?;
        Ok(packages.remove("p").ok_or("no package p")?.outputs)
    }

    fn units(output: &Output) -> impl Iterator<Item = (String, &OutputUnit)> {
        let units = output.files.values().flat_map(|file| match file {
            OutputFile::Values(values) => values.units.iter().collect(),
            OutputFile::Whole(_) => Vec::new(),
        });
        units.map(|(site, unit)| (site.to_string(), unit))
    }

    #[test]
    fn a_value_computed_from_one_package_path_alone_comes_from_there() -> TestResult {
        let outputs = written(
            r#"let other = { v = 4 } in { p = {
                a | default = 1,
                b | default = 2,
                outputs."x.toml" = {
                    same = p.a, one = p.a + 1, both = p.a + p.b, own = 3, bound = other.v,
                },
            } }"#,
        )?;
        let mut origins: Vec<(String, String, Reach)> = outputs
            .iter()
            .flat_map(|output| units(output).map(move |(unit, _)| (unit, output)))
            .map(|(unit, output)| (unit, output.origin.to_string(), output.reach))
            .collect();
        origins.sort_by(|(one, ..), (other, ..)| one.cmp(other));
        let from = |unit: &str, origin: &str, reach| (unit.to_owned(), origin.to_owned(), reach);
        assert_eq!(
            origins,
            [
                from("both", r#"p.outputs."x.toml".both"#, Reach::Direct),
                from("bound", r#"p.outputs."x.toml".bound"#, Reach::Direct),
                from("one", "p.a", Reach::Computed),
                from("own", r#"p.outputs."x.toml".own"#, Reach::Direct),
                from("same", "p.a", Reach::Direct),
            ]
        );
        Ok(())
    }

    #[test]
    fn a_package_written_whole_leaves_out_its_inputs_and_outputs() -> TestResult {
        let whole: [(&str, &[&str]); 3] = [
            (
                r#"{ a = p.inputs.a, inputs = { a | default = 1 }, outputs."x.toml" = p }"#,
                &["a"],
            ),
            (
                r#"{ a = 1, outputs."x.toml" = p, nested = { inputs = 2, outputs = 3 } }"#,
                &["a", "nested.inputs", "nested.outputs"],
            ),
            (
                r#"{ a = 1, outputs | not_exported = { "x.toml" = p } }"#,
                &["a"],
            ),
        ];
        for (package, expected) in whole {
            let outputs = written(&format!("{{ p = {package} }}"))?;
            let written: Vec<String> = outputs
                .iter()
                .flat_map(units)
                .map(|(unit, _)| unit)
                .collect();
            assert_eq!(written, expected, "{package}");
            assert_eq!(outputs[0].origin.to_string(), "p");
        }
        Ok(())
    }

    #[test]
    fn a_package_closed_by_a_contract_is_written_whole() -> TestResult {
        let outputs = written(r#"{ p | { a, outputs } = { a = 1, outputs."x.toml" = p } }"#)?;
        assert_eq!(outputs.iter().flat_map(units).count(), 1);
        Ok(())
    }

    #[test]
    fn a_name_of_the_packages_own_is_its_field() -> TestResult {
        let outputs = written(
            r#"{
                mise.v | default = 1,
                p = {
                    v | default = 1,
                    mise = { w | default = 1 },
                    list | default = [1],
                    outputs =
                        let tools = mise in
                        let doubled = std.array.flat_map (fun v => [v, v]) list in
                        {
                            "x.toml" = { include v, all = mise, own = tools.w, again = v, list = doubled },
                            "y.toml" = { v = 2, w = v },
                        },
                },
            }"#,
        )?;
        let mut origins: Vec<(String, String)> = outputs
            .iter()
            .flat_map(|output| {
                units(output).map(move |(unit, _)| (unit, output.origin.to_string()))
            })
            .collect();
        origins.sort();
        origins.dedup();
        let expected = [
            ("again", "p.v"),
            ("all.w", "p.mise"),
            ("list", "p.list"),
            ("own", "p.mise.w"),
            ("v", r#"p.outputs."y.toml".v"#),
            ("v", "p.v"),
            ("w", r#"p.outputs."y.toml".w"#),
        ];
        assert_eq!(
            origins,
            expected.map(|(unit, origin)| (unit.to_owned(), origin.to_owned()))
        );
        Ok(())
    }

    #[test]
    fn the_values_of_one_table_in_a_keyed_list_are_one_output() -> TestResult {
        let outputs = written(
            r#"let Keyed = std.contract.custom (fun _ value => 'Ok ('Keyed { by = "id", tables = value })) in
            { p = {
                v | default = 1,
                outputs."x.toml" = { t | Keyed = { one = { v = p.v, w = p.v }, two = { v = p.v } } },
            } }"#,
        )?;
        let origins: Vec<String> = outputs
            .iter()
            .map(|output| output.origin.to_string())
            .collect();
        assert_eq!(
            origins,
            [r#"p.outputs."x.toml".t.one"#, r#"p.outputs."x.toml".t.two"#]
        );
        Ok(())
    }

    #[test]
    fn a_unit_lies_at_the_longest_path_inside_the_value_that_leads_to_it() -> TestResult {
        let outputs = written(
            r#"{ p = {
                t | default = { a = { a = 1 } },
                outputs."x.toml".x = p.t,
            } }"#,
        )?;
        let inner: Vec<(String, Option<String>)> = outputs
            .iter()
            .flat_map(units)
            .map(|(unit, declared)| (unit, declared.inner.as_ref().map(Keys::to_string)))
            .collect();
        assert_eq!(inner, [("x.a.a".to_owned(), Some("a.a".to_owned()))]);
        Ok(())
    }
}
