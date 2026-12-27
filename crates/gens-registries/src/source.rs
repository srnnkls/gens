//! Where a registry comes from.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use crate::{Commit, Inside, LocalPath, NotACommit, NotARange, VersionRange};

/// Where a registry comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registry {
    /// A git repository.
    Git(Source),
    /// A directory of this machine, or of the repository its declaration lies in.
    Path(LocalPath),
}

/// The fields a declaration gives a registry, as written.
#[derive(Debug, Clone, Default)]
pub struct Fields {
    /// The repository, by its URL or a forge's short form.
    pub git: Option<String>,
    /// The directory.
    pub path: Option<String>,
    /// The branch to follow.
    pub branch: Option<String>,
    /// The tag to take.
    pub tag: Option<String>,
    /// The commit to take.
    pub rev: Option<String>,
    /// The versions to take the newest tag of.
    pub version: Option<String>,
    /// The registry's directory in the repository.
    pub dir: Option<String>,
}

/// Why the fields of a declaration name no registry.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotARegistry {
    /// `git` is no repository.
    #[error(transparent)]
    Url(#[from] NotAUrl),
    /// `branch`, `tag`, `rev` and `version` name no revision.
    #[error(transparent)]
    Revision(#[from] NotARevision),
    /// `dir` leaves the repository.
    #[error("`dir` is a directory inside the repository")]
    Dir,
    /// A directory has a `dir` too.
    #[error("a `path` has no `dir`")]
    DirOfPath,
    /// A directory has a revision.
    #[error("a `path` has no revision")]
    RevisionOfPath,
    /// Neither a repository nor a directory is given, or both are.
    #[error("set one of `git` and `path`")]
    Origin,
}

impl Registry {
    /// Reads the registry the fields declare.
    ///
    /// # Errors
    /// They name none, or more than one.
    pub fn declared(fields: Fields, forges: &Forges) -> Result<Self, NotARegistry> {
        let Fields {
            git,
            path,
            branch,
            tag,
            rev,
            version,
            dir,
        } = fields;
        let url = git.map(|url| GitUrl::expand(&url, forges)).transpose()?;
        let revision = Revision::named(branch, tag, rev, version)?;
        let dir = dir
            .map(Inside::try_from)
            .transpose()
            .map_err(|_| NotARegistry::Dir)?;
        match (url, path) {
            (Some(url), None) => Ok(Self::Git(Source { url, revision, dir })),
            (None, Some(_)) if dir.is_some() => Err(NotARegistry::DirOfPath),
            (None, Some(_)) if revision != Revision::Ref(Ref::Default) => {
                Err(NotARegistry::RevisionOfPath)
            }
            (None, Some(path)) => Ok(Self::Path(path.into())),
            (None, None) | (Some(_), Some(_)) => Err(NotARegistry::Origin),
        }
    }
}

/// A registry in a git repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The repository.
    pub url: GitUrl,
    /// What to take of the repository.
    pub revision: Revision,
    /// The registry's directory in the repository; its root when none is named.
    pub dir: Option<Inside>,
}

/// The revision of a repository a registry is taken at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revision {
    /// What a ref names.
    Ref(Ref),
    /// The newest version tag in a range.
    Version(VersionRange),
}

/// What names one commit of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ref {
    /// The head of the repository's default branch.
    Default,
    /// A branch's head.
    Branch(String),
    /// A tag.
    Tag(String),
    /// One commit.
    Commit(Commit),
}

/// Why the fields of a declaration name no revision.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotARevision {
    /// More than one of them is set.
    #[error("set one of `branch`, `tag`, `rev` and `version`")]
    Several,
    /// The commit is none.
    #[error(transparent)]
    Commit(#[from] NotACommit),
    /// The version is no range.
    #[error(transparent)]
    Version(#[from] NotARange),
}

impl Revision {
    /// The revision the fields `branch`, `tag`, `rev` and `version` of a declaration name.
    ///
    /// # Errors
    /// More than one is set, `rev` is no commit's full id, or `version` no range.
    pub fn named(
        branch: Option<String>,
        tag: Option<String>,
        rev: Option<String>,
        version: Option<String>,
    ) -> Result<Self, NotARevision> {
        match (version, branch, tag, rev) {
            (None, branch, tag, rev) => Ok(Self::Ref(Ref::named(branch, tag, rev)?)),
            (Some(range), None, None, None) => Ok(Self::Version(range.parse()?)),
            (Some(_), _, _, _) => Err(NotARevision::Several),
        }
    }
}

impl Ref {
    /// The ref the fields `branch`, `tag` and `rev` of a declaration name.
    ///
    /// # Errors
    /// More than one is set, or `rev` is no commit's full id.
    pub fn named(
        branch: Option<String>,
        tag: Option<String>,
        rev: Option<String>,
    ) -> Result<Self, NotARevision> {
        match (branch, tag, rev) {
            (None, None, None) => Ok(Self::Default),
            (Some(branch), None, None) => Ok(Self::Branch(branch)),
            (None, Some(tag), None) => Ok(Self::Tag(tag)),
            (None, None, Some(rev)) => Ok(Self::Commit(rev.parse()?)),
            _ => Err(NotARevision::Several),
        }
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ref(named) => named.fmt(f),
            Self::Version(range) => write!(f, "version {range}"),
        }
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("the default branch"),
            Self::Branch(name) => write!(f, "branch {name}"),
            Self::Tag(name) => write!(f, "tag {name}"),
            Self::Commit(commit) => write!(f, "rev {commit}"),
        }
    }
}

/// A repository's URL. A forge's short form is the same as the URL it stands for.
#[derive(Debug, Clone)]
pub struct GitUrl {
    written: String,
    url: String,
}

/// The URL of a repository on each forge by the forge's name, with `{path}` where its path goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forges(BTreeMap<String, String>);

/// A text that names no repository.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{text}` is neither a URL nor a forge's short form, as `github:owner/repo`; the forges are {}",
    .forges.join(", ")
)]
pub struct NotAUrl {
    text: String,
    forges: Vec<String>,
}

impl From<BTreeMap<String, String>> for Forges {
    fn from(templates: BTreeMap<String, String>) -> Self {
        Self(templates)
    }
}

impl GitUrl {
    /// Reads a URL, or a forge's short form of one, as `github:srnnkls/loqui`.
    ///
    /// # Errors
    /// The text is no URL and starts with no forge's name.
    pub fn expand(text: &str, forges: &Forges) -> Result<Self, NotAUrl> {
        let Some((forge, path)) = text.split_once(':') else {
            return Ok(text.to_owned().into());
        };
        match forges.0.get(forge) {
            Some(template) if !path.is_empty() && !path.starts_with('/') => Ok(Self {
                written: text.to_owned(),
                url: template.replace("{path}", path),
            }),
            _ if path.starts_with("//") || forge.contains(['.', '@', '/']) => {
                Ok(text.to_owned().into())
            }
            _ => Err(NotAUrl {
                text: text.to_owned(),
                forges: forges.0.keys().map(|name| format!("`{name}:`")).collect(),
            }),
        }
    }

    /// The URL, written out.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }

    /// The URL as written, a forge's short form where that names it.
    #[must_use]
    pub fn as_written(&self) -> &str {
        &self.written
    }

    /// The repository's own name: the last part of the URL's path.
    #[must_use]
    pub fn repository(&self) -> &str {
        let path = self.url.trim_end_matches('/');
        path.rsplit_once(['/', ':'])
            .map_or(path, |(_, name)| name)
            .trim_end_matches(".git")
    }
}

impl From<String> for GitUrl {
    fn from(url: String) -> Self {
        Self {
            written: url.clone(),
            url,
        }
    }
}

impl PartialEq for GitUrl {
    fn eq(&self, other: &Self) -> bool {
        self.url == other.url
    }
}

impl Eq for GitUrl {}

impl PartialOrd for GitUrl {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for GitUrl {
    fn cmp(&self, other: &Self) -> Ordering {
        self.url.cmp(&other.url)
    }
}

impl fmt::Display for GitUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forges() -> Forges {
        let hub = ("hub", "https://hub.example/{path}.git");
        BTreeMap::from([hub].map(|(name, template)| (name.to_owned(), template.to_owned()))).into()
    }

    #[test]
    fn a_forges_short_form_is_written_out() {
        let url = GitUrl::expand("hub:srnnkls/loqui", &forges()).unwrap();
        assert_eq!(url.as_str(), "https://hub.example/srnnkls/loqui.git");
        assert_eq!(url.as_written(), "hub:srnnkls/loqui");
        assert_eq!(url.repository(), "loqui");
        assert_eq!(url, url.as_str().to_owned().into());
    }

    #[test]
    fn a_declaration_names_one_revision() {
        let [a, b] = ["a", "b"].map(|name| Some(name.to_owned()));
        let range = Some("0.3".to_owned());
        assert_eq!(
            Revision::named(a.clone(), None, None, None),
            Ok(Revision::Ref(Ref::Branch("a".to_owned())))
        );
        assert_eq!(
            Revision::named(None, None, None, range.clone()),
            Ok(Revision::Version("0.3".parse().unwrap()))
        );
        for (branch, tag, rev, version) in [
            (a.clone(), b.clone(), None, None),
            (a.clone(), None, None, range.clone()),
            (None, b.clone(), None, range.clone()),
            (None, None, b.clone(), range),
        ] {
            assert_eq!(
                Revision::named(branch, tag, rev, version),
                Err(NotARevision::Several)
            );
        }
        let refused = Revision::named(None, None, b, None).unwrap_err();
        assert_eq!(
            format!("{refused}"),
            "`b` is not a commit id, 40 or 64 hex digits"
        );
        let refused = Revision::named(None, None, None, a).unwrap_err();
        assert!(format!("{refused}").starts_with("`a` is not a version range"));
    }

    #[test]
    fn a_registry_is_a_repository_or_a_directory() {
        let declared = |fields: &[(&str, &str)]| {
            let field = |name| {
                let given = fields.iter().find(|(given, _)| *given == name)?;
                Some(given.1.to_owned())
            };
            let fields = Fields {
                git: field("git"),
                path: field("path"),
                branch: field("branch"),
                tag: field("tag"),
                rev: field("rev"),
                version: field("version"),
                dir: field("dir"),
            };
            Registry::declared(fields, &forges())
        };
        assert_eq!(
            declared(&[("git", "hub:a/b"), ("tag", "v1"), ("dir", "core")]),
            Ok(Registry::Git(Source {
                url: "https://hub.example/a/b.git".to_owned().into(),
                revision: Revision::Ref(Ref::Tag("v1".to_owned())),
                dir: Some("core".to_owned().try_into().unwrap()),
            }))
        );
        assert_eq!(
            declared(&[("path", "../b/")]),
            Ok(Registry::Path("../b".into()))
        );
        for (fields, why) in [
            (&[][..], NotARegistry::Origin),
            (&[("git", "/b"), ("path", "b")], NotARegistry::Origin),
            (&[("git", "/b"), ("dir", "../c")], NotARegistry::Dir),
            (&[("path", "b"), ("dir", "c")], NotARegistry::DirOfPath),
            (
                &[("path", "b"), ("tag", "v1")],
                NotARegistry::RevisionOfPath,
            ),
            (
                &[("path", "b"), ("version", "0.3")],
                NotARegistry::RevisionOfPath,
            ),
        ] {
            assert_eq!(declared(fields), Err(why), "{fields:?}");
        }
    }

    #[test]
    fn a_url_stays_as_written() {
        for url in [
            "https://example.com/loqui",
            "git@example.com:srnnkls/loqui.git",
            "/srv/git/loqui",
            "file:///srv/git/loqui",
        ] {
            assert_eq!(GitUrl::expand(url, &forges()).unwrap().as_str(), url);
        }
    }

    #[test]
    fn an_unknown_forge_is_refused_with_the_known_ones() {
        for text in ["tea:srnnkls/loqui", "hub:", "hub:/srnnkls/loqui"] {
            let error = GitUrl::expand(text, &forges()).unwrap_err();
            assert_eq!(
                format!("{error}"),
                format!(
                    "`{text}` is neither a URL nor a forge's short form, as `github:owner/repo`; \
                     the forges are `hub:`"
                )
            );
        }
    }
}
