//! Where an editor shows the errors of evaluating a project.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use gens_outputs::{Definition, ProjectFile, UnitPath};
use gens_registries::FilePath;

use crate::position::{Encoding, Lines, Place, Range};
use crate::report::{Finding, Label, Raised, Report, Role, Severity, SourceFile};

/// A message at a range of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The range.
    pub range: Range,
    /// How severe it is.
    pub severity: Severity,
    /// The message.
    pub message: String,
    /// Other places it has to do with.
    pub related: Vec<Related>,
}

/// A place a diagnostic has to do with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// The place.
    pub place: Place,
    /// What it has to do with it, empty for nothing.
    pub message: String,
}

/// Why a project does not evaluate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// An error that knows its places.
    Reported(Report),
    /// Any other, as printed.
    Said(String),
}

impl Failure {
    pub(crate) fn text(self) -> String {
        match self {
            Self::Reported(report) => report.text,
            Self::Said(text) => text,
        }
    }
}

/// A unit a layout refuses to write now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The file.
    pub file: ProjectFile,
    /// The unit.
    pub unit: UnitPath,
    /// The reason the layout gives.
    pub reason: String,
}

/// Diagnostics by the file they are shown in.
pub(crate) type Placed = BTreeMap<FilePath, Vec<Diagnostic>>;

/// Places the errors of one evaluation of a project. Nickel's language server reports the parse
/// and type errors of `gens.ncl` itself and of every open file; gens reports the rest, at the
/// places they point at, and atop `gens.ncl` when none of those is `gens.ncl` or open.
pub(crate) struct Placing<'d> {
    pub(crate) declaration: &'d FilePath,
    /// The unsaved text of the Nickel files the editor holds.
    pub(crate) drafts: &'d BTreeMap<FilePath, String>,
    pub(crate) encoding: Encoding,
}

impl Placing<'_> {
    pub(crate) fn failure(&self, failure: &Failure) -> Placed {
        let mut placed = Placed::new();
        match failure {
            Failure::Reported(report) => self.reported(report, &mut placed),
            Failure::Said(text) => self.atop(&mut placed, text.clone(), Vec::new()),
        }
        placed
    }

    fn reported(&self, report: &Report, placed: &mut Placed) {
        if report.raised == Raised::LoadingDeclaration {
            return;
        }
        for finding in &report.findings {
            let files = match report.raised {
                Raised::Evaluating => finding.files(),
                Raised::Loading | Raised::LoadingDeclaration => Vec::new(),
            };
            for file in &files {
                let there = placed.entry(file.path.clone()).or_default();
                there.extend(self.found(finding, file));
            }
            if !files.iter().any(|file| self.shown(&file.path)) {
                let message = if finding.message.is_empty() {
                    report.text.clone()
                } else {
                    finding.said()
                };
                self.atop(placed, message, self.related(&finding.labels));
            }
        }
    }

    /// What a finding says in one file: its message at the first primary place there, or else at
    /// the first, related to its places in other files; and a hint at each place that says
    /// something of its own.
    fn found(&self, finding: &Finding, file: &SourceFile) -> Vec<Diagnostic> {
        let (here, elsewhere): (Vec<&Label>, Vec<&Label>) =
            finding.labels.iter().partition(|label| label.file == *file);
        let lines = Lines::new(&file.text);
        let range = |label: &Label| lines.range(&label.span, self.encoding);
        let primary = here.iter().find(|label| label.role == Role::Primary);
        let message = primary
            .or(here.first())
            .filter(|_| !finding.message.is_empty())
            .map(|label| Diagnostic {
                range: range(label),
                severity: finding.severity,
                message: finding.said(),
                related: self.related(elsewhere),
            });
        let hints = here
            .iter()
            .filter(|label| !label.message.is_empty())
            .map(|label| Diagnostic {
                range: range(label),
                severity: Severity::Hint,
                message: label.message.clone(),
                related: Vec::new(),
            });
        message.into_iter().chain(hints).collect()
    }

    fn related<'l>(&self, labels: impl IntoIterator<Item = &'l Label>) -> Vec<Related> {
        let related = labels.into_iter().map(|label| Related {
            place: Place {
                file: label.file.path.clone(),
                range: Lines::new(&label.file.text).range(&label.span, self.encoding),
            },
            message: label.message.clone(),
        });
        related.collect()
    }

    /// Places a refusal at the value refused, written at `at` in a file holding a text.
    pub(crate) fn refused(
        &self,
        placed: &mut Placed,
        refused: Refused,
        at: Option<(&Definition, &str)>,
    ) {
        let Refused { file, unit, reason } = refused;
        let message = format!("{file}#{unit}: {reason}");
        let Some((defined, text)) = at else {
            return self.atop(placed, message, Vec::new());
        };
        let range = Lines::new(text).range(&defined.span, self.encoding);
        if !self.shown(&defined.file) {
            let place = Place {
                file: defined.file.clone(),
                range,
            };
            let related = Related {
                place,
                message: reason,
            };
            self.atop(placed, message.clone(), vec![related]);
        }
        let there = placed.entry(defined.file.clone()).or_default();
        there.push(error(range, message, Vec::new()));
    }

    /// Whether a diagnostic shown in a file is in sight: the file is `gens.ncl` or open.
    fn shown(&self, path: &FilePath) -> bool {
        path == self.declaration || self.drafts.contains_key(path)
    }

    fn atop(&self, placed: &mut Placed, message: String, related: Vec<Related>) {
        let atop = placed.entry(self.declaration.clone()).or_default();
        atop.push(error(Range::default(), message, related));
    }
}

fn error(range: Range, message: String, related: Vec<Related>) -> Diagnostic {
    Diagnostic {
        range,
        severity: Severity::Error,
        message,
        related,
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;

    use super::*;
    use crate::fixture::source;
    use crate::position::Position;

    const DECLARED: &str = "/project/gens.ncl";
    const OTHER: &str = "/project/other.ncl";

    /// What a message says at the first `marker` of a file's `text`.
    fn label(role: Role, (path, text, marker): (&str, &str, &str), message: &str) -> Label {
        let start = text.find(marker).unwrap();
        Label {
            role,
            file: SourceFile {
                path: source(path),
                text: text.into(),
            },
            span: start..start + marker.len(),
            message: message.to_owned(),
        }
    }

    fn report(raised: Raised, message: &str, labels: Vec<Label>) -> Failure {
        let finding = Finding {
            severity: Severity::Error,
            message: message.to_owned(),
            notes: Vec::new(),
            labels,
        };
        Failure::Reported(Report {
            text: "rendered".to_owned(),
            raised,
            findings: vec![finding],
        })
    }

    fn placed(encoding: Encoding, open: &[&str], failure: &Failure) -> Placed {
        let drafts = open.iter().map(|file| (source(file), String::new()));
        let placing = Placing {
            declaration: &source(DECLARED),
            drafts: &drafts.collect(),
            encoding,
        };
        placing.failure(failure)
    }

    fn range(line: u32, from: u32, to: u32) -> Range {
        let at = |character| Position { line, character };
        Range {
            start: at(from),
            end: at(to),
        }
    }

    fn message(range: Range, severity: Severity, message: &str) -> Diagnostic {
        Diagnostic {
            range,
            severity,
            message: message.to_owned(),
            related: Vec::new(),
        }
    }

    #[test]
    fn an_evaluation_error_lands_where_it_points() {
        let text = "{\n  \"😀\" = 1 + x }";
        let labels = vec![label(Role::Primary, (DECLARED, text, "1 + x"), "")];
        let failure = report(Raised::Evaluating, "no number", labels);
        for (encoding, from) in [(Encoding::Utf16, 9), (Encoding::Utf8, 11)] {
            let there = message(range(1, from, from + 5), Severity::Error, "no number");
            let expected = Placed::from([(source(DECLARED), vec![there])]);
            assert_eq!(placed(encoding, &[], &failure), expected);
        }
    }

    #[test]
    fn a_message_lies_at_its_first_primary_place_and_hints_at_the_others() {
        let text = "{ a = 1, b = a }";
        let labels = vec![
            label(Role::Secondary, (DECLARED, text, "1"), "defined here"),
            label(Role::Primary, (DECLARED, text, "b"), ""),
        ];
        let failure = report(Raised::Evaluating, "no string", labels);
        let there = vec![
            message(range(0, 9, 10), Severity::Error, "no string"),
            message(range(0, 6, 7), Severity::Hint, "defined here"),
        ];
        let expected = Placed::from([(source(DECLARED), there)]);
        assert_eq!(placed(Encoding::Utf16, &[], &failure), expected);
    }

    #[test]
    fn a_finding_without_a_message_only_hints() {
        let labels = vec![label(Role::Primary, (DECLARED, "{ a }", "a"), "used here")];
        let failure = report(Raised::Evaluating, "", labels);
        let there = vec![message(range(0, 2, 3), Severity::Hint, "used here")];
        let expected = Placed::from([(source(DECLARED), there)]);
        assert_eq!(placed(Encoding::Utf16, &[], &failure), expected);
    }

    #[test]
    fn an_error_out_of_sight_also_lands_atop_gens_ncl() {
        let labels = vec![label(Role::Primary, (OTHER, "{ a = 1 + x }", "x"), "")];
        let failure = report(Raised::Evaluating, "no number", labels);
        let there = message(range(0, 10, 11), Severity::Error, "no number");
        let open = placed(Encoding::Utf16, &[OTHER], &failure);
        let expected = Placed::from([(source(OTHER), vec![there.clone()])]);
        assert_eq!(open, expected);
        let atop = Diagnostic {
            range: Range::default(),
            related: vec![Related {
                place: Place {
                    file: source(OTHER),
                    range: there.range,
                },
                message: String::new(),
            }],
            ..there.clone()
        };
        let expected = [(source(OTHER), vec![there]), (source(DECLARED), vec![atop])];
        let closed = placed(Encoding::Utf16, &[], &failure);
        assert_eq!(closed, Placed::from(expected));
    }

    #[test]
    fn an_error_loading_gens_ncl_is_left_to_nls() {
        let labels = vec![label(Role::Primary, (DECLARED, "{ a = ", "="), "")];
        let failure = report(Raised::LoadingDeclaration, "unclosed", labels);
        assert_eq!(placed(Encoding::Utf16, &[], &failure), Placed::new());
    }

    #[test]
    fn an_error_loading_another_file_lands_atop_gens_ncl_alone() {
        let labels = vec![label(Role::Primary, (OTHER, "{ a = ", "="), "")];
        let failure = report(Raised::Loading, "unclosed", labels);
        let placed = placed(Encoding::Utf16, &[OTHER], &failure);
        let [(file, atop)] = Vec::from_iter(placed).try_into().unwrap();
        assert_eq!(file, source(DECLARED));
        assert_eq!(atop[0].range, Range::default());
        assert_eq!(atop[0].related[0].place.file, source(OTHER));
    }

    #[test]
    fn an_error_of_no_place_lands_atop_gens_ncl() {
        for (failure, said) in [
            (
                report(Raised::Evaluating, "no number", Vec::new()),
                "no number",
            ),
            (report(Raised::Evaluating, "", Vec::new()), "rendered"),
            (Failure::Said("no registry".to_owned()), "no registry"),
        ] {
            let atop = message(Range::default(), Severity::Error, said);
            let expected = Placed::from([(source(DECLARED), vec![atop])]);
            assert_eq!(placed(Encoding::Utf16, &[], &failure), expected);
        }
    }
}
