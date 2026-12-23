//! What `gens init` asks in a terminal for each value `gens.ncl` leaves out, by its contract.

use std::collections::BTreeMap;
use std::path::Path;

use gens_project::{FieldPath, Term};
use inquire::{Confirm, Select, Text};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::term::record::Field;
use nickel_lang_core::typ::{EnumRowsIteratorItem, Type, TypeF};

use crate::Result;
use crate::nickel::{self, Nickel};
use crate::project;

/// What is asked about one value.
#[derive(Debug, Clone)]
pub(crate) struct Question {
    path: String,
    doc: Option<String>,
    /// The contracts of a value typed as Nickel.
    takes: Option<String>,
    optional: bool,
}

/// Who answers; nothing for an optional value's question skipped.
pub(crate) trait Prompts {
    /// The place in `options` of the one picked, starting from `start`.
    fn choose(
        &mut self,
        question: &Question,
        options: &[&str],
        start: usize,
    ) -> Result<Option<usize>>;

    fn confirm(&mut self, question: &Question, suggested: bool) -> Result<Option<bool>>;

    fn text(&mut self, question: &Question, suggested: &str) -> Result<Option<String>>;

    /// Says why an answer is asked for again.
    fn refuse(&mut self, reason: &str);
}

/// How a value is asked for.
enum Form {
    Choice(Vec<Variant>),
    Switch,
    /// A string, as typed.
    Text,
    /// A Nickel term, or a string where only that fits.
    Term,
}

/// A tag of an enum contract.
struct Variant {
    tag: String,
    holds_data: bool,
}

impl Form {
    /// The form of the first contract on a field that tells one.
    fn of(nickel: &mut Nickel, field: &Field) -> Self {
        field
            .pending_contracts
            .iter()
            .find_map(|contract| {
                Self::of_type(&contract.label.typ).or_else(|| {
                    let named = nickel.shallow(contract.contract.clone()).ok()?;
                    Self::of_type(&named.as_type()?.typ)
                })
            })
            .unwrap_or(Self::Term)
    }

    fn of_type(typ: &Type) -> Option<Self> {
        match &typ.typ {
            TypeF::Bool => Some(Self::Switch),
            TypeF::String => Some(Self::Text),
            TypeF::Enum(rows) => rows
                .iter()
                .map(|row| match row {
                    EnumRowsIteratorItem::Row(row) => Some(Variant {
                        tag: row.id.label().to_owned(),
                        holds_data: row.typ.is_some(),
                    }),
                    EnumRowsIteratorItem::TailVar(_) => None,
                })
                .collect::<Option<Vec<_>>>()
                .filter(|variants| !variants.is_empty())
                .map(Self::Choice),
            _ => None,
        }
    }
}

/// Asks for values, checking each answer against the contracts of its field.
pub(crate) struct Interview<'a> {
    pub(crate) nickel: &'a mut Nickel,
    pub(crate) prompts: &'a mut dyn Prompts,
}

impl Interview<'_> {
    /// The answer for a field, offering `suggested`; nothing for an optional one skipped.
    pub(crate) fn ask(
        &mut self,
        path: &FieldPath,
        field: &Field,
        suggested: Option<NickelValue>,
    ) -> Result<Option<Term>> {
        let form = Form::of(self.nickel, field);
        let question = Question {
            path: path.dotted(),
            doc: nickel::doc(field).map(str::to_owned),
            takes: matches!(form, Form::Term).then(|| contracts(field)),
            optional: nickel::is_optional(field),
        };
        match form {
            Form::Choice(variants) => self.choice(path, &question, field, &variants, suggested),
            Form::Switch => {
                let suggested = self.evaluated(suggested).and_then(|value| value.as_bool());
                let answer = self
                    .prompts
                    .confirm(&question, suggested.unwrap_or_default())?;
                Ok(answer.map(Term::Boolean))
            }
            Form::Text => {
                let suggested = self.evaluated(suggested);
                let suggested = suggested.as_ref().and_then(NickelValue::as_string);
                let suggested = suggested.map_or_else(String::new, ToString::to_string);
                self.typed(&question, suggested, |interview, typed| {
                    let text = Term::Text(typed.to_owned());
                    interview.fits(field, &text).map(|()| text)
                })
            }
            Form::Term => {
                let suggested = self.shown(suggested);
                self.typed(&question, suggested, |interview, typed| {
                    interview.term(typed, |interview, term| interview.fits(field, term))
                })
            }
        }
    }

    fn choice(
        &mut self,
        path: &FieldPath,
        question: &Question,
        field: &Field,
        variants: &[Variant],
        suggested: Option<NickelValue>,
    ) -> Result<Option<Term>> {
        let suggested = suggested.and_then(|value| self.nickel.shallow(value).ok());
        let suggested = suggested.as_ref().and_then(NickelValue::as_enum_variant);
        let tags: Vec<&str> = variants
            .iter()
            .map(|variant| variant.tag.as_str())
            .collect();
        let mut start = suggested
            .and_then(|variant| tags.iter().position(|tag| *tag == variant.tag.label()))
            .unwrap_or_default();
        loop {
            let Some(picked) = self.prompts.choose(question, &tags, start)? else {
                return Ok(None);
            };
            let variant = variants.get(picked).ok_or("no such choice")?;
            let data = if variant.holds_data {
                let same = suggested.is_some_and(|other| other.tag.label() == variant.tag);
                let data = suggested.and_then(|variant| variant.arg.clone());
                Some(Box::new(self.data(
                    path,
                    question,
                    field,
                    &variant.tag,
                    data,
                    same,
                )?))
            } else {
                None
            };
            let answer = Term::Variant(variant.tag.clone(), data);
            match self.fits(field, &answer) {
                Ok(()) => return Ok(Some(answer)),
                Err(reason) => self.prompts.refuse(&reason),
            }
            start = picked;
        }
    }

    /// The data of a variant: an answer per field its contract leaves unset, or one for the whole.
    fn data(
        &mut self,
        path: &FieldPath,
        question: &Question,
        field: &Field,
        tag: &str,
        suggested: Option<NickelValue>,
        same: bool,
    ) -> Result<Term> {
        let holding = |data: Term| Term::Variant(tag.to_owned(), Some(Box::new(data)));
        let empty = holding(Term::Record(BTreeMap::new()));
        let record = self.applied(field, &empty).and_then(|variant| {
            let data = variant.as_enum_variant().and_then(|held| held.arg.clone());
            self.nickel.shallow(data.ok_or("no data")?)
        });
        let Some(record) = record.ok().filter(|record| record.as_record().is_some()) else {
            let question = Question {
                path: format!("{}, the data of {tag}", question.path),
                doc: None,
                takes: Some(contracts(field)),
                optional: false,
            };
            let suggested = self.shown(suggested.filter(|_| same));
            let answer = self.typed(&question, suggested, |interview, typed| {
                interview.term(typed, |interview, term| {
                    interview.fits(field, &holding(term.clone()))
                })
            })?;
            return answer.ok_or_else(|| format!("{}: no answer", question.path).into());
        };
        let suggested = suggested.and_then(|data| self.nickel.shallow(data).ok());
        let suggested: BTreeMap<&str, NickelValue> = suggested
            .iter()
            .flat_map(nickel::fields)
            .filter_map(|(name, field)| Some((name, field.value_with_pending_contracts()?)))
            .collect();
        let mut data = BTreeMap::new();
        for (name, value) in suggested.iter().filter(|_| same) {
            if let Some(value) = self.evaluated(Some(value.clone())) {
                data.insert((*name).to_owned(), project::evaluated(&value)?);
            }
        }
        for (name, inner) in nickel::fields(&record) {
            if inner.value.is_some() || nickel::is_optional(inner) {
                continue;
            }
            if let Some(answer) =
                self.ask(&path.child(name), inner, suggested.get(name).cloned())?
            {
                data.insert(name.to_owned(), answer);
            }
        }
        Ok(Term::Record(data))
    }

    /// The answer `read` makes of what is typed, asked for again until it makes one.
    fn typed(
        &mut self,
        question: &Question,
        suggested: String,
        read: impl Fn(&mut Self, &str) -> std::result::Result<Term, String>,
    ) -> Result<Option<Term>> {
        let mut typed = suggested;
        loop {
            match self.prompts.text(question, &typed)? {
                None => return Ok(None),
                Some(answer) => typed = answer,
            }
            let refused = if typed.trim().is_empty() {
                if question.optional {
                    return Ok(None);
                }
                "it needs a value".to_owned()
            } else {
                match read(self, &typed) {
                    Ok(answer) => return Ok(Some(answer)),
                    Err(reason) => reason,
                }
            };
            self.prompts.refuse(&refused);
        }
    }

    /// What is typed as the Nickel term it is, or else as a string, whichever `fits` first.
    fn term(
        &mut self,
        typed: &str,
        fits: impl Fn(&mut Self, &Term) -> std::result::Result<(), String>,
    ) -> std::result::Result<Term, String> {
        let term = Term::Source(typed.to_owned());
        let Err(refused) = fits(self, &term) else {
            return Ok(term);
        };
        let text = Term::Text(typed.to_owned());
        fits(self, &text).map(|()| text).map_err(|_| refused)
    }

    /// Whether a field's contracts take a term, or why not.
    fn fits(&mut self, field: &Field, term: &Term) -> std::result::Result<(), String> {
        self.applied(field, term)
            .and_then(|value| self.nickel.deep(value))
            .map(drop)
            .map_err(|error| {
                let reason = nickel::headline(&error.to_string()).to_owned();
                format!("{reason}; it takes {}", contracts(field))
            })
    }

    /// A term under a field's contracts, evaluated to its outermost constructor.
    fn applied(&mut self, field: &Field, term: &Term) -> Result<NickelValue> {
        let value = self
            .nickel
            .load_text(Path::new("gens init"), term.lines())?;
        let field = Field {
            value: Some(value),
            ..field.clone()
        };
        let value = field.value_with_pending_contracts().ok_or("no value")?;
        self.nickel.shallow(value)
    }

    fn evaluated(&mut self, value: Option<NickelValue>) -> Option<NickelValue> {
        self.nickel.deep(value?).ok()
    }

    /// A value as Nickel on one line; empty where it does not evaluate.
    fn shown(&mut self, value: Option<NickelValue>) -> String {
        self.evaluated(value)
            .and_then(|value| project::evaluated(&value).ok())
            .map_or_else(String::new, |term| term.to_string())
    }
}

/// A field's contracts as written, without the mark for `gens init`.
fn contracts(field: &Field) -> String {
    let written: Vec<String> = field
        .pending_contracts
        .iter()
        .map(|contract| contract.label.typ.to_string())
        .filter(|contract| contract.rsplit('.').next() != Some("Init"))
        .collect();
    if written.is_empty() {
        "any value".to_owned()
    } else {
        written.join(" and ")
    }
}

impl Question {
    /// The value's `doc` on one line, or its path.
    fn message(&self) -> String {
        match &self.doc {
            Some(doc) => doc.split_whitespace().collect::<Vec<_>>().join(" "),
            None => self.path.clone(),
        }
    }

    fn help(&self) -> String {
        let mut help = self.path.clone();
        if let Some(takes) = &self.takes {
            help.push_str(": ");
            help.push_str(takes);
            help.push_str(", as Nickel");
        }
        if self.optional {
            help.push_str("; Esc leaves it out");
        }
        help
    }
}

/// The person at the terminal, asked over standard error.
pub(crate) struct Terminal;

impl Prompts for Terminal {
    fn choose(
        &mut self,
        question: &Question,
        options: &[&str],
        start: usize,
    ) -> Result<Option<usize>> {
        let (message, help) = (question.message(), question.help());
        let select = Select::new(&message, options.to_vec())
            .with_starting_cursor(start)
            .with_help_message(&help);
        let picked = if question.optional {
            select.raw_prompt_skippable()?
        } else {
            Some(select.raw_prompt()?)
        };
        Ok(picked.map(|picked| picked.index))
    }

    fn confirm(&mut self, question: &Question, suggested: bool) -> Result<Option<bool>> {
        let (message, help) = (question.message(), question.help());
        let confirm = Confirm::new(&message)
            .with_default(suggested)
            .with_help_message(&help);
        Ok(if question.optional {
            confirm.prompt_skippable()?
        } else {
            Some(confirm.prompt()?)
        })
    }

    fn text(&mut self, question: &Question, suggested: &str) -> Result<Option<String>> {
        let (message, help) = (question.message(), question.help());
        let text = Text::new(&message)
            .with_initial_value(suggested)
            .with_help_message(&help);
        Ok(if question.optional {
            text.prompt_skippable()?
        } else {
            Some(text.prompt()?)
        })
    }

    fn refuse(&mut self, reason: &str) {
        eprintln!("# {reason}");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    #[derive(Clone, Copy)]
    enum Answer {
        Pick(&'static str),
        Say(bool),
        Type(&'static str),
        Skip,
    }

    /// Answers in order, noting each question with what it offers and each refusal.
    struct Script {
        answers: VecDeque<Answer>,
        asked: Vec<String>,
    }

    impl Script {
        fn next(&mut self, question: &Question, offered: &str) -> Result<Answer> {
            let (message, help) = (question.message(), question.help());
            self.asked.push(format!("{message} [{help}] {offered}"));
            Ok(self.answers.pop_front().ok_or("one question too many")?)
        }
    }

    impl Prompts for Script {
        fn choose(
            &mut self,
            question: &Question,
            options: &[&str],
            start: usize,
        ) -> Result<Option<usize>> {
            let offered = format!("{} of {}", options[start], options.join("/"));
            match self.next(question, &offered)? {
                Answer::Pick(tag) => Ok(options.iter().position(|option| *option == tag)),
                Answer::Skip => Ok(None),
                Answer::Say(_) | Answer::Type(_) => Err("asked to pick".into()),
            }
        }

        fn confirm(&mut self, question: &Question, suggested: bool) -> Result<Option<bool>> {
            match self.next(question, &suggested.to_string())? {
                Answer::Say(answer) => Ok(Some(answer)),
                Answer::Skip => Ok(None),
                Answer::Pick(_) | Answer::Type(_) => Err("asked yes or no".into()),
            }
        }

        fn text(&mut self, question: &Question, suggested: &str) -> Result<Option<String>> {
            match self.next(question, suggested)? {
                Answer::Type(text) => Ok(Some(text.to_owned())),
                Answer::Skip => Ok(None),
                Answer::Pick(_) | Answer::Say(_) => Err("asked to type".into()),
            }
        }

        fn refuse(&mut self, reason: &str) {
            self.asked.push(format!("# {reason}"));
        }
    }

    /// The term answered for the field `v` of a Nickel record, and what was asked.
    fn asked(record: &str, answers: &[Answer]) -> Result<(Option<String>, Vec<String>)> {
        let mut nickel = Nickel::new([]);
        let record = nickel.load_text(Path::new("package"), record.to_owned())?;
        let record = nickel.shallow(record)?;
        let (_, field) = nickel::fields(&record)
            .find(|(name, _)| *name == "v")
            .ok_or("no field v")?;
        let mut script = Script {
            answers: answers.iter().copied().collect(),
            asked: Vec::new(),
        };
        let mut interview = Interview {
            nickel: &mut nickel,
            prompts: &mut script,
        };
        let answer = interview.ask(
            &FieldPath::top("p").child("v"),
            field,
            field.value_with_pending_contracts(),
        )?;
        assert!(script.answers.is_empty(), "too few questions");
        Ok((answer.map(|term| term.to_string()), script.asked))
    }

    const LICENSE: &str = r#"
        let Notice = { holder | doc "Who holds it" | String, year | String, url | String | optional } in
        let Terms = [| 'Mit Notice, 'Apache Notice, 'None |] in
        { v | doc "The license" | Terms | default = 'Apache { holder = "Ada", year = std.fail_with "no clock", url = "https://a.b" } }"#;

    #[test]
    fn an_enum_is_a_choice_and_then_its_data_each_from_the_contract() -> TestResult {
        use Answer::{Pick, Type};
        let (answer, asked) = asked(LICENSE, &[Pick("Mit"), Type("Bo"), Type("2026")])?;
        assert_eq!(
            answer.as_deref(),
            Some(r#"'Mit { holder = "Bo", year = "2026" }"#)
        );
        assert_eq!(
            asked,
            [
                "The license [p.v] Apache of Mit/Apache/None",
                "Who holds it [p.v.holder] Ada",
                "p.v.year [p.v.year] ",
            ]
        );
        Ok(())
    }

    #[test]
    fn the_variant_suggested_keeps_the_data_not_asked_for() -> TestResult {
        use Answer::{Pick, Type};
        let (answer, _) = asked(LICENSE, &[Pick("Apache"), Type("Ada"), Type("2026")])?;
        assert_eq!(
            answer.as_deref(),
            Some(r#"'Apache { holder = "Ada", url = "https://a.b", year = "2026" }"#)
        );
        let (answer, _) = asked(LICENSE, &[Pick("None")])?;
        assert_eq!(answer.as_deref(), Some("'None"));
        Ok(())
    }

    #[test]
    fn data_that_is_no_record_is_one_answer() -> TestResult {
        use Answer::{Pick, Type};
        let record = "{ v | [| 'Port Number, 'Name String |] }";
        let (answer, asked) = asked(record, &[Pick("Port"), Type("http"), Type("80")])?;
        assert_eq!(answer.as_deref(), Some("'Port (80)"));
        assert_eq!(asked.len(), 4);
        assert!(asked[2].starts_with("# "), "{}", asked[2]);
        Ok(())
    }

    #[test]
    fn a_refused_answer_is_offered_again_with_the_reason() -> TestResult {
        use Answer::Type;
        let record =
            r#"{ v | String | std.contract.from_predicate (fun s => std.string.contains "/" s) }"#;
        let (answer, asked) = asked(record, &[Type(" "), Type("demo"), Type("a.b/demo")])?;
        assert_eq!(answer.as_deref(), Some(r#""a.b/demo""#));
        assert_eq!(asked[1], "# it needs a value");
        assert!(asked[3].starts_with("# contract broken by the value of `v`; it takes String and"));
        assert_eq!(asked[4], "p.v [p.v] demo");
        Ok(())
    }

    #[test]
    fn a_value_without_a_simple_type_is_typed_as_nickel_or_as_the_string_that_fits() -> TestResult {
        use Answer::Type;
        let (answer, asked_for) = asked("{ v | Array Number }", &[Type("80"), Type("[80, 443]")])?;
        assert_eq!(answer.as_deref(), Some("[80, 443]"));
        assert_eq!(asked_for[0], "p.v [p.v: Array Number, as Nickel] ");
        let version =
            r#"{ v | std.contract.from_predicate (fun s => std.string.is_match "^1\\." s) }"#;
        let (answer, _) = asked(version, &[Type("1.90")])?;
        assert_eq!(answer.as_deref(), Some(r#""1.90""#));
        Ok(())
    }

    #[test]
    fn an_optional_value_is_left_out_when_skipped_or_emptied() -> TestResult {
        use Answer::{Say, Skip, Type};
        let record = r#"{ v | String | optional | default = "https://a.b" }"#;
        for answers in [Skip, Type("")] {
            let (answer, asked) = asked(record, &[answers])?;
            assert_eq!(answer, None);
            assert_eq!(asked, ["p.v [p.v; Esc leaves it out] https://a.b"]);
        }
        let (answer, asked) = asked("{ v | Bool | default = true }", &[Say(false)])?;
        assert_eq!(answer.as_deref(), Some("false"));
        assert_eq!(asked, ["p.v [p.v] true"]);
        Ok(())
    }
}
