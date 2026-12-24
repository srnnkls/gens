//! Evaluates the project's `gens.ncl` with Nickel and reads what each package output declares.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gens_outputs::{
    Claims, Container, DataFormat, Declaration, Definition, Holds, Keys, Origin, Output,
    OutputFile, OutputUnit, OutputValues, PackageName, Places, ProjectFile, Provenance, Provider,
    Reach, Refusal, Text, UnitSite,
};
use gens_project::{
    Asking, Captured, Entry, FILES, Failure, FieldPath, Filled, FromHost, GLOB, Giver, Lookups,
    PATHS, Step, settable,
};
use gens_registries::{CORE, Dir, Graph, MIN_VERSION, MinVersion, Pins, Registry, RegistryName};
use meros::{Comment, Declared, Policy, Slot, Value, Within};
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::{FieldDef, FieldPathElem};
use nickel_lang_core::ast::{Ast, Node};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::position::TermPos;
use nickel_lang_core::pretty::{enum_tag_quoted, ident_quoted};
use nickel_lang_core::term::record::Field;
use nickel_lang_core::traverse::{TraverseAlloc as _, TraverseControl};

use crate::Result;
use crate::answers::{self, Known};
use crate::cache;
use crate::defaults;
use crate::files;
use crate::graph;
use crate::host::{self, Access};
use crate::nickel::{self, Line, Nickel, Sources};
use crate::project;
use crate::sources::{self, MANIFEST};
use crate::unread;

pub(crate) const DECLARATION: &str = "gens.ncl";
/// The field of a package that names the values it writes into which files.
pub(crate) const OUTPUTS: &str = "outputs";
pub(crate) const REQUIRES: &str = "requires";
/// The field of `gens.ncl` that sets the layouts' options.
pub(crate) const LAYOUTS_FIELD: &str = "layouts";
/// The marker of a value `gens init` fills from its default.
const INIT: &str = "Init";

/// What the package outputs declare, combined, with every seeded unit the project changed kept
/// in sync and the directories their values are written in. `overrides` replaces declared
/// registries with local directories; `pins` says which pins fetching the git registries may
/// move; `drafts` stands in for the text of the Nickel files an editor holds.
pub(crate) fn declaration(
    root: &Path,
    overrides: &BTreeMap<RegistryName, Dir>,
    pins: Pins,
    drafts: &Drafts,
) -> Result<Declaration> {
    let Loaded {
        mut nickel,
        graph,
        declaration,
        read,
    } = load(root, overrides, pins, Access::Denied, drafts)?;
    if let Some(unread) = unread::refusal(&mut nickel, root, &declaration, &read)?
        && !named_by_another(root)
    {
        return Err(unread);
    }
    let (absent, unset): (Vec<Unset>, Vec<Unset>) = unset(&mut nickel, declaration.clone())?
        .into_iter()
        .partition(Unset::may_stay_absent);
    if !unset.is_empty() {
        let lines: Vec<String> = unset.iter().map(Unset::to_string).collect();
        return Err(format!("gens.ncl leaves values to set:\n  {}", lines.join("\n  ")).into());
    }
    let absent: Vec<&Unset> = absent.iter().collect();
    let declaration = without(&mut nickel, root, "absent.ncl", declaration, &absent)?;
    let place = placement(&mut nickel, &declaration, graph::path(graph.core()))?;
    let declared = packages(&mut nickel, declaration.clone(), &place, Evaluation::Whole)?;
    for (name, package) in &declared {
        if let Some(required) = package
            .requires
            .iter()
            .find(|required| !declared.contains_key(*required))
        {
            return Err(
                format!("{name} requires {required}, which gens.ncl does not merge").into(),
            );
        }
    }
    let registries: BTreeMap<RegistryName, PathBuf> = graph
        .iter()
        .filter(|(key, _)| graph.declares(key))
        .map(|(key, found)| (key.as_str().into(), graph::path(&found.dir).to_owned()))
        .collect();
    let merged = merged(root, drafts)?;
    let (proposed, providers) = proposals(&mut nickel, &registries, &merged, &declaration)?;
    let provided: Vec<&Unset> = absent
        .iter()
        .copied()
        .filter(|unset| providers.contains_key(unset.path.first()))
        .collect();
    let proposed = without(&mut nickel, root, "proposed.ncl", proposed, &provided)?;
    let proposed: Vec<Output> = packages(&mut nickel, proposed, &place, Evaluation::Partial)?
        .into_values()
        .flat_map(|package| package.outputs)
        .collect();
    let generated = project_dir(root)?;
    let mut dirs: BTreeMap<String, PathBuf> = graph
        .iter()
        .map(|(key, found)| (key.to_string(), graph::path(&found.dir).to_owned()))
        .collect();
    if let Some(core) = dirs.remove(CORE) {
        dirs.insert("core".to_owned(), core);
    }
    for name in [FILES, GLOB, PATHS, host::HOST, MIN_VERSION] {
        dirs.insert(name.to_owned(), generated.join(name));
    }
    let places = Places {
        root: root.to_owned(),
        dirs,
    };
    let claims: Vec<Claims> = declared
        .into_values()
        .flat_map(|package| package.outputs)
        .map(|output| {
            let registry = providers
                .get(output.origin.package())
                .map(|registry| Provenance {
                    registry: registry.clone(),
                    commit: graph
                        .get(registry.as_str())
                        .and_then(|found| found.commit.clone()),
                });
            output.claims(registry.as_ref().map(|registry| Provider {
                registry,
                proposed: &proposed,
                places: &places,
            }))
        })
        .collect();
    Ok(Declaration::combine(claims, places)?)
}

/// Whether a Nickel file of the project may import `gens.ncl`, as a package of a registry that
/// merges none of its own does.
fn named_by_another(root: &Path) -> bool {
    gens_files::nickel_names(root, DECLARATION).unwrap_or(true)
}

/// The unsaved text of files an editor holds, by path.
pub(crate) type Drafts = BTreeMap<PathBuf, String>;

/// A Nickel context resolving the project's imports as gens does, with what it was given: the
/// registries and their indexes, the package map, and the packages serving the project's files
/// and the host.
pub(crate) struct Imports {
    pub(crate) nickel: Nickel,
    pub(crate) graph: Graph,
    /// The directory each name finds from the files gens loads.
    pub(crate) top_level: BTreeMap<String, PathBuf>,
    /// The directory each name finds from a package's files, by the package's directory.
    pub(crate) packages: graph::Packages,
    pub(crate) generated: Vec<Generated>,
    /// The project's files the generated packages hold.
    pub(crate) read: BTreeSet<String>,
}

/// A package gens writes for the project: `files`, `glob`, `paths` or `host`, imported by the
/// core.
pub(crate) struct Generated {
    pub(crate) name: &'static str,
    pub(crate) dir: PathBuf,
    pub(crate) text: String,
}

/// Sets up the imports of the project's `gens.ncl`, with the Nickel files `drafts` holds read
/// from their unsaved text.
pub(crate) fn imports(
    root: &Path,
    overrides: &BTreeMap<RegistryName, Dir>,
    pins: Pins,
    access: Access,
    drafts: &Drafts,
) -> Result<Imports> {
    let (declared, oldest) = declared(root, drafts)?;
    let graph = graph::resolve(root, declared, overrides.clone(), pins)?;
    let mut nickel = Nickel::new([]);
    for (path, text) in drafts {
        if path.extension().is_some_and(|extension| extension == "ncl") {
            nickel.source(path, text.clone());
        }
    }
    for (dir, entries) in graph::indexed(&graph) {
        nickel.source(&dir.join(graph::INDEX), graph::index(entries)?);
    }
    let mut sources = vec![root.join(DECLARATION)];
    for (_, found) in &graph {
        sources.extend(self::sources(graph::path(&found.dir))?);
    }
    let lookups = Lookups::try_from(files::named(&mut nickel, &sources)?)?;
    let found = gens_files::look_up(root, &lookups)?;
    let host = host::serve(root, access)?;
    let dir = project_dir(root)?;
    let needed = graph.iter().filter_map(|(_, found)| found.gens.as_ref());
    let generated: Vec<Generated> = files::packages(&found)?
        .into_iter()
        .chain([
            (host::HOST, host),
            (
                MIN_VERSION,
                graph::min_version(MinVersion::newest(oldest.iter().chain(needed)))?,
            ),
        ])
        .map(|(name, text)| Generated {
            name,
            dir: dir.join(name),
            text,
        })
        .collect();
    let (mut top_level, mut packages) = graph::package_map(&graph);
    let core = graph::path(graph.core()).to_owned();
    for package in &generated {
        nickel.source(&package.dir.join(graph::INDEX), package.text.clone());
        top_level.insert(package.name.to_owned(), package.dir.clone());
        packages.insert((core.clone(), package.name.to_owned()), package.dir.clone());
    }
    nickel.packages(top_level.clone(), packages.clone());
    Ok(Imports {
        nickel,
        graph,
        top_level,
        packages,
        generated,
        read: lookups.read(&found),
    })
}

/// A registry's Nickel files: its manifest and those under each entry's directory, or every one
/// under the registry when its manifest names no entries.
pub(crate) fn sources(dir: &Path) -> Result<Vec<PathBuf>> {
    let manifest = dir.join(MANIFEST);
    let packages = if manifest.is_file() {
        Nickel::new([])
            .parse(&manifest, sources::manifest)?
            .packages
    } else {
        BTreeMap::new()
    };
    if packages.is_empty() {
        return Ok(gens_files::nickel_files(dir)?);
    }
    let mut files = vec![manifest];
    for package in packages.values() {
        files.extend(gens_files::nickel_files(&dir.join(package.as_str()))?);
    }
    Ok(files)
}

/// The project's directory in gens's cache, which holds what gens writes for it.
pub(crate) fn project_dir(root: &Path) -> Result<PathBuf> {
    let key = cache::key(root.as_os_str().as_encoded_bytes());
    Ok(cache::dir()?.join("projects").join(key))
}

struct Loaded {
    nickel: Nickel,
    graph: Graph,
    declaration: NickelValue,
    read: BTreeSet<String>,
}

/// The project's `gens.ncl`, unevaluated, with the registries it uses and the project's files
/// their packages read.
fn load(
    root: &Path,
    overrides: &BTreeMap<RegistryName, Dir>,
    pins: Pins,
    access: Access,
    drafts: &Drafts,
) -> Result<Loaded> {
    let Imports {
        mut nickel,
        graph,
        read,
        ..
    } = imports(root, overrides, pins, access, drafts)?;
    for (key, found) in &graph {
        if graph.declares(key) {
            let dir = graph::path(&found.dir);
            defaults::keep_marks(&mut nickel, key.as_str(), dir, &sources(dir)?)?;
        }
    }
    let declaration = nickel
        .load(&root.join(DECLARATION))
        .map_err(nickel::of_declaration)?;
    Ok(Loaded {
        nickel,
        graph,
        declaration,
        read,
    })
}

/// A value a package leaves to the project that `gens.ncl` does not set: its path, its field, and,
/// for one marked `gens.Init`, its default and the default's source.
struct Unset {
    path: FieldPath,
    field: Field,
    init: Option<(String, NickelValue)>,
}

impl Unset {
    fn from(&self) -> Option<&str> {
        self.init.as_ref().map(|(from, _)| from.as_str())
    }

    /// Whether the value is left out of every output when `gens.ncl` leaves it out: one marked
    /// `gens.Init` and `| optional`, whose default reads the host.
    fn may_stay_absent(&self) -> bool {
        nickel::is_optional(&self.field) && self.init.is_some()
    }
}

/// The declaration with each value of `absent` left out of every output, and failing, naming it,
/// where a value reads it.
fn without(
    nickel: &mut Nickel,
    root: &Path,
    name: &str,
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
    let path = project_dir(root)?.join("absent").join(name);
    nickel.source(&path, format!("{{ {} }}", fields.join(", ")));
    let absence = nickel.load(&path)?;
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
pub(crate) struct Unfilled {
    nickel: Nickel,
    unset: Vec<Unset>,
}

/// What `gens init` has to fill.
pub(crate) fn unfilled(root: &Path) -> Result<Unfilled> {
    let Loaded {
        mut nickel,
        declaration,
        ..
    } = load(
        root,
        &BTreeMap::new(),
        Pins::Keep,
        Access::Init,
        &Drafts::new(),
    )?;
    let unset = unset(&mut nickel, declaration)?;
    Ok(Unfilled { nickel, unset })
}

impl Unfilled {
    /// What the host gives each value marked `gens.Init`.
    pub(crate) fn filled(mut self) -> Result<Vec<Filled>> {
        let mut filled = Vec::new();
        for unset in self.unset {
            let optional = unset.may_stay_absent();
            let Some((default, value)) = unset.init else {
                continue;
            };
            let given = match self.nickel.deep(value) {
                Ok(value) => Ok(project::evaluated(&value)?),
                Err(error) => {
                    let report = error.to_string();
                    let headline = nickel::headline(&report).to_owned();
                    Err(Failure { headline, report })
                }
            };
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
    pub(crate) fn answered(
        mut self,
        mut ask: impl FnMut(Asking<Known>) -> Result<Step<Known>>,
    ) -> Result<Vec<Captured>> {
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

fn unset(nickel: &mut Nickel, declaration: NickelValue) -> Result<Vec<Unset>> {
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

/// An expression as written, on one line.
fn source_text(ast: &Ast<'_>, text: &str) -> Option<String> {
    let (TermPos::Original(span) | TermPos::Inherited(span)) = ast.pos else {
        return None;
    };
    let written = text.get(span.start.to_usize()..span.end.to_usize())?;
    Some(written.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The registries the project's `gens.ncl` declares, read without evaluating it.
pub(crate) fn registries(root: &Path) -> Result<BTreeMap<RegistryName, Registry>> {
    Ok(declared(root, &Drafts::new())?.0)
}

/// The registries `gens.ncl` declares and the oldest gens it allows, read from its unsaved text
/// when `drafts` holds it, once the running gens is at least that one.
fn declared(
    root: &Path,
    drafts: &Drafts,
) -> Result<(BTreeMap<RegistryName, Registry>, Option<MinVersion>)> {
    let path = root.join(DECLARATION);
    let mut nickel = Nickel::new([]);
    let read = |ast: &Ast<'_>| Ok((sources::project(ast)?, sources::manifest(ast)?.gens));
    let (registries, oldest) = match drafts.get(&path) {
        Some(text) => nickel.parse_text(&path, text.clone(), read),
        None => nickel.parse(&path, read),
    }
    .map_err(nickel::of_declaration)?;
    let oldest: Option<MinVersion> = oldest
        .map(|oldest: String| oldest.parse())
        .transpose()
        .map_err(|error| format!("this project: {error}"))?;
    if let Some(oldest) = &oldest {
        oldest
            .admit(&graph::running()?)
            .map_err(|error| format!("this project {error}"))?;
    }
    Ok((registries, oldest))
}

/// The registry entries `gens.ncl` merges at its top level, read from its unsaved text when
/// `drafts` holds it.
fn merged(root: &Path, drafts: &Drafts) -> Result<BTreeSet<Entry>> {
    let path = root.join(DECLARATION);
    let mut nickel = Nickel::new([]);
    let read = |ast: &Ast<'_>| Ok(project::merged(ast));
    match drafts.get(&path) {
        Some(text) => nickel.parse_text(&path, text.clone(), read),
        None => nickel.parse(&path, read),
    }
    .map_err(nickel::of_declaration)
}

/// A package as evaluated: the packages it requires and what its outputs declare.
struct Package {
    requires: Vec<String>,
    outputs: Vec<Output>,
}

/// How outputs are placed into the project's files: `gens.place` given the core library's layouts,
/// with the options `gens.ncl` sets for them; and the files the layouts own.
struct Placement {
    place: NickelValue,
    owned: BTreeSet<String>,
}

fn placement(nickel: &mut Nickel, declaration: &NickelValue, core: &Path) -> Result<Placement> {
    let core = nickel.load_package(core)?;
    let core = nickel.shallow(core)?;
    let layouts = nickel::field(&core, LAYOUTS_FIELD).ok_or("core has no `layouts`")?;
    let declaration = nickel.shallow(declaration.clone())?;
    let layouts = match nickel::field(&declaration, LAYOUTS_FIELD) {
        Some(options) => nickel.merge(layouts, options),
        None => layouts,
    };
    let layouts = nickel.shallow(layouts)?;
    let owned = nickel::fields(&layouts)
        .map(|(file, _)| file.to_owned())
        .collect();
    let place = nickel::field(&core, "place").ok_or("core has no `place`")?;
    Ok(Placement {
        place: nickel.apply(place, [layouts]),
        owned,
    })
}

/// The packages a record holds. A package lists the packages it `requires` and its `outputs`:
/// per output, a record of files, which `place` puts into the project's files.
/// Whether a value that fails to evaluate fails the whole evaluation, or leaves out the output
/// binding it belongs to: the registries' entries alone lack the values a project must set.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Evaluation {
    Whole,
    Partial,
}

fn packages(
    nickel: &mut Nickel,
    record: NickelValue,
    place: &Placement,
    evaluation: Evaluation,
) -> Result<BTreeMap<String, Package>> {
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
            .map(|(required, _)| required.to_owned())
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
            name,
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
        value = nickel::field(&record, key).ok_or(format!("{package}: no output {key}"))?;
    }
    let origin = Origin::new(package.into(), binding.origin.clone());
    let evaluated = nickel.deep(value.clone())?;
    if let ([file], Some(text)) = (binding.keys.as_slice(), evaluated.as_string()) {
        let sources = nickel.sources();
        let defined = sources.definition(sources.position(&evaluated));
        if place.owned.contains(file) {
            return Err(format!(
                "{package}: {file} has a layout, which places values into it; its output is a record"
            )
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
            files: BTreeMap::from([(ProjectFile::parse(file)?, text)]),
        });
    }
    if executable {
        return Err(format!(
            "{package}: {} is marked gens.Executable, which marks only a file written whole as text",
            binding.keys.first().map_or("", String::as_str)
        )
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
fn fields(record: &NickelValue) -> Result<Vec<(String, NickelValue)>> {
    nickel::fields(record)
        .map(|(name, field)| {
            let value = field
                .value_with_pending_contracts()
                .ok_or(format!("{name}: no value"))?;
            Ok((name.to_owned(), value))
        })
        .collect()
}

/// The packages of an evaluated record: its fields but the manifest's, `layouts` and hidden ones.
fn package_fields(record: &NickelValue) -> Result<Vec<(String, NickelValue)>> {
    if record.as_record().is_none() {
        return Err("gens.ncl is a record of packages".into());
    }
    nickel::fields(record)
        .filter(|(name, field)| {
            !sources::FIELDS.contains(name) && *name != LAYOUTS_FIELD && !nickel::is_hidden(field)
        })
        .map(|(name, field)| {
            let package = field
                .value_with_pending_contracts()
                .ok_or(format!("{name}: no package"))?;
            Ok((name.to_owned(), package))
        })
        .collect()
}

/// The registry entries the declaration merges, as the registries write them, and the registry
/// providing each package they hold: an entry is taken when gens.ncl merges it at its top level,
/// as `& loqui.rust`.
fn proposals(
    nickel: &mut Nickel,
    registries: &BTreeMap<RegistryName, PathBuf>,
    merged: &BTreeSet<Entry>,
    declaration: &NickelValue,
) -> Result<(NickelValue, BTreeMap<PackageName, RegistryName>)> {
    let project = nickel.shallow(declaration.clone())?;
    let mut proposed = nickel.record([]);
    let mut providers = BTreeMap::new();
    for (name, dir) in registries {
        let index = nickel.load_package(dir)?;
        let index = nickel.shallow(index)?;
        for (key, entry) in nickel::fields(&index) {
            if !merged.contains(&Entry::of(name.clone(), key)) {
                continue;
            }
            let Some(entry) = entry.value_with_pending_contracts() else {
                continue;
            };
            let entry = nickel.shallow(entry)?;
            let packages: Vec<&str> = nickel::fields(&entry).map(|(name, _)| name).collect();
            if !packages.is_empty() {
                for (package, value) in fields(&entry)? {
                    defaults::require(nickel, name.as_str(), &package, value)?;
                }
                let given = inputs(nickel, entry.clone(), project.clone())?;
                let given = nickel.record(
                    given
                        .iter()
                        .map(|(name, value)| (name.as_str(), value.clone())),
                );
                let entry = nickel.merge(entry.clone(), given);
                providers.extend(
                    packages
                        .iter()
                        .map(|package| ((*package).into(), name.clone())),
                );
                proposed = nickel.merge(proposed, entry);
            }
        }
    }
    Ok((proposed, providers))
}

/// The project's values for the fields a package declares without a value, at their paths: what
/// a project must set is input to the package, not an override of it.
fn inputs(
    nickel: &mut Nickel,
    package: NickelValue,
    project: NickelValue,
) -> Result<Vec<(String, NickelValue)>> {
    let Ok(package) = nickel.shallow(package) else {
        return Ok(Vec::new());
    };
    let (_, project) = nickel.opened(project)?;
    let fields: Vec<(String, Option<NickelValue>)> = nickel::fields(&package)
        .filter(|(name, _)| *name != OUTPUTS)
        .map(|(name, field)| {
            let value = (!nickel::has_contract(field, INIT)).then(|| field.value.clone());
            (name.to_owned(), value.flatten())
        })
        .collect();
    let mut found = Vec::new();
    for (name, value) in fields {
        let Some(given) = nickel::field(&project, &name) else {
            continue;
        };
        match value {
            None => found.push((name, given)),
            Some(value) => {
                let inner = inputs(nickel, value, given)?;
                if !inner.is_empty() {
                    let record = nickel.record(
                        inner
                            .iter()
                            .map(|(name, value)| (name.as_str(), value.clone())),
                    );
                    found.push((name, record));
                }
            }
        }
    }
    Ok(found)
}

/// The units one output declares, per file.
fn files_declared(
    files: &NickelValue,
    policy: &Policy,
    sources: Sources<'_>,
) -> Result<BTreeMap<ProjectFile, OutputValues>> {
    let mut comments = Comments {
        sources,
        claimed: BTreeSet::new(),
    };
    if files.as_record().is_none() {
        return Err("an output is a record of files".into());
    }
    nickel::fields(files)
        .map(|(file, values)| {
            let values = values.value.as_ref().ok_or(format!("{file}: no values"))?;
            if values.as_record().is_none() {
                return Err(format!("{file}: expected a record of values, or text").into());
            }
            let file = ProjectFile::parse(file)?;
            let mut split = Split {
                into: OutputValues {
                    format: DataFormat::of(&file)?,
                    units: BTreeMap::new(),
                    containers: BTreeMap::new(),
                    refused: BTreeMap::new(),
                },
                comments: &mut comments,
            };
            for (key, name, field) in nickel::named_fields(values) {
                split
                    .field(Keys::top(key), name, field, policy)
                    .map_err(|error| nickel::within(error, &format!("{file}#")))?;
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
}

impl Split<'_, '_> {
    /// Splits a field's value, whose name is written at `name`, under the policy its contracts
    /// mark: `gens.Seed` writes once.
    fn field(&mut self, path: Keys, name: TermPos, field: &Field, policy: &Policy) -> Result<()> {
        let Some(value) = &field.value else {
            return Ok(());
        };
        let policy = if nickel::has_contract(field, "Seed") {
            &Policy::CreateOnly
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
        policy: &Policy,
    ) -> Result<()> {
        if let Some((by, tables)) = nickel::keyed(expr) {
            return self.tables(path, by, tables, policy);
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
                        .ok_or(format!("{path}: a refusal gives its reason"))?;
                    self.into.refused.insert(
                        path.clone(),
                        Refusal {
                            reason: reason.as_str().to_owned(),
                            holds,
                        },
                    );
                    let value = field("value").ok_or(format!("{path}: a refusal has a value"))?;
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
        if let Value::List(items) = &declared {
            if items
                .iter()
                .any(|item| matches!(item, Value::Map(_) | Value::List(_)))
            {
                return Err(format!(
                    "{path}: elements of a list of tables have no identity; declare them as a record \
                     marked gens.Keyed with the field that tells them apart, or use gens.freeze"
                )
                .into());
            }
            self.into.containers.insert(path.clone(), Container::Set);
        }
        let own = self.comments.sources.written_at(expr);
        let own = own.into_iter().collect();
        self.unit(path.into(), name, expr, own, declared, policy);
        Ok(())
    }

    /// Splits the record declaring a keyed list into its tables, each one unit.
    fn tables(
        &mut self,
        list: Keys,
        by: &str,
        tables: &NickelValue,
        policy: &Policy,
    ) -> Result<()> {
        if tables.as_record().is_none() {
            return Err(format!(
                "{list}: gens.Keyed {by:?} marks a record holding each table under its {by}; for a \
                 list as written, use gens.freeze"
            )
            .into());
        }
        for (name, at, field) in nickel::named_fields(tables) {
            let Some(expr) = &field.value else { continue };
            let path = list.child(name);
            if *policy == Policy::CreateOnly || seeded(field) {
                return Err(format!(
                    "{path}: gens.Seed marks no table of a list marked gens.Keyed, nor a value in \
                     one; gens keeps each such table in sync"
                )
                .into());
            }
            let Value::Map(mut table) = value(&path, expr)? else {
                return Err(format!("{path}: gens.Keyed {by:?} marks a record of tables").into());
            };
            let listed = list
                .listed(by, name, &mut table)
                .map_err(|error| format!("{path}: {error}"))?;
            let sources = &self.comments.sources;
            let mut own = Vec::new();
            written_in(sources, expr, &mut own);
            if own.is_empty() {
                own.extend(sources.definition(at).or_else(|| sources.written_at(expr)));
            }
            own.sort_by(|one, other| {
                (&one.file, one.span.start).cmp(&(&other.file, other.span.start))
            });
            self.unit(listed.into(), at, expr, own, Value::Map(table), policy);
        }
        self.into
            .containers
            .insert(list, Container::Keyed(by.to_owned()));
        Ok(())
    }

    /// Declares one unit, `declared`, read from `expr`, written at `own` and named at `name`.
    fn unit(
        &mut self,
        path: UnitSite,
        name: TermPos,
        expr: &NickelValue,
        own: Vec<Definition>,
        declared: Value,
        policy: &Policy,
    ) {
        let mut comments = Vec::new();
        self.comments.line(name, expr, &[], &mut comments);
        self.comments.inside(expr, &mut Vec::new(), &mut comments);
        let unit = OutputUnit {
            declared: Declared {
                value: declared,
                policy: policy.clone(),
                comments,
            },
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

/// The positions of the values in a record, whose own a merge or `gens.defaults` gives away.
fn written_in(sources: &Sources<'_>, value: &NickelValue, into: &mut Vec<Definition>) {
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

    /// The comments inside `expr`, at their positions below `within`.
    fn inside(&mut self, expr: &NickelValue, within: &mut Vec<Within>, into: &mut Vec<Comment>) {
        if expr.as_record().is_some() {
            for (key, name, field) in nickel::named_fields(expr) {
                if let Some(member) = &field.value {
                    within.push(Within::Key(key.to_owned()));
                    self.line(name, member, within, into);
                    self.inside(member, within, into);
                    within.pop();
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

/// Reads an evaluated Nickel value, declared at `path`, as a meros value.
fn value(path: &Keys, expr: &NickelValue) -> Result<Value> {
    if expr.as_record().is_some() {
        nickel::fields(expr)
            .filter_map(|(key, field)| field.value.as_ref().map(|field| (key, field)))
            .map(|(key, field)| Ok((key.to_owned(), value(&path.child(key), field)?)))
            .collect::<Result<_>>()
            .map(Value::Map)
    } else if let Some(array) = expr.as_array() {
        array
            .into_opt()
            .into_iter()
            .flat_map(|array| array.array.iter())
            .map(|item| value(path, item))
            .collect::<Result<_>>()
            .map(Value::List)
    } else if let Some(text) = expr.as_string() {
        Ok(Value::String(text.as_str().to_owned()))
    } else if let Some(boolean) = expr.as_bool() {
        Ok(Value::Boolean(boolean))
    } else if let Some(number) = expr.as_number() {
        Ok(i64::try_from(number).map_or_else(|_| Value::Float(number.to_f64()), Value::Integer))
    } else if expr.is_null() {
        Ok(Value::Null)
    } else if nickel::keyed(expr).is_some() {
        Err(format!(
            "{path}: gens.Keyed marks no list inside a value written whole; write the list"
        )
        .into())
    } else if let Some(variant) = expr.as_enum_variant() {
        let tag = enum_tag_quoted(variant.tag.ident());
        Err(format!("{path}: '{tag} has no form in a data file; match it to plain data").into())
    } else {
        Err(format!("{path}: holds a value no data file can, such as a function").into())
    }
}
