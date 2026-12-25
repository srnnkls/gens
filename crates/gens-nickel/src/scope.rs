//! What the names in a package's `outputs` stand for, as Nickel scopes them.

use std::collections::{BTreeMap, BTreeSet};

use gens_project::FieldPath;
use nickel_lang_core::ast::pattern::Pattern;
use nickel_lang_core::ast::pattern::bindings::Bindings as _;
use nickel_lang_core::ast::record::Record;
use nickel_lang_core::ast::{Ast, LetBinding, Node};
use nickel_lang_core::traverse::{TraverseAlloc as _, TraverseControl};

use crate::nickel;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Meaning {
    Field(FieldPath),
    ComputedFrom(BTreeSet<FieldPath>),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Scope(BTreeMap<String, Meaning>);

impl Scope {
    pub(crate) fn of_packages(packages: &BTreeSet<String>) -> Self {
        let named = |name: &String| (name.clone(), Meaning::Field(FieldPath::top(name)));
        Self(packages.iter().map(named).collect())
    }

    pub(crate) fn inside_package(&self, package: &str, record: &Record<'_>) -> Self {
        let package = FieldPath::top(package);
        self.with(field_names(record).map(|name| {
            let own = Meaning::Field(package.child(&name));
            (name, own)
        }))
    }

    pub(crate) fn inside_record(&self, record: &Record<'_>) -> Self {
        self.hiding(field_names(record))
    }

    pub(crate) fn inside_let(&self, bindings: &[LetBinding<'_>], recursive: bool) -> Self {
        if recursive {
            let names = || bindings.iter().flat_map(|binding| bound(&binding.pattern));
            let values = self.hiding(names());
            let read = bindings
                .iter()
                .flat_map(|binding| values.reads(&binding.value))
                .collect();
            let together = Meaning::ComputedFrom(read);
            return self.with(names().map(|name| (name, together.clone())));
        }
        self.with(bindings.iter().flat_map(|binding| {
            let alias = binding
                .pattern
                .try_as_any()
                .and_then(|_| self.meaning(&nickel::accessed(&binding.value)?));
            let meaning =
                alias.unwrap_or_else(|| Meaning::ComputedFrom(self.reads(&binding.value)));
            bound(&binding.pattern)
                .into_iter()
                .map(move |name| (name, meaning.clone()))
        }))
    }

    /// Nothing for a name bound outside the package's own record that is no package.
    pub(crate) fn meaning(&self, path: &FieldPath) -> Option<Meaning> {
        Some(match self.0.get(path.first())? {
            Meaning::Field(field) => Meaning::Field(
                path.names()
                    .skip(1)
                    .fold(field.clone(), |field, name| field.child(name)),
            ),
            computed @ Meaning::ComputedFrom(_) => computed.clone(),
        })
    }

    pub(crate) fn reads(&self, ast: &Ast<'_>) -> BTreeSet<FieldPath> {
        let mut read = BTreeSet::new();
        ast.traverse_ref(
            &mut |node: &Ast<'_>, scope: &Self| -> TraverseControl<Self, ()> {
                if let Some(path) = nickel::accessed(node) {
                    read.extend(scope.read_at(&path));
                    return TraverseControl::SkipBranch;
                }
                match &node.node {
                    Node::Let {
                        bindings,
                        body,
                        rec,
                    } => {
                        read.extend(scope.inside_let(bindings, *rec).reads(body));
                        TraverseControl::SkipBranch
                    }
                    Node::Fun { args, .. } => {
                        let inside = scope.hiding(args.iter().flat_map(bound));
                        TraverseControl::ContinueWithScope(inside)
                    }
                    Node::Match(matched) => {
                        for branch in matched.branches {
                            let inside = scope.hiding(bound(&branch.pattern));
                            let parts = branch.guard.iter().chain([&branch.body]);
                            read.extend(parts.flat_map(|part| inside.reads(part)));
                        }
                        TraverseControl::SkipBranch
                    }
                    Node::Record(record) => {
                        for include in record.includes {
                            read.extend(scope.read_at(&FieldPath::top(include.ident.label())));
                        }
                        TraverseControl::ContinueWithScope(scope.inside_record(record))
                    }
                    _ => TraverseControl::Continue,
                }
            },
            self,
        );
        read
    }

    fn read_at(&self, path: &FieldPath) -> BTreeSet<FieldPath> {
        match self.meaning(path) {
            Some(Meaning::Field(field)) if !field.is_top_level() => [field].into(),
            Some(Meaning::ComputedFrom(read)) => read,
            Some(Meaning::Field(_)) | None => BTreeSet::new(),
        }
    }

    fn hiding(&self, names: impl IntoIterator<Item = String>) -> Self {
        let hidden = |name| (name, Meaning::ComputedFrom(BTreeSet::new()));
        self.with(names.into_iter().map(hidden))
    }

    fn with(&self, names: impl IntoIterator<Item = (String, Meaning)>) -> Self {
        let mut scope = self.clone();
        scope.0.extend(names);
        scope
    }
}

fn field_names(record: &Record<'_>) -> impl Iterator<Item = String> {
    record
        .field_defs
        .iter()
        .filter_map(|def| def.path.first()?.try_as_ident())
        .map(|name| name.label().to_owned())
}

fn bound(pattern: &Pattern<'_>) -> Vec<String> {
    let bindings = pattern.bindings().into_iter();
    bindings
        .map(|binding| binding.id.label().to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::nickel::Nickel;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn read_in_hk(expression: &str) -> crate::error::Result<Vec<String>> {
        let packages = ["cargo", "hk"].map(str::to_owned).into();
        let hk = "{ gate = 1, hooks.x = 1, mise = 1 }".to_owned();
        let mut nickel = Nickel::default();
        let scope = nickel.parse_text(Path::new("/p/part.ncl"), hk, |ast| match &ast.node {
            Node::Record(record) => Scope::of_packages(&packages).inside_package("hk", record),
            _ => Scope::default(),
        })?;
        let reads = |ast: &Ast<'_>| scope.reads(ast).iter().map(FieldPath::to_string).collect();
        nickel.parse_text(Path::new("/p/x.ncl"), expression.to_owned(), reads)
    }

    #[test]
    fn a_name_stands_for_what_binds_it_nearest() -> TestResult {
        for (expression, expected) in [
            (
                "f mise.tools cargo.lints std.x",
                &["cargo.lints", "hk.mise.tools"][..],
            ),
            ("cargo", &[]),
            ("let a = hooks.x in f a", &["hk.hooks.x"]),
            ("let a = f hooks gate in \"%{a}\"", &["hk.gate", "hk.hooks"]),
            ("let gate = hooks in gate", &["hk.hooks"]),
            ("let { x, .. } = hooks in x", &["hk.hooks"]),
            ("let rec a = f b, b = f gate a in a", &["hk.gate"]),
            ("fun hooks => f hooks gate", &["hk.gate"]),
            ("{ gate = 1, a = gate }", &[]),
            ("{ include gate, a = hooks }", &["hk.gate", "hk.hooks"]),
            (
                "mise |> match { 'A gate => gate, _ => hooks }",
                &["hk.hooks", "hk.mise"],
            ),
        ] {
            assert_eq!(read_in_hk(expression)?, expected, "{expression}");
        }
        Ok(())
    }
}
