//! The registries a file declares in its `registries` field, read from the parsed file before
//! anything is imported: a registry's directory must be known before `import loqui` resolves.
//! A `gens.ncl` is a project's and a registry's manifest at once: as a registry's, its literal
//! fields name the registry, its entries and the registries it imports.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use meros::Value;
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, Node, StringChunk};

use crate::Result;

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

/// Where a registry comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Registry {
    /// A git repository, at a branch, tag or revision, or at its default branch; the registry is
    /// the repository's root directory or the directory `dir` names inside it.
    Git {
        url: String,
        revision: Revision,
        dir: Option<String>,
    },
    /// A directory, relative to the declaring file's.
    Path(PathBuf),
}

/// The revision of a git registry gens.ncl asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Revision {
    Default,
    Branch(String),
    Tag(String),
    Commit(String),
}

/// The registries the top-level records of a parsed `gens.ncl` declare. They are found through
/// `let` bodies and both sides of `&`, and must be literal data.
pub(crate) fn declared(ast: &Ast<'_>) -> Result<BTreeMap<String, Registry>> {
    let mut found = BTreeMap::new();
    collect(ast, &[FIELD], &mut found)?;
    registries(found.remove(FIELD))
}

/// The registries a project's parsed `gens.ncl` declares, and the project itself when its
/// manifest names entries, under its own name.
pub(crate) fn project(ast: &Ast<'_>) -> Result<BTreeMap<String, Registry>> {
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
            .or_insert_with(|| Registry::Path(PathBuf::new()));
    }
    Ok(registries)
}

/// What a registry needs, from its manifest: the registries it imports, and the oldest gens it
/// works with.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub(crate) name: Option<String>,
    /// Each entry's directory, relative to the registry's root.
    pub(crate) packages: BTreeMap<String, PathBuf>,
    pub(crate) gens: Option<String>,
    pub(crate) registries: BTreeMap<String, Registry>,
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
        Some(Value::String(name)) => Some(name),
        Some(_) => return Err(format!("`{NAME}` is a string, as in \"loqui\"").into()),
    };
    let packages = match found.remove(PACKAGES) {
        None => BTreeMap::new(),
        Some(Value::Map(packages)) => packages
            .into_iter()
            .map(|(entry, dir)| match dir {
                Value::String(dir) if inside(Path::new(&dir)) => Ok((entry, PathBuf::from(dir))),
                _ => Err(format!(
                    "`{PACKAGES}.{entry}` is a directory inside the registry"
                )),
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

fn registries(found: Option<Value>) -> Result<BTreeMap<String, Registry>> {
    let Some(Value::Map(registries)) = found else {
        return Ok(BTreeMap::new());
    };
    registries
        .into_iter()
        .map(|(name, spec)| {
            let registry = registry(&name, spec)?;
            Ok((name, registry))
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
        .map(|url| expand(&url))
        .transpose()
        .map_err(|error| format!("registry {name}: {error}"))?;
    let dir = text("dir")?;
    let revisions = [
        text("branch")?.map(Revision::Branch),
        text("tag")?.map(Revision::Tag),
        text("rev")?.map(Revision::Commit),
    ];
    if let Some(key) = fields.keys().next() {
        return Err(format!("registry {name}: unknown field `{key}`").into());
    }
    let mut revisions = revisions.into_iter().flatten();
    let revision = revisions.next().unwrap_or(Revision::Default);
    if revisions.next().is_some() {
        return Err(format!("registry {name}: set one of `branch`, `tag` and `rev`").into());
    }
    if let Some(dir) = &dir
        && !inside(Path::new(dir))
    {
        return Err(format!("registry {name}: `dir` is a directory inside the repository").into());
    }
    match (url, path) {
        (Some(url), None) => Ok(Registry::Git { url, revision, dir }),
        (None, Some(_)) if dir.is_some() => {
            Err(format!("registry {name}: a `path` has no `dir`").into())
        }
        (None, Some(path)) if revision == Revision::Default => Ok(Registry::Path(path.into())),
        (None, Some(_)) => Err(format!("registry {name}: a `path` has no revision").into()),
        _ => Err(format!("registry {name}: set one of `git` and `path`").into()),
    }
}

/// Whether a path names a directory below the one it is relative to.
pub(crate) fn inside(path: &Path) -> bool {
    path.components().next().is_some()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

/// A git URL, written out from a forge's short form, as `github:srnnkls/loqui`; any other URL
/// as it is.
pub(crate) fn expand(url: &str) -> std::result::Result<String, String> {
    let Some((forge, path)) = url.split_once(':') else {
        return Ok(url.to_owned());
    };
    let forges = phora::config::builtin_forges();
    match forges
        .get(forge)
        .and_then(|host| host.remote.as_ref()?.https_template())
    {
        Some(template) if !path.is_empty() && !path.starts_with('/') => {
            Ok(phora::config::fill_template(template, path))
        }
        _ if path.starts_with("//") || forge.contains(['.', '@', '/']) => Ok(url.to_owned()),
        _ => Err(format!(
            "`{url}` is neither a URL nor a forge's short form, as `github:owner/repo`; the \
             forges are {}",
            forges
                .keys()
                .map(|forge| format!("`{forge}:`"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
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

    fn declared_in(source: &str) -> Result<BTreeMap<String, Registry>> {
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
                ("local".to_owned(), Registry::Path("../local".into())),
                (
                    "loqui".to_owned(),
                    Registry::Git {
                        url: "https://example.com/loqui".to_owned(),
                        revision: Revision::Tag("v1".to_owned()),
                        dir: None,
                    },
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
    fn a_forge_short_form_is_written_out() -> TestResult {
        assert_eq!(
            expand("github:srnnkls/loqui")?,
            "https://github.com/srnnkls/loqui.git"
        );
        for url in [
            "https://example.com/loqui",
            "git@github.com:srnnkls/loqui.git",
            "/srv/git/loqui",
            "file:///srv/git/loqui",
        ] {
            assert_eq!(expand(url)?, url);
        }
        assert!(expand("gitea:srnnkls/loqui").is_err_and(|error| error.contains("`github:")));
        Ok(())
    }

    #[test]
    fn a_registry_names_one_revision() {
        let declared =
            declared_in(r#"{ registries.loqui = { git = "u", branch = "a", tag = "b" } }"#);
        assert!(declared.is_err_and(|error| error.to_string().contains("one of `branch`")));
    }
}
