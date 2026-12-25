//! What Nickel knows of a value `gens init` asks for: the form its contracts give the question,
//! what its default suggests, and whether they take an answer.

use std::collections::BTreeMap;
use std::path::Path;

use gens_project::{Asking, Data, FieldPath, Form, Step, Term, Variant, Variants, Wanted};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::term::RuntimeContract;
use nickel_lang_core::term::record::Field;
use nickel_lang_core::typ::{EnumRowsIteratorItem, Type, TypeF};

use crate::error::{Error, Result};
use crate::nickel::{self, Nickel};
use crate::project;

/// The field of a value asked for, and the value its default suggests.
#[derive(Debug, Clone)]
pub struct Known {
    field: Field,
    suggested: Option<NickelValue>,
}

/// The question for the value of a field.
pub(crate) fn wanted(
    nickel: &mut Nickel,
    path: FieldPath,
    field: Field,
    suggested: Option<NickelValue>,
) -> Wanted<Known> {
    Wanted {
        doc: nickel::doc(&field).map(str::to_owned),
        contracts: contracts(&field),
        optional: nickel::is_optional(&field),
        form: form(nickel, &path, &field, suggested.clone()),
        field: Known { field, suggested },
        path,
    }
}

/// The answer to a question as `ask` gets it, once the field's contracts take it; nothing for an
/// optional value left out.
pub(crate) fn answered<E: From<Error>>(
    nickel: &mut Nickel,
    wanted: Wanted<Known>,
    mut ask: impl FnMut(Asking<Known>) -> Result<Step<Known>, E>,
) -> Result<Option<Term>, E> {
    let mut step = wanted.ask();
    loop {
        step = match step {
            Step::Ask { asking } => ask(asking)?,
            Step::Check { field, term, next } => next.checked(taken(nickel, &field.field, &term)),
            Step::Open {
                field,
                path,
                tag,
                next,
            } => next.opened(data(nickel, &field, &path, tag)?),
            Step::Answered { answer } => return Ok(answer),
        };
    }
}

/// What the first contract on a field that tells a form says.
enum Shape {
    Choice(Variants),
    Switch,
    Text,
}

impl Shape {
    fn of(nickel: &mut Nickel, field: &Field) -> Option<Self> {
        field.pending_contracts.iter().find_map(|contract| {
            Self::of_type(&contract.label.typ).or_else(|| {
                let named = nickel.shallow(contract.contract.clone()).ok()?;
                Self::of_type(&named.as_type()?.typ)
            })
        })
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
                .and_then(Variants::new)
                .map(Self::Choice),
            _ => None,
        }
    }
}

fn form(
    nickel: &mut Nickel,
    path: &FieldPath,
    field: &Field,
    suggested: Option<NickelValue>,
) -> Form {
    match Shape::of(nickel, field) {
        Some(Shape::Choice(variants)) => Form::Choice {
            variants,
            suggested: suggested
                .and_then(|value| nickel.shallow(value).ok())
                .and_then(|value| Some(value.as_enum_variant()?.tag.label().to_owned())),
        },
        Some(Shape::Switch) => Form::Switch {
            suggested: evaluated(nickel, suggested)
                .and_then(|value| value.as_bool())
                .unwrap_or_default(),
        },
        Some(Shape::Text) => Form::Text {
            suggested: evaluated(nickel, suggested)
                .and_then(|value| Some(value.as_string()?.to_string()))
                .unwrap_or_default(),
        },
        None => Form::Term {
            suggested: shown(nickel, path, suggested),
        },
    }
}

/// The data a tag holds: a record where its contract makes one of an empty record, else one value.
fn data(
    nickel: &mut Nickel,
    Known { field, suggested }: &Known,
    path: &FieldPath,
    tag: String,
) -> Result<Data<Known>> {
    let suggested = suggested
        .clone()
        .and_then(|value| nickel.shallow(value).ok());
    let suggested = suggested.as_ref().and_then(NickelValue::as_enum_variant);
    let same = suggested.is_some_and(|variant| variant.tag.label() == tag);
    let suggested = suggested.and_then(|variant| variant.arg.clone());

    let empty = Term::Record(BTreeMap::new());
    let empty = Term::Variant(tag, Some(Box::new(empty)));
    let record = applied(nickel, field, &empty)
        .ok()
        .and_then(|variant| variant.as_enum_variant()?.arg.clone())
        .and_then(|data| nickel.shallow(data).ok())
        .filter(|data| data.as_record().is_some());
    let Some(record) = record else {
        return Ok(Data::Whole {
            suggested: shown(nickel, path, suggested.filter(|_| same)),
        });
    };

    let suggested = suggested.and_then(|data| nickel.shallow(data).ok());
    let suggested: BTreeMap<&str, NickelValue> = suggested
        .iter()
        .flat_map(nickel::fields)
        .filter_map(|(name, field)| Some((name, field.value_with_pending_contracts()?)))
        .collect();
    let mut given = BTreeMap::new();
    for (name, value) in suggested.iter().filter(|_| same) {
        if let Some(value) = evaluated(nickel, Some(value.clone())) {
            let value = project::evaluated(&path.child(name), &value)?;
            given.insert((*name).to_owned(), value);
        }
    }
    let wanted = nickel::fields(&record)
        .filter(|(_, field)| field.value.is_none() && !nickel::is_optional(field))
        .map(|(name, field)| {
            let path = path.child(name);
            let suggested = suggested.get(name).cloned();
            wanted(nickel, path, field.clone(), suggested)
        })
        .collect();
    Ok(Data::Record { given, wanted })
}

/// Whether a field's contracts take a term, or why not.
fn taken(nickel: &mut Nickel, field: &Field, term: &Term) -> Result<(), String> {
    applied(nickel, field, term)
        .and_then(|value| nickel.deep(value))
        .map(drop)
        .map_err(|error| nickel::headline(&error.to_string()).to_owned())
}

/// A term under a field's contracts, evaluated to its outermost constructor.
fn applied(nickel: &mut Nickel, field: &Field, term: &Term) -> Result<NickelValue> {
    let value = nickel.load_text(Path::new("gens init"), term.lines())?;
    let at = value.pos_idx();
    let contracts = field.pending_contracts.iter().cloned();
    nickel.shallow(RuntimeContract::apply_all(value, contracts, at))
}

fn evaluated(nickel: &mut Nickel, value: Option<NickelValue>) -> Option<NickelValue> {
    nickel.deep(value?).ok()
}

/// The value at a path as Nickel on one line; empty where it does not evaluate.
fn shown(nickel: &mut Nickel, path: &FieldPath, value: Option<NickelValue>) -> String {
    evaluated(nickel, value)
        .and_then(|value| project::evaluated(path, &value).ok())
        .map_or_else(String::new, |term| term.to_string())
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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use gens_project::{Prompt, Question};

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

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
        fn answer(&mut self, asking: Asking<Known>) -> TestResult<Step<Known>> {
            let Asking {
                refused,
                question,
                prompt,
            } = asking;
            self.asked.extend(refused.map(|why| format!("# {why}")));
            match prompt {
                Prompt::Choose {
                    options,
                    start,
                    next,
                } => {
                    let tags: Vec<&str> =
                        options.iter().map(|option| option.tag.as_str()).collect();
                    let offered = format!("{} of {}", tags[start], tags.join("/"));
                    let chosen = match self.next(question, &offered)? {
                        Answer::Pick(tag) => options.into_iter().find(|option| option.tag == tag),
                        Answer::Skip => None,
                        Answer::Say(_) | Answer::Type(_) => return Err("asked to pick".into()),
                    };
                    Ok(next.chosen(chosen))
                }
                Prompt::Confirm { suggested, next } => {
                    let answer = match self.next(question, &suggested.to_string())? {
                        Answer::Say(answer) => Some(answer),
                        Answer::Skip => None,
                        Answer::Pick(_) | Answer::Type(_) => return Err("asked yes or no".into()),
                    };
                    Ok(next.confirmed(answer))
                }
                Prompt::Type { offered, next } => {
                    let line = match self.next(question, &offered)? {
                        Answer::Type(text) => Some(text.to_owned()),
                        Answer::Skip => None,
                        Answer::Pick(_) | Answer::Say(_) => return Err("asked to type".into()),
                    };
                    Ok(next.typed(line))
                }
            }
        }

        fn next(&mut self, question: Question, offered: &str) -> TestResult<Answer> {
            let Question { message, help, .. } = question;
            self.asked.push(format!("{message} [{help}] {offered}"));
            Ok(self.answers.pop_front().ok_or("one question too many")?)
        }
    }

    /// The term answered for the field `v` of a Nickel record, and what was asked.
    fn asked(record: &str, answers: &[Answer]) -> TestResult<(Option<String>, Vec<String>)> {
        let mut nickel = Nickel::default();
        let record = nickel.load_text(Path::new("package"), record.to_owned())?;
        let record = nickel.shallow(record)?;
        let (_, field) = nickel::fields(&record)
            .find(|(name, _)| *name == "v")
            .ok_or("no field v")?;
        let mut script = Script {
            answers: answers.iter().copied().collect(),
            asked: Vec::new(),
        };
        let path = FieldPath::top("p").child("v");
        let suggested = field.value_with_pending_contracts();
        let wanted = wanted(&mut nickel, path, field.clone(), suggested);
        let answer = answered(&mut nickel, wanted, |asking| script.answer(asking))?;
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
    fn a_default_suggests_the_data_of_its_own_tag_only() -> TestResult {
        use Answer::{Pick, Type};
        let record = "{ v | [| 'Port Number, 'Name String |] | default = 'Port 80 }";
        for (tag, suggested) in [("Port", "80"), ("Name", "")] {
            let (_, asked) = asked(record, &[Pick(tag), Type("80")])?;
            assert!(
                asked[1].ends_with(&format!(", as Nickel] {suggested}")),
                "{asked:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_number_beyond_a_float_is_neither_suggested_nor_kept() -> TestResult {
        use Answer::{Pick, Type};
        let (_, offered) = asked("{ v | Number | default = 1e400 }", &[Type("80")])?;
        assert_eq!(offered, ["p.v [p.v: Number, as Nickel] "]);
        let record = r#"{
            v | [| 'Size { most | Number, note | String } |]
              | default = 'Size { most = 1e400, note = "" }
        }"#;
        let refused = asked(record, &[Pick("Size")]).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "p.v.most: the number lies beyond the range of a float"
        );
        Ok(())
    }

    #[test]
    fn the_mark_for_gens_init_is_no_contract_to_meet() -> TestResult {
        let record =
            "let gens = { Init = Dyn } in { v | Array Number | gens.Init | default = [80] }";
        let (_, asked) = asked(record, &[Answer::Type("[443]")])?;
        assert_eq!(asked, ["p.v [p.v: Array Number, as Nickel] [ 80 ]"]);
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
