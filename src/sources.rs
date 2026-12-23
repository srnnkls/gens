//! The registries a file declares in its `registries` field, read from the parsed file before
//! anything is imported: a registry's directory must be known before `import loqui` resolves.
//! A `gens.ncl` is a project's and a registry's manifest at once: as a registry's, its literal
//! fields name the registry, its entries and the registries it imports.

use std::collections::BTreeMap;

pub(crate) use gens_registries::Manifest;
use gens_registries::{GitUrl, Inside, LocalPath, Registry, RegistryName, Revision, Source};
use meros::Value;
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, Node, StringChunk};

use crate::Result;
use crate::fetch;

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
pub(crate) const MANIFEST: &str = "gens.ncl";

/// The registries the top-level records of a parsed `gens.ncl` declare. They are found through
/// `let` bodies and both sides of `&`, and must be literal data.
pub(crate) fn declared(ast: &Ast<'_>) -> Result<BTreeMap<RegistryName, Registry>> {
    let mut found = BTreeMap::new();
    collect(ast, &[FIELD], &mut found)?;
    registries(found.remove(FIELD))
}

/// The registries a project's parsed `gens.ncl` declares, and the project itself when its
/// manifest names entries, under its own name.
pub(crate) fn project(ast: &Ast<'_>) -> Result<BTreeMap<RegistryName, Registry>> {
    let mut registries = declared(ast)?;
    if let Manifest {
        name: Some(name),
        packages,
        ..
    } = manifest(ast)?
        && !packages.is_empty()
    {
        registries
            .entry(name)
            .or_insert_with(|| Registry::Path("".into()));
    }
    Ok(registries)
}

/// The manifest a parsed `gens.ncl` holds.
pub(crate) fn manifest(ast: &Ast<'_>) -> Result<Manifest> {
    let mut found = BTreeMap::new();
    collect(ast, &FIELDS, &mut found)?;
    let gens = match found.remove(GENS) {
        None => None,
        Some(Value::String(version)) => Some(version),
        Some(_) => return Err(format!("`{GENS}` is a version, as in \"0.1\"").into()),
    };
    let name = match found.remove(NAME) {
        None => None,
        Some(Value::String(name)) => Some(name.into()),
        Some(_) => return Err(format!("`{NAME}` is a string, as in \"loqui\"").into()),
    };
    let packages = match found.remove(PACKAGES) {
        None => BTreeMap::new(),
        Some(Value::Map(packages)) => packages
            .into_iter()
            .map(|(entry, dir)| {
                let inside = match dir {
                    Value::String(dir) => Inside::try_from(dir).ok(),
                    _ => None,
                };
                match inside {
                    Some(dir) => Ok((entry, dir)),
                    None => Err(format!(
                        "`{PACKAGES}.{entry}` is a directory inside the registry"
                    )),
                }
            })
            .collect::<std::result::Result<_, _>>()?,
        Some(_) => return Err(format!("`{PACKAGES}` maps entries to directories").into()),
    };
    Ok(Manifest {
        name,
        packages,
        gens,
        registries: registries(found.remove(FIELD))?,
    })
}

fn registries(found: Option<Value>) -> Result<BTreeMap<RegistryName, Registry>> {
    let Some(Value::Map(registries)) = found else {
        return Ok(BTreeMap::new());
    };
    registries
        .into_iter()
        .map(|(name, spec)| {
            let registry = registry(&name, spec)?;
            Ok((name.into(), registry))
        })
        .collect()
}

fn registry(name: &str, spec: Value) -> Result<Registry> {
    let Value::Map(mut fields) = spec else {
        return Err(format!("registry {name}: expected a record").into());
    };
    let mut text = |key: &str| match fields.remove(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("registry {name}: `{key}` is a string")),
    };
    let path = text("path")?;
    let url = text("git")?
        .map(|url| GitUrl::expand(&url, &fetch::forges()))
        .transpose()
        .map_err(|error| format!("registry {name}: {error}"))?;
    let dir = text("dir")?;
    let [branch, tag, rev] = [text("branch")?, text("tag")?, text("rev")?];
    if let Some(key) = fields.keys().next() {
        return Err(format!("registry {name}: unknown field `{key}`").into());
    }
    let revision =
        Revision::named(branch, tag, rev).map_err(|error| format!("registry {name}: {error}"))?;
    let dir = dir
        .map(Inside::try_from)
        .transpose()
        .map_err(|_| format!("registry {name}: `dir` is a directory inside the repository"))?;
    match (url, path) {
        (Some(url), None) => Ok(Registry::Git(Source { url, revision, dir })),
        (None, Some(_)) if dir.is_some() => {
            Err(format!("registry {name}: a `path` has no `dir`").into())
        }
        (None, Some(path)) if revision == Revision::Default => {
            Ok(Registry::Path(LocalPath::from(path)))
        }
        (None, Some(_)) => Err(format!("registry {name}: a `path` has no revision").into()),
        _ => Err(format!("registry {name}: set one of `git` and `path`").into()),
    }
}

/// The literal values of the named fields the top-level records of a parsed file define.
fn collect(ast: &Ast<'_>, fields: &[&str], into: &mut BTreeMap<String, Value>) -> Result<()> {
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
                    let value = def.value.as_ref().ok_or(format!("`{path}` has no value"))?;
                    insert(into, def.path, literal(&path, value)?)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A field definition's value, as data; anything to evaluate is refused.
fn literal(path: &str, ast: &Ast<'_>) -> Result<Value> {
    let refused = || format!("`{path}` holds literal data only");
    match &ast.node {
        Node::Bool(boolean) => Ok(Value::Boolean(*boolean)),
        Node::String(text) => Ok(Value::String((*text).to_owned())),
        Node::StringChunks(chunks) => chunks
            .iter()
            .map(|chunk| match chunk {
                StringChunk::Literal(text) => Ok(*text),
                StringChunk::Expr(..) => Err(refused()),
            })
            .collect::<std::result::Result<String, _>>()
            .map(Value::String)
            .map_err(Into::into),
        Node::Array(items) => items
            .iter()
            .map(|item| literal(path, item))
            .collect::<Result<_>>()
            .map(Value::List),
        Node::Record(record) if record.includes.is_empty() && !record.open => {
            let mut fields = BTreeMap::new();
            for def in record.field_defs {
                let path = dotted(path, def.path);
                if !def.metadata.is_empty() {
                    return Err(format!("`{path}` holds literal data only").into());
                }
                let value = def.value.as_ref().ok_or(format!("`{path}` has no value"))?;
                insert(&mut fields, def.path, literal(&path, value)?)?;
            }
            Ok(Value::Map(fields))
        }
        _ => Err(refused().into()),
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
    into: &mut BTreeMap<String, Value>,
    path: &[FieldPathElem<'_>],
    value: Value,
) -> Result<()> {
    let Some((FieldPathElem::Ident(name), rest)) = path.split_first() else {
        return Err("literal field names only".into());
    };
    let name = name.label();
    if rest.is_empty() {
        return match into.insert(name.to_owned(), value) {
            None => Ok(()),
            Some(_) => Err(format!("`{name}` is defined twice").into()),
        };
    }
    match into
        .entry(name.to_owned())
        .or_insert_with(|| Value::Map(BTreeMap::new()))
    {
        Value::Map(inner) => insert(inner, rest, value),
        _ => Err(format!("`{name}` is defined twice").into()),
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use nickel_lang_core::ast::AstAlloc;
    use nickel_lang_core::cache::{InputFormat, SourceCache, SourcePath};

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn Error>>;

    fn declared_in(source: &str) -> Result<BTreeMap<RegistryName, Registry>> {
        let mut sources = SourceCache::new();
        let path = SourcePath::Path("gens.ncl".into(), InputFormat::Nickel);
        let file = sources.add_string(path, source.to_owned());
        let alloc = AstAlloc::new();
        let ast = sources
            .parse_nickel(&alloc, file)
            .map_err(|errors| format!("{errors:?}"))?;
        declared(&ast)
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
                        revision: Revision::Tag("v1".to_owned()),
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
}
