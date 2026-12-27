//! The registries a file declares in its `registries` field, read from the parsed file before
//! anything is imported: a registry's directory must be known before `import loqui` resolves.
//! A `gens.ncl` is a project's and a registry's manifest at once: as a registry's, its literal
//! fields name the registry, its entries and the registries it imports.

use std::collections::BTreeMap;
use std::path::Path;

use gens_outputs::HeldValue;
use gens_registries::{
    Fields, Forges, Inside, Manifest, NotARegistry, Oldest, Registry, RegistryName,
};
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, Node, StringChunk};

use crate::error::Result;
use crate::nickel::Nickel;
use crate::units::from_number;

/// The field that declares registries.
pub(crate) const FIELD: &str = "registries";
/// The field of a registry's manifest naming the oldest gens it works with.
const GENS: &str = "gens";
/// The field of a registry's manifest naming the registry, as `gens init` declares it.
const NAME: &str = "name";
/// The field of a registry's manifest naming the directory of each entry's `main.ncl`.
const PACKAGES: &str = "packages";
/// The fields a manifest reads, which hold no package.
pub(crate) const FIELDS: [&str; 4] = [FIELD, GENS, NAME, PACKAGES];
/// The file at a registry's root declaring what the registry is and needs.
pub const MANIFEST: &str = "gens.ncl";

/// A `gens.ncl` that declares its registries or itself in no form gens reads.
#[derive(Debug, thiserror::Error)]
pub enum BadManifest {
    /// The oldest gens it works with is no string.
    #[error("`{GENS}` is a version, as in \"0.1\"")]
    Gens,
    /// Its name is no string.
    #[error("`{NAME}` is a string, as in \"loqui\"")]
    Name,
    /// Its entries are no record.
    #[error("`{PACKAGES}` maps entries to directories")]
    Packages,
    /// An entry leads outside the registry.
    #[error("`{PACKAGES}.{0}` is a directory inside the registry")]
    Entry(String),
    /// Its registries are no record.
    #[error("`{FIELD}` maps names to registries")]
    Registries,
    /// It declares a registry in no form gens reads.
    #[error("registry {name}: {why}")]
    Registry {
        /// The registry's name.
        name: String,
        /// What is wrong with it.
        why: BadRegistry,
    },
    /// A field is declared and given no value.
    #[error("`{0}` has no value")]
    NoValue(String),
    /// A field is computed, which gens does not evaluate before the imports resolve.
    #[error("`{0}` holds literal data only")]
    Computed(String),
    /// A field's name is computed.
    #[error("literal field names only")]
    ComputedName,
    /// A field is given two values.
    #[error("`{0}` is defined twice")]
    Twice(String),
}

/// A registry declared in no form gens reads.
#[derive(Debug, thiserror::Error)]
pub enum BadRegistry {
    /// It is something else than a record.
    #[error("expected a record")]
    NoRecord,
    /// A field is something else than a string.
    #[error("`{0}` is a string")]
    NoString(String),
    /// gens knows no such field.
    #[error("unknown field `{0}`")]
    Unknown(String),
    /// Its fields name no registry together.
    #[error(transparent)]
    Undeclared(#[from] NotARegistry),
}

/// The manifest of the registry at `dir`, empty when the registry has none.
///
/// # Errors
///
/// It cannot be read, is no Nickel, or declares the registry in no form gens reads.
pub fn manifest_in(dir: &Path, forges: &Forges) -> Result<Manifest> {
    let file = dir.join(MANIFEST);
    if !file.is_file() {
        return Ok(Manifest::default());
    }
    Ok(Nickel::default().parse(&file, |ast| manifest(ast, forges))??)
}

/// The registries the top-level records of a parsed `gens.ncl` declare. They are found through
/// `let` bodies and both sides of `&`, and must be literal data.
fn declared(
    ast: &Ast<'_>,
    forges: &Forges,
) -> Result<BTreeMap<RegistryName, Registry>, BadManifest> {
    let mut found = BTreeMap::new();
    collect(ast, &[FIELD], &mut found)?;
    registries(found.remove(FIELD), forges)
}

/// The registries a project's parsed `gens.ncl` declares, and the project itself when its
/// manifest names entries, under its own name.
pub(crate) fn project(
    ast: &Ast<'_>,
    forges: &Forges,
) -> Result<BTreeMap<RegistryName, Registry>, BadManifest> {
    let mut registries = declared(ast, forges)?;
    if let Manifest {
        name: Some(name),
        packages,
        ..
    } = manifest(ast, forges)?
        && !packages.is_empty()
    {
        registries
            .entry(name)
            .or_insert_with(|| Registry::Path("".into()));
    }
    Ok(registries)
}

/// The manifest a parsed `gens.ncl` holds.
pub(crate) fn manifest(ast: &Ast<'_>, forges: &Forges) -> Result<Manifest, BadManifest> {
    let mut found = BTreeMap::new();
    collect(ast, &FIELDS, &mut found)?;
    let gens = match found.remove(GENS) {
        None => Oldest::Any,
        Some(HeldValue::Text(version)) => Oldest::read(&version),
        Some(_) => return Err(BadManifest::Gens),
    };
    let name = match found.remove(NAME) {
        None => None,
        Some(HeldValue::Text(name)) => Some(name.into()),
        Some(_) => return Err(BadManifest::Name),
    };
    let packages = match found.remove(PACKAGES) {
        None => BTreeMap::new(),
        Some(HeldValue::Table(packages)) => packages
            .into_iter()
            .map(|(entry, dir)| {
                let inside = match dir {
                    HeldValue::Text(dir) => Inside::try_from(dir).ok(),
                    _ => None,
                };
                match inside {
                    Some(dir) => Ok((entry, dir)),
                    None => Err(BadManifest::Entry(entry)),
                }
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(BadManifest::Packages),
    };
    Ok(Manifest {
        name,
        packages,
        gens,
        registries: registries(found.remove(FIELD), forges)?,
    })
}

fn registries(
    found: Option<HeldValue>,
    forges: &Forges,
) -> Result<BTreeMap<RegistryName, Registry>, BadManifest> {
    let registries = match found {
        None => return Ok(BTreeMap::new()),
        Some(HeldValue::Table(registries)) => registries,
        Some(_) => return Err(BadManifest::Registries),
    };
    registries
        .into_iter()
        .map(|(name, spec)| match registry(spec, forges) {
            Ok(registry) => Ok((name.into(), registry)),
            Err(why) => Err(BadManifest::Registry { name, why }),
        })
        .collect()
}

fn registry(spec: HeldValue, forges: &Forges) -> Result<Registry, BadRegistry> {
    let HeldValue::Table(mut given) = spec else {
        return Err(BadRegistry::NoRecord);
    };
    let mut text = |key: &str| match given.remove(key) {
        None => Ok(None),
        Some(HeldValue::Text(text)) => Ok(Some(text)),
        Some(_) => Err(BadRegistry::NoString(key.to_owned())),
    };
    let fields = Fields {
        path: text("path")?,
        git: text("git")?,
        dir: text("dir")?,
        branch: text("branch")?,
        tag: text("tag")?,
        rev: text("rev")?,
        version: text("version")?,
    };
    if let Some((key, _)) = given.pop_first() {
        return Err(BadRegistry::Unknown(key));
    }
    Ok(Registry::declared(fields, forges)?)
}

/// The literal values of the named fields the top-level records of a parsed file define.
fn collect(
    ast: &Ast<'_>,
    fields: &[&str],
    into: &mut BTreeMap<String, HeldValue>,
) -> Result<(), BadManifest> {
    match &ast.node {
        Node::Let { body, .. } => collect(body, fields, into),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().try_for_each(|arg| collect(arg, fields, into)),
        Node::Record(record) => {
            for def in record.field_defs {
                if let Some(FieldPathElem::Ident(name)) = def.path.first()
                    && fields.contains(&name.label())
                {
                    let path = dotted("", def.path);
                    let value = match &def.value {
                        Some(value) => literal(&path, value)?,
                        None => return Err(BadManifest::NoValue(path)),
                    };
                    insert(into, def.path, value)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A field definition's value, as data; anything to evaluate is refused.
fn literal(path: &str, ast: &Ast<'_>) -> Result<HeldValue, BadManifest> {
    let refused = || BadManifest::Computed(path.to_owned());
    match &ast.node {
        Node::Bool(boolean) => Ok(HeldValue::Boolean(*boolean)),
        Node::Number(number) => Ok(from_number(number)),
        Node::String(text) => Ok(HeldValue::Text((*text).to_owned())),
        Node::StringChunks(chunks) => chunks
            .iter()
            .map(|chunk| match chunk {
                StringChunk::Literal(text) => Ok(*text),
                StringChunk::Expr(..) => Err(refused()),
            })
            .collect::<Result<String, _>>()
            .map(HeldValue::Text),
        Node::Array(items) => items
            .iter()
            .map(|item| literal(path, item))
            .collect::<Result<_, _>>()
            .map(HeldValue::List),
        Node::Record(record) if record.includes.is_empty() && !record.open => {
            let mut fields = BTreeMap::new();
            for def in record.field_defs {
                let path = dotted(path, def.path);
                if !def.metadata.is_empty() {
                    return Err(BadManifest::Computed(path));
                }
                let value = match &def.value {
                    Some(value) => literal(&path, value)?,
                    None => return Err(BadManifest::NoValue(path)),
                };
                insert(&mut fields, def.path, value)?;
            }
            Ok(HeldValue::Table(fields))
        }
        _ => Err(refused()),
    }
}

/// A field path appended to a dotted prefix, for messages.
fn dotted(prefix: &str, path: &[FieldPathElem<'_>]) -> String {
    let names = path.iter().map(|element| match element {
        FieldPathElem::Ident(name) => name.label(),
        FieldPathElem::Expr(_) => "…",
    });
    std::iter::once(prefix)
        .filter(|prefix| !prefix.is_empty())
        .chain(names)
        .collect::<Vec<_>>()
        .join(".")
}

/// Places a value at a dotted field path, refusing a path defined twice.
fn insert(
    into: &mut BTreeMap<String, HeldValue>,
    path: &[FieldPathElem<'_>],
    value: HeldValue,
) -> Result<(), BadManifest> {
    let Some((FieldPathElem::Ident(name), rest)) = path.split_first() else {
        return Err(BadManifest::ComputedName);
    };
    let name = name.label();
    if rest.is_empty() {
        return match into.insert(name.to_owned(), value) {
            None => Ok(()),
            Some(_) => Err(BadManifest::Twice(name.to_owned())),
        };
    }
    match into
        .entry(name.to_owned())
        .or_insert_with(|| HeldValue::Table(BTreeMap::new()))
    {
        HeldValue::Table(inner) => insert(inner, rest, value),
        _ => Err(BadManifest::Twice(name.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use gens_registries::{Ref, Revision, Source};

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn declared_in(source: &str) -> TestResult<BTreeMap<RegistryName, Registry>> {
        let forges = BTreeMap::new().into();
        let read = |ast: &Ast<'_>| declared(ast, &forges);
        Ok(Nickel::default().parse_text(Path::new("gens.ncl"), source.to_owned(), read)??)
    }

    #[test]
    fn registries_are_read_without_their_imports() -> TestResult {
        let declared = declared_in(
            r#"let loqui = import loqui in
            { registries.loqui = { git = "https://example.com/loqui", tag = "v1" } }
            & loqui.rust
            & { registries.local.path = "../local" }"#,
        )?;
        assert_eq!(
            declared,
            BTreeMap::from([
                ("local".into(), Registry::Path("../local".into())),
                (
                    "loqui".into(),
                    Registry::Git(Source {
                        url: "https://example.com/loqui".to_owned().into(),
                        revision: Revision::Ref(Ref::Tag("v1".to_owned())),
                        dir: None,
                    }),
                ),
            ])
        );
        Ok(())
    }

    #[test]
    fn a_computed_registry_is_refused() {
        let declared = declared_in(
            r#"let branch = "main" in { registries.loqui = { git = "u", branch = branch } }"#,
        );
        assert!(declared.is_err_and(|error| error.to_string().contains("literal data only")));
    }

    #[test]
    fn a_registry_names_one_revision() {
        let declared =
            declared_in(r#"{ registries.loqui = { git = "u", branch = "a", tag = "b" } }"#);
        assert!(declared.is_err_and(|error| error.to_string().contains("one of `branch`")));
    }

    #[test]
    fn a_registry_takes_a_version_range() -> TestResult {
        let declared =
            declared_in(r#"{ registries.loqui = { git = "u", version = ">=0.2, <0.4" } }"#)?;
        assert_eq!(
            declared,
            BTreeMap::from([(
                "loqui".into(),
                Registry::Git(Source {
                    url: "u".to_owned().into(),
                    revision: Revision::Version(">=0.2, <0.4".parse()?),
                    dir: None,
                }),
            )])
        );
        Ok(())
    }

    #[test]
    fn a_manifest_gens_cannot_read_is_refused_by_the_field_at_fault() -> TestResult {
        let forges = BTreeMap::new().into();
        for (source, said) in [
            ("{ gens = true }", r#"`gens` is a version, as in "0.1""#),
            ("{ gens = 0.4 }", r#"`gens` is a version, as in "0.1""#),
            ("{ name = [] }", r#"`name` is a string, as in "loqui""#),
            ("{ name = 1 }", r#"`name` is a string, as in "loqui""#),
            (
                r#"{ packages = "rust" }"#,
                "`packages` maps entries to directories",
            ),
            (
                r#"{ packages = { rust = "../rust" } }"#,
                "`packages.rust` is a directory inside the registry",
            ),
            (
                "{ packages = { rust = true } }",
                "`packages.rust` is a directory inside the registry",
            ),
            (
                "{ registries = 1 }",
                "`registries` maps names to registries",
            ),
            (
                "{ registries = true }",
                "`registries` maps names to registries",
            ),
            ("{ registries.r = true }", "registry r: expected a record"),
            ("{ registries.r.git = [] }", "registry r: `git` is a string"),
            ("{ registries.r.tag = 2 }", "registry r: `tag` is a string"),
            (
                "{ registries.r.version = 0.3 }",
                "registry r: `version` is a string",
            ),
            (
                r#"{ registries.r = { git = "u", version = "0.2 <0.4" } }"#,
                "registry r: `0.2 <0.4` is not a version range, as in \"0.3\" or \
                 \">=0.2, <0.4\": expected comma after minor version number, found '<'",
            ),
            (
                r#"{ registries.r = { git = "u", tag = "v0.3.0", version = "0.3" } }"#,
                "registry r: set one of `branch`, `tag`, `rev` and `version`",
            ),
            (
                r#"{ registries.r = { path = "r", version = "0.3" } }"#,
                "registry r: a `path` has no revision",
            ),
            (
                r#"{ registries.r = { path = "r", url = "u" } }"#,
                "registry r: unknown field `url`",
            ),
            ("{ registries.r.path }", "`registries.r.path` has no value"),
            (
                "{ registries.r = { path } }",
                "`registries.r.path` has no value",
            ),
            (
                r#"{ registries.r = { path | default = "r" } }"#,
                "`registries.r.path` holds literal data only",
            ),
            (
                r#"{ registries.r = { path = "r", .. } }"#,
                "`registries.r` holds literal data only",
            ),
            (
                r#"{ registries.r.path = "%{here}/r" }"#,
                "`registries.r.path` holds literal data only",
            ),
            (
                r#"{ registries."%{r}".path = "r" }"#,
                "literal field names only",
            ),
            (
                r#"{ name = "a" } & { name = "b" }"#,
                "`name` is defined twice",
            ),
            (
                r#"{ registries.r = "r", registries.r.path = "r" }"#,
                "`r` is defined twice",
            ),
        ] {
            let read = |ast: &Ast<'_>| manifest(ast, &forges).map(|_| ());
            let read = Nickel::default().parse_text(Path::new("gens.ncl"), source.into(), read)?;
            assert_eq!(read.unwrap_err().to_string(), said, "{source}");
        }
        Ok(())
    }
}
