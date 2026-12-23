//! Where a registry comes from.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::{Commit, Inside, LocalPath, NotACommit};

/// Where a registry comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registry {
    /// A git repository.
    Git(Source),
    /// A directory of this machine, or of the repository its declaration lies in.
    Path(LocalPath),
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
    #[error("set one of `branch`, `tag` and `rev`")]
    Several,
    /// The commit is none.
    #[error(transparent)]
    Commit(#[from] NotACommit),
}

impl Revision {
    /// The revision the fields `branch`, `tag` and `rev` of a declaration name.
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
            Self::Default => f.write_str("the default branch"),
            Self::Branch(name) => write!(f, "branch {name}"),
            Self::Tag(name) => write!(f, "tag {name}"),
            Self::Commit(commit) => write!(f, "rev {commit}"),
        }
    }
}

/// A repository's URL, written out.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitUrl(String);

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

impl FromIterator<(String, String)> for Forges {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(templates: I) -> Self {
        Self(templates.into_iter().collect())
    }
}

impl GitUrl {
    /// Reads a URL, writing out a forge's short form, as `github:srnnkls/loqui`.
    ///
    /// # Errors
    /// The text is no URL and starts with no forge's name.
    pub fn expand(text: &str, forges: &Forges) -> Result<Self, NotAUrl> {
        let Some((forge, path)) = text.split_once(':') else {
            return Ok(Self(text.to_owned()));
        };
        match forges.0.get(forge) {
            Some(template) if !path.is_empty() && !path.starts_with('/') => {
                Ok(Self(template.replace("{path}", path)))
            }
            _ if path.starts_with("//") || forge.contains(['.', '@', '/']) => {
                Ok(Self(text.to_owned()))
            }
            _ => Err(NotAUrl {
                text: text.to_owned(),
                forges: forges.0.keys().map(|name| format!("`{name}:`")).collect(),
            }),
        }
    }

    /// The URL as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The repository's own name: the last part of the URL's path.
    #[must_use]
    pub fn repository(&self) -> &str {
        let path = self.0.trim_end_matches('/');
        path.rsplit_once(['/', ':'])
            .map_or(path, |(_, name)| name)
            .trim_end_matches(".git")
    }
}

impl From<String> for GitUrl {
    fn from(written_out: String) -> Self {
        Self(written_out)
    }
}

impl fmt::Display for GitUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forges() -> Forges {
        [("hub", "https://hub.example/{path}.git")]
            .map(|(name, template)| (name.to_owned(), template.to_owned()))
            .into_iter()
            .collect()
    }

    #[test]
    fn a_forges_short_form_is_written_out() {
        let url = GitUrl::expand("hub:srnnkls/loqui", &forges()).unwrap();
        assert_eq!(url.as_str(), "https://hub.example/srnnkls/loqui.git");
        assert_eq!(url.repository(), "loqui");
    }

    #[test]
    fn a_declaration_names_one_revision() {
        let [a, b] = ["a", "b"].map(|name| Some(name.to_owned()));
        assert_eq!(
            Revision::named(a.clone(), None, None),
            Ok(Revision::Branch("a".to_owned()))
        );
        assert_eq!(
            Revision::named(a, b.clone(), None),
            Err(NotARevision::Several)
        );
        let refused = Revision::named(None, None, b).unwrap_err();
        assert_eq!(
            format!("{refused}"),
            "`b` is not a commit id, 40 or 64 hex digits"
        );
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
