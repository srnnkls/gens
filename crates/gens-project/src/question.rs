//! What `gens init` asks for a value `gens.ncl` leaves out. The value's contracts say how: one tag
//! of several, yes or no, a string, or an expression. An answer they do not take is asked for
//! again, with the reason. Each [`Step`] waits for one thing: a person's answer, whether the
//! contracts take it, or what data a tag holds.

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::path::FieldPath;
use crate::term::Term;

/// A value to ask for. `F` is what Nickel knows its field by.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted<F> {
    /// Where the value goes.
    pub path: FieldPath,
    /// What the package says about it.
    pub doc: Option<String>,
    /// Its contracts, as written.
    pub contracts: String,
    /// Whether it may be left out.
    pub optional: bool,
    /// How it is asked for.
    pub form: Form,
    /// Its field.
    pub field: F,
}

/// How a value is asked for, with what its default suggests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    /// One tag of an enum.
    Choice {
        /// The tags.
        variants: Variants,
        /// The tag the default has.
        suggested: Option<String>,
    },
    /// Yes or no.
    Switch {
        /// The default.
        suggested: bool,
    },
    /// A string, as typed.
    Text {
        /// The default, or nothing.
        suggested: String,
    },
    /// An expression, or a string where only that fits.
    Term {
        /// The default as an expression, or nothing.
        suggested: String,
    },
}

/// The tags of an enum, at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variants {
    first: Variant,
    rest: Vec<Variant>,
}

/// A tag of an enum. It shows as the tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// The tag.
    pub tag: String,
    /// Whether it holds data.
    pub holds_data: bool,
}

impl Variants {
    /// The tags, if there are any.
    #[must_use]
    pub fn new(variants: Vec<Variant>) -> Option<Self> {
        let mut variants = variants.into_iter();
        Some(Self {
            first: variants.next()?,
            rest: variants.collect(),
        })
    }

    fn iter(&self) -> impl Iterator<Item = &Variant> {
        core::iter::once(&self.first).chain(&self.rest)
    }
}

impl fmt::Display for Variant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.tag)
    }
}

/// What a question says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The value's description on one line, or its path.
    pub message: String,
    /// Its path, what it takes and how to leave it out.
    pub help: String,
    /// Whether it may go unanswered.
    pub optional: bool,
}

/// What happens next.
#[derive(Debug)]
#[must_use]
pub enum Step<F> {
    /// Ask a person.
    Ask {
        /// The question.
        asking: Asking<F>,
    },
    /// Have Nickel say whether a field's contracts take a term.
    Check {
        /// The field.
        field: F,
        /// The term.
        term: Term,
        /// Takes the verdict.
        next: Checking<F>,
    },
    /// Have Nickel say what data a tag holds.
    Open {
        /// The field the tag is one of.
        field: F,
        /// Where its value goes.
        path: FieldPath,
        /// The tag.
        tag: String,
        /// Takes the data.
        next: Opening<F>,
    },
    /// The value is given, or left out.
    Answered {
        /// The value.
        answer: Option<Term>,
    },
}

/// A question to put to a person.
#[derive(Debug)]
#[must_use]
pub struct Asking<F> {
    /// Why the answer before was not taken.
    pub refused: Option<String>,
    /// What to ask.
    pub question: Question,
    /// How it is answered.
    pub prompt: Prompt<F>,
}

/// How a question is answered.
#[derive(Debug)]
#[must_use]
pub enum Prompt<F> {
    /// With one of several tags, or none.
    Choose {
        /// The tags.
        options: Vec<Variant>,
        /// Which of them to start from.
        start: usize,
        /// Takes the tag.
        next: Choosing<F>,
    },
    /// With yes, no or neither.
    Confirm {
        /// The answer to suggest.
        suggested: bool,
        /// Takes the answer.
        next: Confirming<F>,
    },
    /// With a line of text, or none.
    Type {
        /// The text to start from.
        offered: String,
        /// Takes the line.
        next: Typing<F>,
    },
}

/// Which tag of an enum a value has.
#[derive(Debug)]
#[must_use]
pub struct Choosing<F> {
    choice: Choice<F>,
    start: Option<String>,
}

/// Whether a value is true.
#[derive(Debug)]
#[must_use]
pub struct Confirming<F> {
    subject: Subject<F>,
    suggested: bool,
}

/// A line of text to type.
#[derive(Debug)]
#[must_use]
pub struct Typing<F> {
    kind: Line<F>,
    offered: String,
}

/// A term a field's contracts have yet to take.
#[derive(Debug)]
#[must_use]
pub struct Checking<F>(Candidate<F>);

/// A tag whose data is not known yet.
#[derive(Debug)]
#[must_use]
pub struct Opening<F> {
    choice: Choice<F>,
    variant: Variant,
}

/// The data a tag holds.
#[derive(Debug)]
pub enum Data<F> {
    /// One value, answered as an expression.
    Whole {
        /// The one the default has, as an expression, or nothing.
        suggested: String,
    },
    /// A record.
    Record {
        /// What the default has in it.
        given: BTreeMap<String, Term>,
        /// The fields its contract leaves unset.
        wanted: Vec<Wanted<F>>,
    },
}

/// A value asked about.
#[derive(Debug)]
struct Subject<F> {
    path: FieldPath,
    doc: Option<String>,
    contracts: String,
    optional: bool,
    field: F,
    within: Option<Box<Part<F>>>,
}

/// The data a value is one field of, as far as it is answered.
#[derive(Debug)]
struct Part<F> {
    choice: Choice<F>,
    variant: Variant,
    given: BTreeMap<String, Term>,
    left: vec::IntoIter<Wanted<F>>,
}

#[derive(Debug)]
struct Choice<F> {
    subject: Subject<F>,
    variants: Variants,
}

/// What a typed line is.
#[derive(Debug)]
enum Line<F> {
    Text(Subject<F>),
    Term(Expression<F>),
}

/// What a typed expression is.
#[derive(Debug)]
enum Expression<F> {
    Value(Subject<F>),
    Data(Choice<F>, Variant),
}

#[derive(Debug)]
enum Candidate<F> {
    Text(Subject<F>, String),
    Expression(Expression<F>, String),
    /// A line no expression the contracts take, tried as a string.
    Fallback {
        of: Expression<F>,
        typed: String,
        refused: String,
    },
    Variant(Choice<F>, Variant, Option<Term>),
}

const UNANSWERED: &str = "it needs a value";

impl<F: Clone> Wanted<F> {
    /// Asks for the value.
    pub fn ask(self) -> Step<F> {
        self.ask_within(None)
    }

    fn ask_within(self, within: Option<Box<Part<F>>>) -> Step<F> {
        let Self {
            path,
            doc,
            contracts,
            optional,
            form,
            field,
        } = self;
        let subject = Subject {
            path,
            doc,
            contracts,
            optional,
            field,
            within,
        };
        let (kind, offered) = match form {
            Form::Choice {
                variants,
                suggested,
            } => return Choice { subject, variants }.ask(suggested, None),
            Form::Switch { suggested } => return subject.confirm(suggested, None),
            Form::Text { suggested } => (Line::Text(subject), suggested),
            Form::Term { suggested } => (Line::Term(Expression::Value(subject)), suggested),
        };
        kind.ask(offered, None)
    }
}

impl<F: Clone> Subject<F> {
    fn question(&self, takes: Option<&str>) -> Question {
        let path = self.path.dotted();
        let message = self.doc.as_ref().map_or_else(
            || path.clone(),
            |doc| doc.split_whitespace().collect::<Vec<_>>().join(" "),
        );
        Question {
            message,
            help: help(&path, takes, self.optional),
            optional: self.optional,
        }
    }

    fn refusal(&self, why: &str) -> String {
        format!("{why}; it takes {}", self.contracts)
    }

    fn confirm(self, suggested: bool, refused: Option<String>) -> Step<F> {
        Step::Ask {
            asking: Asking {
                refused,
                question: self.question(None),
                prompt: Prompt::Confirm {
                    suggested,
                    next: Confirming {
                        subject: self,
                        suggested,
                    },
                },
            },
        }
    }

    /// Goes on with the data the value is part of, if it is part of any.
    fn answered(self, answer: Option<Term>) -> Step<F> {
        let Some(part) = self.within else {
            return Step::Answered { answer };
        };
        let Part {
            choice,
            variant,
            mut given,
            left,
        } = *part;
        given.extend(answer.map(|answer| (self.path.last().to_owned(), answer)));
        choice.fill(variant, given, left)
    }
}

fn help(path: &str, takes: Option<&str>, optional: bool) -> String {
    let takes = takes.map_or_else(String::new, |takes| format!(": {takes}, as Nickel"));
    let skip = if optional { "; Esc leaves it out" } else { "" };
    format!("{path}{takes}{skip}")
}

impl<F: Clone> Choice<F> {
    fn ask(self, start: Option<String>, refused: Option<String>) -> Step<F> {
        let options: Vec<Variant> = self.variants.iter().cloned().collect();
        let at = options
            .iter()
            .position(|variant| Some(&variant.tag) == start.as_ref());
        Step::Ask {
            asking: Asking {
                refused,
                question: self.subject.question(None),
                prompt: Prompt::Choose {
                    options,
                    start: at.unwrap_or_default(),
                    next: Choosing {
                        choice: self,
                        start,
                    },
                },
            },
        }
    }

    /// Asks for the fields left of a tag's data, one by one, then has the whole checked.
    fn fill(
        self,
        variant: Variant,
        given: BTreeMap<String, Term>,
        mut left: vec::IntoIter<Wanted<F>>,
    ) -> Step<F> {
        match left.next() {
            Some(wanted) => wanted.ask_within(Some(Box::new(Part {
                choice: self,
                variant,
                given,
                left,
            }))),
            None => self.check(variant, Some(Term::Record(given))),
        }
    }

    fn check(self, variant: Variant, data: Option<Term>) -> Step<F> {
        Candidate::Variant(self, variant, data).check()
    }
}

impl<F: Clone> Line<F> {
    fn ask(self, offered: String, refused: Option<String>) -> Step<F> {
        Step::Ask {
            asking: Asking {
                refused,
                question: self.question(),
                prompt: Prompt::Type {
                    offered: offered.clone(),
                    next: Typing {
                        kind: self,
                        offered,
                    },
                },
            },
        }
    }

    fn question(&self) -> Question {
        match self {
            Self::Text(subject) => subject.question(None),
            Self::Term(Expression::Value(subject)) => subject.question(Some(&subject.contracts)),
            Self::Term(Expression::Data(choice, variant)) => {
                let subject = &choice.subject;
                let path = format!("{}, the data of {variant}", subject.path.dotted());
                Question {
                    help: help(&path, Some(&subject.contracts), false),
                    message: path,
                    optional: false,
                }
            }
        }
    }
}

impl<F: Clone> Expression<F> {
    fn subject(&self) -> &Subject<F> {
        match self {
            Self::Value(subject)
            | Self::Data(
                Choice {
                    subject,
                    variants: _,
                },
                _,
            ) => subject,
        }
    }

    /// The value an expression makes.
    fn whole(&self, term: Term) -> Term {
        match self {
            Self::Value(_) => term,
            Self::Data(_, variant) => Term::Variant(variant.tag.clone(), Some(Box::new(term))),
        }
    }

    fn taken(self, term: Term) -> Step<F> {
        let whole = self.whole(term);
        match self {
            Self::Value(subject) => subject,
            Self::Data(choice, _) => choice.subject,
        }
        .answered(Some(whole))
    }
}

impl<F: Clone> Choosing<F> {
    /// Goes on with the tag chosen, or none.
    pub fn chosen(self, variant: Option<Variant>) -> Step<F> {
        let Self { choice, start } = self;
        match variant {
            Some(variant) if variant.holds_data => Step::Open {
                field: choice.subject.field.clone(),
                path: choice.subject.path.clone(),
                tag: variant.tag.clone(),
                next: Opening { choice, variant },
            },
            Some(variant) => choice.check(variant, None),
            None if choice.subject.optional => choice.subject.answered(None),
            None => choice.ask(start, Some(UNANSWERED.to_owned())),
        }
    }
}

impl<F: Clone> Confirming<F> {
    /// Goes on with the answer, or none.
    pub fn confirmed(self, answer: Option<bool>) -> Step<F> {
        if answer.is_none() && !self.subject.optional {
            return self
                .subject
                .confirm(self.suggested, Some(UNANSWERED.to_owned()));
        }
        self.subject.answered(answer.map(Term::Boolean))
    }
}

impl<F: Clone> Typing<F> {
    /// Goes on with what was typed, or nothing.
    pub fn typed(self, line: Option<String>) -> Step<F> {
        let Self { kind, offered } = self;
        match (kind, line) {
            (Line::Text(subject), Some(line)) if !line.trim().is_empty() => {
                Candidate::Text(subject, line).check()
            }
            (Line::Term(of), Some(line)) if !line.trim().is_empty() => {
                Candidate::Expression(of, line).check()
            }
            (Line::Text(subject) | Line::Term(Expression::Value(subject)), _)
                if subject.optional =>
            {
                subject.answered(None)
            }
            (
                kind @ (Line::Text(_) | Line::Term(Expression::Value(_) | Expression::Data(..))),
                blank,
            ) => kind.ask(blank.unwrap_or(offered), Some(UNANSWERED.to_owned())),
        }
    }
}

impl<F: Clone> Candidate<F> {
    fn check(self) -> Step<F> {
        let (field, term) = match &self {
            Self::Text(subject, typed) => (&subject.field, Term::Text(typed.clone())),
            Self::Expression(of, typed) => {
                (&of.subject().field, of.whole(Term::Source(typed.clone())))
            }
            Self::Fallback {
                of,
                typed,
                refused: _,
            } => (&of.subject().field, of.whole(Term::Text(typed.clone()))),
            Self::Variant(choice, variant, data) => {
                (&choice.subject.field, variant.with(data.clone()))
            }
        };
        Step::Check {
            field: field.clone(),
            term,
            next: Checking(self),
        }
    }
}

impl<F: Clone> Checking<F> {
    /// Goes on with the term taken, or refused for a reason.
    pub fn checked(self, taken: Result<(), String>) -> Step<F> {
        match (self.0, taken) {
            (Candidate::Text(subject, typed), Ok(())) => subject.answered(Some(Term::Text(typed))),
            (Candidate::Text(subject, typed), Err(why)) => {
                let refused = subject.refusal(&why);
                Line::Text(subject).ask(typed, Some(refused))
            }
            (Candidate::Expression(of, typed), Ok(())) => of.taken(Term::Source(typed)),
            (Candidate::Expression(of, typed), Err(refused)) => {
                Candidate::Fallback { of, typed, refused }.check()
            }
            (Candidate::Fallback { of, typed, .. }, Ok(())) => of.taken(Term::Text(typed)),
            (Candidate::Fallback { of, typed, refused }, Err(_)) => {
                let refused = of.subject().refusal(&refused);
                Line::Term(of).ask(typed, Some(refused))
            }
            (Candidate::Variant(choice, variant, data), Ok(())) => {
                choice.subject.answered(Some(variant.with(data)))
            }
            (Candidate::Variant(choice, variant, _), Err(why)) => {
                let refused = choice.subject.refusal(&why);
                choice.ask(Some(variant.tag), Some(refused))
            }
        }
    }
}

impl Variant {
    fn with(&self, data: Option<Term>) -> Term {
        Term::Variant(self.tag.clone(), data.map(Box::new))
    }
}

impl<F: Clone> Opening<F> {
    /// Goes on with the data it holds.
    pub fn opened(self, data: Data<F>) -> Step<F> {
        let Self { choice, variant } = self;
        match data {
            Data::Whole { suggested } => {
                Line::Term(Expression::Data(choice, variant)).ask(suggested, None)
            }
            Data::Record { given, wanted } => choice.fill(variant, given, wanted.into_iter()),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::{String, ToString as _};
    use alloc::vec;

    use super::*;

    enum Reply {
        Choose(Option<&'static str>),
        Confirm(Option<bool>),
        Type(Option<&'static str>),
        Take,
        Refuse(&'static str),
        Hold(Data<()>),
    }

    fn wanted(path: &str, form: Form) -> Wanted<()> {
        Wanted {
            path: path.parse().unwrap(),
            doc: None,
            contracts: "C".to_owned(),
            optional: false,
            form,
            field: (),
        }
    }

    fn text(path: &str, suggested: &str) -> Wanted<()> {
        let suggested = suggested.to_owned();
        wanted(path, Form::Text { suggested })
    }

    fn license() -> Wanted<()> {
        let variant = |tag: &str, holds_data| Variant {
            tag: tag.to_owned(),
            holds_data,
        };
        let variants = vec![variant("None", false), variant("Mit", true)];
        wanted(
            "p.license",
            Form::Choice {
                variants: Variants::new(variants).unwrap(),
                suggested: Some("Mit".to_owned()),
            },
        )
    }

    /// Each step on the way to the answer, given a reply to every one before it.
    fn steps(wanted: Wanted<()>, replies: Vec<Reply>) -> Vec<String> {
        let mut step = wanted.ask();
        let mut seen = vec![shown(&step)];
        for reply in replies {
            step = match (step, reply) {
                (Step::Ask { asking }, reply) => match (asking.prompt, reply) {
                    (Prompt::Choose { options, next, .. }, Reply::Choose(tag)) => {
                        let mut options = options.into_iter();
                        next.chosen(
                            tag.map(|tag| options.find(|option| option.tag == tag).unwrap()),
                        )
                    }
                    (Prompt::Confirm { next, .. }, Reply::Confirm(answer)) => {
                        next.confirmed(answer)
                    }
                    (Prompt::Type { next, .. }, Reply::Type(line)) => {
                        next.typed(line.map(str::to_owned))
                    }
                    (prompt, _) => panic!("no reply to {prompt:?}"),
                },
                (Step::Check { next, .. }, Reply::Take) => next.checked(Ok(())),
                (Step::Check { next, .. }, Reply::Refuse(why)) => next.checked(Err(why.to_owned())),
                (Step::Open { next, .. }, Reply::Hold(data)) => next.opened(data),
                (step, _) => panic!("no reply to {step:?}"),
            };
            seen.push(shown(&step));
        }
        seen
    }

    fn shown(step: &Step<()>) -> String {
        let Asking {
            refused,
            question,
            prompt,
        } = match step {
            Step::Ask { asking } => asking,
            Step::Check { term, .. } => return format!("check {term}"),
            Step::Open { path, tag, .. } => return format!("open {tag} of {}", path.dotted()),
            Step::Answered { answer: None } => return "left out".to_owned(),
            Step::Answered {
                answer: Some(answer),
            } => return format!("answered {answer}"),
        };
        let offered = match prompt {
            Prompt::Choose { options, start, .. } => options[*start].to_string(),
            Prompt::Confirm { suggested, .. } => suggested.to_string(),
            Prompt::Type { offered, .. } => offered.clone(),
        };
        let refused = refused.as_ref();
        let refused = refused.map_or_else(String::new, |why| format!(" after: {why}"));
        format!("ask {} [{offered}]{refused}", question.message)
    }

    #[test]
    fn a_string_is_asked_for_again_until_its_contracts_take_it() {
        assert_eq!(
            steps(
                text("p.name", "demo"),
                vec![
                    Reply::Type(Some("a b")),
                    Reply::Refuse("no spaces"),
                    Reply::Type(Some("ab")),
                    Reply::Take,
                ],
            ),
            [
                "ask p.name [demo]",
                r#"check "a b""#,
                "ask p.name [a b] after: no spaces; it takes C",
                r#"check "ab""#,
                r#"answered "ab""#,
            ]
        );
    }

    #[test]
    fn an_expression_refused_is_tried_as_a_string_before_it_is_asked_for_again() {
        let version = || {
            let suggested = "1.90".to_owned();
            wanted("p.version", Form::Term { suggested })
        };
        let refused = || Reply::Refuse("no number");
        assert_eq!(
            steps(
                version(),
                vec![Reply::Type(Some("1.91")), refused(), Reply::Take]
            )[1..],
            ["check 1.91", r#"check "1.91""#, r#"answered "1.91""#]
        );
        assert_eq!(
            steps(
                version(),
                vec![
                    Reply::Type(Some("x")),
                    refused(),
                    Reply::Refuse("no string")
                ]
            )[3],
            "ask p.version [x] after: no number; it takes C"
        );
    }

    #[test]
    fn a_tag_is_answered_with_the_data_it_holds_field_by_field() {
        let data = || {
            Reply::Hold(Data::Record {
                given: [("url".to_owned(), Term::Text("a.b".to_owned()))].into(),
                wanted: vec![text("p.license.holder", ""), text("p.license.year", "2026")],
            })
        };
        assert_eq!(
            steps(
                license(),
                vec![
                    Reply::Choose(Some("Mit")),
                    data(),
                    Reply::Type(Some("Ada")),
                    Reply::Take,
                    Reply::Type(Some("0")),
                    Reply::Take,
                    Reply::Refuse("no such year"),
                    Reply::Choose(Some("None")),
                    Reply::Take,
                ],
            ),
            [
                "ask p.license [Mit]",
                "open Mit of p.license",
                "ask p.license.holder []",
                r#"check "Ada""#,
                "ask p.license.year [2026]",
                r#"check "0""#,
                r#"check 'Mit { holder = "Ada", url = "a.b", year = "0" }"#,
                "ask p.license [Mit] after: no such year; it takes C",
                "check 'None",
                "answered 'None",
            ]
        );
    }

    #[test]
    fn a_tag_within_the_data_of_a_tag_goes_back_to_the_data_around_it() {
        let inner = Wanted {
            path: "p.license.terms".parse().unwrap(),
            ..license()
        };
        let data = Data::Record {
            given: BTreeMap::new(),
            wanted: vec![inner, text("p.license.year", "")],
        };
        assert_eq!(
            steps(
                license(),
                vec![
                    Reply::Choose(Some("Mit")),
                    Reply::Hold(data),
                    Reply::Choose(Some("None")),
                    Reply::Take,
                    Reply::Type(Some("2026")),
                    Reply::Take,
                    Reply::Take,
                ],
            )[4..],
            [
                "ask p.license.year []",
                r#"check "2026""#,
                r#"check 'Mit { terms = 'None, year = "2026" }"#,
                r#"answered 'Mit { terms = 'None, year = "2026" }"#,
            ]
        );
    }

    #[test]
    fn data_that_is_no_record_is_checked_within_its_tag() {
        let data = Data::Whole {
            suggested: "80".to_owned(),
        };
        assert_eq!(
            steps(
                license(),
                vec![
                    Reply::Choose(Some("Mit")),
                    Reply::Hold(data),
                    Reply::Type(Some("[1]")),
                    Reply::Refuse("no number"),
                    Reply::Take,
                ],
            )[2..],
            [
                "ask p.license, the data of Mit [80]",
                "check 'Mit ([1])",
                r#"check 'Mit "[1]""#,
                r#"answered 'Mit "[1]""#,
            ]
        );
    }

    #[test]
    fn only_an_optional_value_may_go_unanswered() {
        let switch = || wanted("p.on", Form::Switch { suggested: true });
        for (value, unanswered, offered) in [
            (license(), Reply::Choose(None), "Mit"),
            (switch(), Reply::Confirm(None), "true"),
            (text("p.name", "demo"), Reply::Type(None), "demo"),
            (text("p.name", "demo"), Reply::Type(Some(" ")), " "),
        ] {
            let seen = steps(value, vec![unanswered]);
            let again = format!("[{offered}] after: it needs a value");
            assert!(seen[1].ends_with(&again), "{seen:?}");
        }
        for (value, unanswered) in [
            (license(), Reply::Choose(None)),
            (switch(), Reply::Confirm(None)),
            (text("p.name", "demo"), Reply::Type(None)),
            (text("p.name", "demo"), Reply::Type(Some(" "))),
        ] {
            let optional = Wanted {
                optional: true,
                ..value
            };
            assert_eq!(steps(optional, vec![unanswered])[1], "left out");
        }
        assert_eq!(
            steps(switch(), vec![Reply::Confirm(Some(false))])[1],
            "answered false"
        );
    }

    #[test]
    fn a_question_says_what_the_value_is_and_how_it_is_answered() {
        let question = |wanted: Wanted<()>| {
            let Step::Ask { asking } = wanted.ask() else {
                panic!("nothing asked");
            };
            asking.question
        };
        let documented = Wanted {
            doc: Some("Who holds\n  the rights.".to_owned()),
            optional: true,
            ..text("p.holder", "")
        };
        assert_eq!(
            question(documented),
            Question {
                message: "Who holds the rights.".to_owned(),
                help: "p.holder; Esc leaves it out".to_owned(),
                optional: true,
            }
        );
        let suggested = String::new();
        assert_eq!(
            question(wanted("p.ports", Form::Term { suggested })).help,
            "p.ports: C, as Nickel"
        );
    }
}
