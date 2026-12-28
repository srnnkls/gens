//! The text of a project's `gens.ncl`: what `gens init` makes of the one the project holds. A
//! registry is found only through `let` bodies and `&`, so a package appended as `& loqui.python`
//! is merged at the top level.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;
use core::ops::Range;

use gens_registries::{Ref, Registry, RegistryName, Revision};

use crate::captured::Captured;
use crate::entry::Entry;
use crate::nickel::{field_name, string};
use crate::path::FieldPath;
use crate::term::{Overlaps, Settings, Term};

/// What a `gens.ncl` declares and merges at its top level.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TopLevel {
    /// The registries it declares.
    pub declared: BTreeMap<RegistryName, Registry>,
    /// The names it binds to a registry, as `let loqui = import loqui in`.
    pub imported: BTreeSet<RegistryName>,
    /// The packages it merges by name.
    pub merged: BTreeSet<Entry>,
}

/// A registry's name that `import` takes as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportName(RegistryName);

/// A name `import` takes only in quotes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is no registry name: `import {0}` needs an identifier")]
pub struct NotImportable(RegistryName);

impl ImportName {
    /// The name.
    #[must_use]
    pub fn name(&self) -> &RegistryName {
        &self.0
    }
}

impl TryFrom<RegistryName> for ImportName {
    type Error = NotImportable;

    fn try_from(name: RegistryName) -> Result<Self, NotImportable> {
        if field_name(name.as_str()) == name.as_str() {
            Ok(Self(name))
        } else {
            Err(NotImportable(name))
        }
    }
}

/// A registry `gens init` is told to declare, by the name its manifest gives it.
#[derive(Debug, Clone)]
pub struct Named {
    /// Its name.
    pub name: ImportName,
    /// Where it comes from.
    pub registry: Registry,
}

/// Why `gens init` cannot write a `gens.ncl`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InitError {
    /// There is no `gens.ncl`, and no registry to start one with.
    #[error("the project holds no gens.ncl yet; declare its registry with --git or --path")]
    NoRegistry,
    /// A package of a registry a new `gens.ncl` would not declare.
    #[error("{0}: gens.ncl would declare no registry {name}", name = .0.registry())]
    Elsewhere(Entry),
    /// The registry to declare is missing from a `gens.ncl` there is.
    #[error(
        "gens.ncl declares no registry {0}; declare it there, or init without --git and --path"
    )]
    Undeclared(RegistryName),
    /// `gens.ncl` takes the registry from elsewhere.
    #[error("gens.ncl declares registry {0} differently; change it there")]
    Differs(RegistryName),
    /// A package of a registry `gens.ncl` does not declare or bind.
    #[error(
        "{0}: gens.ncl imports no registry {name}; declare it under `registries` and bind it with \
         `let {name} = import {name} in`",
        name = .0.registry()
    )]
    NotImported(Entry),
}

/// A value set twice, or inside another one set.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("--set {0}: set twice, or inside another value set")]
pub struct SetTwice(String);

/// A value to fill again lies at no place in the text of `gens.ncl`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("gens.ncl holds no value at bytes {} to {}; this is a bug in gens", .0.start, .0.end)]
pub struct Misplaced(Range<usize>);

/// The `gens.ncl` a project holds, without the values `gens init` fills again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleared {
    held: String,
    text: String,
}

impl Cleared {
    /// The text a project holds without the fields at `spans`, each with the comma after it and,
    /// when it is alone on its line, with the line.
    ///
    /// # Errors
    /// The text holds no characters at one of the spans.
    pub fn new(held: String, mut spans: Vec<Range<usize>>) -> Result<Self, Misplaced> {
        spans.sort_unstable_by_key(|span| (span.start, Reverse(span.end)));
        spans.dedup_by(|span, around| span.start < around.end);
        let mut text = held.clone();
        for span in spans.into_iter().rev() {
            let (Some(before), Some(_), Some(after)) = (
                text.get(..span.start),
                text.get(span.clone()),
                text.get(span.end..),
            ) else {
                return Err(Misplaced(span));
            };
            let after = after.trim_start_matches([',', ' ']);
            text = match after.strip_prefix('\n') {
                Some(next) => {
                    let before = before.trim_end_matches([' ', '\t']);
                    let alone = before.is_empty() || before.ends_with('\n');
                    format!("{before}{}", if alone { next } else { after })
                }
                None => format!("{before}{after}"),
            };
        }
        Ok(Self { held, text })
    }

    /// What is left of the text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// A project's `gens.ncl` as `gens init` rewrites it.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    /// The text the project holds, if any.
    held: Option<String>,
    /// The text up to the values set.
    base: String,
    settings: Settings,
}

impl Draft {
    /// A new project's: the oldest gens it allows, its registry and the packages it merges.
    ///
    /// # Errors
    /// There is no registry to declare, or a package comes from another one.
    pub fn new(gens: &str, registry: Option<&Named>, entries: &[Entry]) -> Result<Self, InitError> {
        let Named { name, registry } = registry.ok_or(InitError::NoRegistry)?;
        let name = name.name();
        if let Some(entry) = entries.iter().find(|entry| entry.registry() != name) {
            return Err(InitError::Elsewhere(entry.clone()));
        }
        let fields = written(registry)
            .map(|(field, value)| format!("      {field} = {},\n", string(value)))
            .collect::<Vec<_>>()
            .concat();
        let gens = string(gens);
        let merges = merges(entries);
        Ok(Self {
            held: None,
            base: format!(
                "let {name} = import {name} in\n{{\n  gens = {gens},\n  registries = {{\n    \
                 {name} = {{\n{fields}    }},\n  }},\n}}\n{merges}\n"
            ),
            settings: Settings::default(),
        })
    }

    /// The one a project holds, merging the packages its top level does not merge yet.
    ///
    /// # Errors
    /// It declares `registry` differently or not at all, or lacks the registry of a package.
    pub fn of(
        Cleared { held, text }: Cleared,
        top: &TopLevel,
        registry: Option<&Named>,
        entries: &[Entry],
    ) -> Result<Self, InitError> {
        if let Some(Named { name, registry }) = registry {
            match top.declared.get(name.name()) {
                None => return Err(InitError::Undeclared(name.name().clone())),
                Some(declared) if declared != registry => {
                    return Err(InitError::Differs(name.name().clone()));
                }
                Some(_) => {}
            }
        }
        if let Some(entry) = entries.iter().find(|entry| {
            !(top.declared.contains_key(entry.registry())
                && top.imported.contains(entry.registry()))
        }) {
            return Err(InitError::NotImported(entry.clone()));
        }
        let mut missing: Vec<Entry> = Vec::new();
        for entry in entries {
            if !top.merged.contains(entry) && !missing.contains(entry) {
                missing.push(entry.clone());
            }
        }
        let base = if missing.is_empty() {
            text
        } else {
            format!("{}\n{}\n", text.trim_end(), merges(&missing))
        };
        Ok(Self {
            held: Some(held),
            base,
            settings: Settings::default(),
        })
    }

    /// Sets the value at a path.
    ///
    /// # Errors
    /// The path is set already, or lies inside a value set, or around one.
    pub fn set(&mut self, path: FieldPath, value: Term) -> Result<(), SetTwice> {
        let dotted = path.dotted();
        self.settings
            .set(path, value)
            .map_err(|Overlaps| SetTwice(dotted))
    }

    /// Sets the values `gens init` filled.
    ///
    /// # Errors
    /// One is set already.
    pub fn fill(&mut self, captured: &[Captured]) -> Result<(), SetTwice> {
        captured
            .iter()
            .try_for_each(|captured| self.set(captured.path.clone(), captured.value.clone()))
    }

    /// The text to write; none when the project holds it already.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        let text = if self.settings.is_empty() {
            self.base.clone()
        } else {
            merged(&self.base, &self.settings)
        };
        (self.held.as_ref() != Some(&text)).then_some(text)
    }
}

/// The text of a `gens.ncl` with a record of values merged after it.
#[must_use]
pub fn merged(text: &str, settings: &Settings) -> String {
    format!("{}\n& {settings}\n", text.trim_end())
}

/// The fields declaring a registry, as it was given.
fn written(registry: &Registry) -> impl Iterator<Item = (&'static str, &str)> {
    let fields = match registry {
        Registry::Path(path) => [Some(("path", path.as_str())), None, None],
        Registry::Git(source) => {
            let revision = match &source.revision {
                Revision::Ref(Ref::Default) => None,
                Revision::Ref(Ref::Branch(name)) => Some(("branch", name.as_str())),
                Revision::Ref(Ref::Tag(name)) => Some(("tag", name.as_str())),
                Revision::Ref(Ref::Commit(commit)) => Some(("rev", commit.as_str())),
                Revision::Version(range) => Some(("version", range.as_str())),
            };
            let dir = source.dir.as_ref().map(|dir| ("dir", dir.as_str()));
            [Some(("git", source.url.as_written())), revision, dir]
        }
    };
    fields.into_iter().flatten()
}

fn merges(entries: &[Entry]) -> String {
    entries
        .iter()
        .map(|entry| format!("& {entry}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;
    use alloc::string::ToString as _;
    use alloc::vec;

    use crate::term::Term;
    use gens_registries::Source;

    use super::*;

    const HELD: &str = "let tools = import tools in\n{ registries.tools.path = \"../tools\" }\n& tools.format\n& {\n  format.width = 80, format.tabs = true,\n  format.keep = 1,\n}\n\n";

    fn named(name: &str, registry: Registry) -> Named {
        Named {
            name: RegistryName::from(name).try_into().unwrap(),
            registry,
        }
    }

    fn tools() -> Named {
        named("tools", Registry::Path("../tools/".into()))
    }

    fn top() -> TopLevel {
        TopLevel {
            declared: [("tools".into(), Registry::Path("../tools".into()))].into(),
            imported: ["tools".into()].into(),
            merged: [Entry::of("tools".into(), "format")].into(),
        }
    }

    fn held(spans: Vec<Range<usize>>) -> Cleared {
        Cleared::new(HELD.to_owned(), spans).unwrap()
    }

    fn at(field: &str) -> Range<usize> {
        let start = HELD.find(field).unwrap();
        start..start + field.len()
    }

    #[test]
    fn a_new_gens_ncl_declares_its_registry_as_it_was_given() {
        let source = Source {
            url: "https://example.com/tools".to_owned().into(),
            revision: Revision::Ref(Ref::Tag("v\"1\"".to_owned())),
            dir: Some("in/core".to_owned().try_into().unwrap()),
        };
        let entries = ["format", "my lint"].map(|key| Entry::of("tools".into(), key));
        let draft = Draft::new(
            "0.4.3",
            Some(&named("tools", Registry::Git(source))),
            &entries,
        );
        assert_eq!(
            draft.unwrap().text().unwrap(),
            r#"let tools = import tools in
{
  gens = "0.4.3",
  registries = {
    tools = {
      git = "https://example.com/tools",
      tag = "v\"1\"",
      dir = "in/core",
    },
  },
}
& tools.format
& tools."my lint"
"#
        );
    }

    #[test]
    fn a_registry_is_declared_with_its_range_as_given() {
        let source = |range: &str| Source {
            url: "https://example.com/tools".to_owned().into(),
            revision: Revision::Version(range.parse().unwrap()),
            dir: None,
        };
        let given = named("tools", Registry::Git(source(">=0.2, <0.4")));
        let draft = Draft::new("0.6.0", Some(&given), &[]).unwrap();
        let text = draft.text().unwrap();
        assert!(
            text.contains("      version = \">=0.2, <0.4\",\n"),
            "{text}"
        );

        let declared = TopLevel {
            declared: [("tools".into(), Registry::Git(source("0.2")))].into(),
            ..top()
        };
        assert_eq!(
            Draft::of(held(Vec::new()), &declared, Some(&given), &[]),
            Err(InitError::Differs("tools".into()))
        );
    }

    #[test]
    fn a_new_gens_ncl_needs_the_registry_of_its_packages() {
        let entries = [Entry::of("loqui".into(), "rust")];
        assert_eq!(
            Draft::new("0.4.3", None, &entries),
            Err(InitError::NoRegistry)
        );
        assert_eq!(
            Draft::new("0.4.3", Some(&tools()), &entries)
                .unwrap_err()
                .to_string(),
            "loqui.rust: gens.ncl would declare no registry loqui"
        );
    }

    #[test]
    fn only_the_packages_not_merged_yet_are_appended_once() {
        let entries = ["format", "taplo", "taplo"].map(|key| Entry::of("tools".into(), key));
        let draft = Draft::of(held(Vec::new()), &top(), Some(&tools()), &entries).unwrap();
        assert_eq!(
            draft.text().unwrap(),
            format!("{}\n& tools.taplo\n", HELD.trim_end())
        );
        let draft = Draft::of(held(Vec::new()), &top(), None, &entries[..1]).unwrap();
        assert_eq!(draft.text(), None);
    }

    #[test]
    fn a_registry_must_be_declared_as_given_and_bound() {
        let refused = |top: &TopLevel, registry: Option<&Named>, entry: &str| {
            let entries = [entry.parse::<FieldPath>().ok().and_then(Entry::at).unwrap()];
            Draft::of(held(Vec::new()), top, registry, &entries).unwrap_err()
        };
        let elsewhere = named("tools", Registry::Path("../elsewhere".into()));
        assert_eq!(
            refused(&top(), Some(&elsewhere), "tools.format"),
            InitError::Differs("tools".into())
        );
        let loqui = named("loqui", Registry::Path("../tools".into()));
        assert_eq!(
            refused(&top(), Some(&loqui), "loqui.rust"),
            InitError::Undeclared("loqui".into())
        );
        let unbound = TopLevel {
            imported: BTreeSet::new(),
            ..top()
        };
        assert_eq!(
            refused(&unbound, None, "tools.format").to_string(),
            "tools.format: gens.ncl imports no registry tools; declare it under `registries` and \
             bind it with `let tools = import tools in`"
        );
    }

    #[test]
    fn values_filled_again_leave_their_lines_and_come_back_in_one_record() {
        let spans = vec![at("format.width = 80"), at("format.keep = 1")];
        let mut draft = Draft::of(held(spans), &top(), None, &[]).unwrap();
        let cut = "let tools = import tools in\n{ registries.tools.path = \"../tools\" }\n& tools.format\n& {\n  format.tabs = true,\n}\n\n";
        assert_eq!(draft.text().as_deref(), Some(cut));
        let path: FieldPath = "format.width".parse().unwrap();
        draft.set(path.clone(), Term::Integer(90)).unwrap();
        assert_eq!(
            draft.text().unwrap(),
            format!(
                "{}\n& {{\n  format = {{\n    width = 90,\n  }},\n}}\n",
                cut.trim_end()
            )
        );
        assert_eq!(
            draft.set(path, Term::Integer(91)).unwrap_err().to_string(),
            "--set format.width: set twice, or inside another value set"
        );
    }

    #[test]
    fn a_value_filled_again_takes_its_line_along_only_when_alone_on_it() {
        let (width, tabs) = (at("format.width = 80"), at("format.tabs = true"));
        for (spans, left) in [
            (
                vec![tabs.clone()],
                "& {\n  format.width = 80,\n  format.keep = 1,\n}\n",
            ),
            (vec![width, tabs], "& {\n  format.keep = 1,\n}\n"),
        ] {
            let cleared = held(spans);
            assert!(cleared.text().contains(left), "{}", cleared.text());
        }
    }

    #[test]
    fn a_value_filled_again_twice_or_inside_another_leaves_once() {
        let record = at("{\n  format.width = 80, format.tabs = true,\n  format.keep = 1,\n}");
        let cut = |spans| held(spans).text().to_owned();
        assert_eq!(
            cut(vec![at("format.keep = 1"), at("format.keep = 1")]),
            cut(vec![at("format.keep = 1")])
        );
        let around = cut(vec![record.clone()]);
        for inside in ["{\n", "format.width = 80", "format.tabs = true", "80"] {
            assert_eq!(cut(vec![at(inside), record.clone()]), around, "{inside}");
        }
    }

    #[test]
    fn a_value_the_text_does_not_hold_is_not_filled_again() {
        let text = "{ name = \"ü\" }";
        let inside_a_character = text.find('ü').unwrap() + 1;
        for (start, end) in [
            (2, text.len() + 1),
            (2, inside_a_character),
            (inside_a_character, text.len()),
            (4, 2),
        ] {
            let misplaced = Range { start, end };
            let cleared = Cleared::new(text.to_owned(), vec![0..1, misplaced.clone()]);
            assert_eq!(cleared, Err(Misplaced(misplaced)));
        }
    }

    #[test]
    fn a_registry_is_named_as_import_takes_it() {
        for name in ["loqui", "_my-tools", "a1"] {
            assert!(ImportName::try_from(RegistryName::from(name)).is_ok());
        }
        for name in ["my tools", "default", "1a", ""] {
            assert!(ImportName::try_from(RegistryName::from(name)).is_err());
        }
    }
}
