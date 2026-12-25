//! An editor's session: the documents it holds, the projects they belong to, and what comes next
//! when it changes a document or asks about one. The session never reads or evaluates; each step
//! says what it waits for and takes the answer.

use std::collections::{BTreeMap, BTreeSet};
use std::ops;
use std::rc::Rc;
use std::time::Duration;
use std::vec::IntoIter;

use gens_outputs::{
    Address, Basis, DataFormat, Declaration, Definition, HeldValue, Keys, ProjectFile, Written,
};
use gens_project::DECLARATION;
use gens_registries::{Dir, FilePath};

use crate::diagnostic::{Diagnostic, Failure, Placed, Placing, Refused};
use crate::position::{Encoding, Lines, Place, Position, Range};
use crate::written::{Here, InFile, InList, Key, Search, here};

/// How long the editor stays quiet before the projects it changed are evaluated.
const PAUSE: Duration = Duration::from_millis(400);

/// The unsaved text of the Nickel files an editor holds, by path.
type Drafts = BTreeMap<FilePath, String>;

/// The documents an editor holds and the projects they belong to. It counts time from its start.
#[derive(Debug)]
pub struct Session {
    encoding: Encoding,
    documents: BTreeMap<FilePath, String>,
    projects: BTreeMap<Dir, Project>,
    changed: Option<Changed>,
}

/// The projects a change to a document touched, evaluated once the editor pauses.
#[derive(Debug)]
struct Changed {
    due: Duration,
    projects: BTreeSet<Dir>,
}

#[derive(Debug, Default)]
struct Project {
    /// None until something asks for it, and after a change.
    evaluated: Option<Rc<Evaluated>>,
    /// The files diagnostics were last published for.
    published: BTreeSet<FilePath>,
}

#[derive(Debug)]
struct Evaluated {
    outcome: Result<Declaration, String>,
    errors: Placed,
}

/// What an editor asks about a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// Where the value there comes from; in a Nickel file, what gens writes from it.
    Trace,
    /// Where the value there is set.
    Definition,
    /// Where the registries' entries alone write it.
    Default,
}

/// What an editor is told about a position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// gens knows nothing of it.
    Nothing,
    /// Its trace.
    Trace {
        /// As markdown.
        markdown: String,
        /// The range naming what is traced, where the file writes it.
        range: Option<Range>,
    },
    /// The places asked for.
    Places(Vec<Place>),
    /// The question has no answer, and why.
    Failed(String),
}

/// What a session does next.
#[derive(Debug)]
pub enum Step {
    /// Waits for the editor, or for the time [`Session::due`] names.
    Wait(Session),
    /// Evaluates a project.
    Evaluate(Evaluating),
    /// Reads a file.
    Read(Reading),
    /// Publishes a project's diagnostics.
    Publish(Publishing),
    /// Looks up what gens wrote into a file.
    LookUp(LookingUp),
    /// Finds the keys leading to a position in a data file.
    Locate {
        /// How the file is written.
        format: DataFormat,
        /// Its text.
        text: String,
        /// The byte the position is at.
        offset: usize,
        /// Takes the keys.
        next: Locating,
    },
    /// Reads a list a file holds.
    List(Listing),
    /// Traces an address.
    Trace(Tracing),
    /// Answers the question asked.
    Answer(Session, Answer),
}

/// A project to evaluate.
#[derive(Debug)]
pub struct Evaluating {
    session: Session,
    root: Dir,
    drafts: Drafts,
    then: Then,
}

/// What evaluating a project gives.
#[derive(Debug)]
pub enum Evaluation {
    /// What its packages declare, and what the layouts refuse of it now.
    Declared {
        /// What they declare.
        declaration: Declaration,
        /// What is refused.
        refused: Vec<Refused>,
    },
    /// Why it does not evaluate.
    Failed(Failure),
}

/// What an evaluated project is needed for.
#[derive(Debug)]
enum Then {
    /// Its diagnostics, before those of the projects after it.
    Publish(IntoIter<Dir>),
    /// The trace of what gens wrote at a position.
    Trace(Located),
    /// The places the values gens wrote at a position are set at, or their defaults'.
    Places(Located, Side),
    /// The traces of what gens writes from a position in a Nickel file.
    Survey(Survey),
}

#[derive(Debug, Clone, Copy)]
enum Side {
    Winner,
    Default,
}

/// A position in a file gens writes.
#[derive(Debug)]
struct Located {
    here: Here,
    range: Option<Range>,
    text: String,
}

/// The traces of what gens writes from a position in a Nickel file, project by project.
#[derive(Debug)]
struct Survey {
    file: FilePath,
    offset: usize,
    line: ops::Range<usize>,
    roots: IntoIter<Dir>,
    traced: Vec<String>,
}

/// A file to read.
#[derive(Debug)]
pub struct Reading {
    session: Session,
    file: FilePath,
    by: Reader,
}

#[derive(Debug)]
enum Reader {
    /// A file gens wrote, to find the position in.
    Written(Asked, Record),
    /// A Nickel file, to find the position in.
    Nickel(Asked),
    /// A file a value is written in, to place it.
    Place {
        defined: Definition,
        rest: IntoIter<Definition>,
        places: Vec<Place>,
    },
    /// A file a refused value is written in, to place the refusal.
    Refused {
        defined: Definition,
        refused: Refused,
        refusals: Box<Refusals>,
    },
}

/// The refusals of a project left to place.
#[derive(Debug)]
struct Refusals {
    root: Dir,
    drafts: Drafts,
    declaration: Declaration,
    left: IntoIter<Refused>,
    placed: Placed,
    then: Then,
}

/// A project's diagnostics to publish.
#[derive(Debug)]
pub struct Publishing {
    session: Session,
    diagnostics: Vec<(FilePath, Vec<Diagnostic>)>,
    rest: IntoIter<Dir>,
}

/// A question about a position.
#[derive(Debug)]
struct Asked {
    question: Question,
    file: FilePath,
    position: Position,
}

/// A file to look up in gens's record of the last sync.
#[derive(Debug)]
pub struct LookingUp {
    session: Session,
    asked: Asked,
}

/// What gens wrote into a file.
#[derive(Debug)]
pub struct Record {
    /// The root of the project the file belongs to.
    pub root: Dir,
    /// The file in it.
    pub file: ProjectFile,
    /// What gens wrote.
    pub written: Written,
}

/// A question about a position in a data file; it waits for the keys leading there.
#[derive(Debug)]
pub struct Locating {
    session: Session,
    asked: Asked,
    root: Dir,
    text: String,
    file: InFile,
}

/// A list a file holds, to read as data.
#[derive(Debug)]
pub struct Listing {
    session: Session,
    asked: Asked,
    root: Dir,
    text: String,
    list: InList,
}

/// An address to trace.
#[derive(Debug)]
pub struct Tracing {
    session: Session,
    root: Dir,
    evaluated: Rc<Evaluated>,
    drafts: Drafts,
    address: Address,
    of: Traced,
}

#[derive(Debug)]
enum Traced {
    Located {
        range: Option<Range>,
        text: String,
    },
    Survey {
        rest: IntoIter<Address>,
        survey: Survey,
    },
}

impl Session {
    /// A session whose editor counts characters by `encoding`.
    #[must_use]
    pub fn new(encoding: Encoding) -> Self {
        Self {
            encoding,
            documents: BTreeMap::new(),
            projects: BTreeMap::new(),
            changed: None,
        }
    }

    /// When the projects changed are evaluated, unless the editor says something before.
    #[must_use]
    pub fn due(&self) -> Option<Duration> {
        self.changed.as_ref().map(|changed| changed.due)
    }

    /// The editor stayed quiet until the time [`Self::due`] names.
    #[must_use]
    pub fn paused(mut self) -> Step {
        let changed = self.changed.take();
        self.publish(changed.into_iter().flat_map(|changed| changed.projects))
    }

    /// The editor opened a document.
    #[must_use]
    pub fn opened(mut self, file: FilePath, text: String) -> Step {
        let root = declared_by(&file);
        self.documents.insert(file, text);
        self.publish(root)
    }

    /// The editor changed a document `now`.
    #[must_use]
    pub fn changed(mut self, file: &FilePath, text: String, now: Duration) -> Self {
        self.documents.insert(file.to_owned(), text);
        self.touched(file, now);
        self
    }

    /// The editor closed a document `now`.
    #[must_use]
    pub fn closed(mut self, file: &FilePath, now: Duration) -> Self {
        if self.documents.remove(file).is_some() {
            self.touched(file, now);
        }
        self
    }

    /// The editor saved a document.
    #[must_use]
    pub fn saved(mut self, file: &FilePath) -> Step {
        for (root, project) in &mut self.projects {
            if root.contains(file) {
                project.evaluated = None;
            }
        }
        let open = self.open().into_iter();
        self.publish(open.filter(|root| root.contains(file)))
    }

    /// The editor asks about a position in a file.
    #[must_use]
    pub fn asked(self, question: Question, file: FilePath, position: Position) -> Step {
        Step::LookUp(LookingUp {
            session: self,
            asked: Asked {
                question,
                file,
                position,
            },
        })
    }

    /// The projects whose `gens.ncl` is open.
    fn open(&self) -> BTreeSet<Dir> {
        let declared = self.documents.keys().filter_map(declared_by);
        declared.collect()
    }

    /// Marks the projects a changed Nickel document may feed as not evaluated: a `gens.ncl`'s own
    /// project, and for any other Nickel file every project known; those with an open `gens.ncl`
    /// are evaluated again after a pause.
    fn touched(&mut self, file: &FilePath, now: Duration) {
        if !is_nickel(file) {
            return;
        }
        let open = self.open();
        let roots = match declared_by(file) {
            Some(root) => BTreeSet::from([root]),
            None => self.projects.keys().chain(&open).cloned().collect(),
        };
        for root in &roots {
            self.projects.entry(root.clone()).or_default().evaluated = None;
        }
        let mut projects = self.changed.take().map(|changed| changed.projects);
        let again = roots.intersection(&open).cloned();
        projects.get_or_insert_default().extend(again);
        let projects = projects.filter(|projects| !projects.is_empty());
        self.changed = projects.map(|projects| Changed {
            due: now + PAUSE,
            projects,
        });
    }

    fn drafts(&self) -> Drafts {
        let nickel = self.documents.iter().filter(|(file, _)| is_nickel(file));
        nickel
            .map(|(file, text)| (file.clone(), text.clone()))
            .collect()
    }

    /// Goes on with a project evaluated as a check evaluates it, with its open Nickel documents
    /// as the editor holds them; once until a change.
    fn evaluated(self, root: Dir, then: Then) -> Step {
        let project = self.projects.get(&root);
        match project.and_then(|project| project.evaluated.clone()) {
            Some(evaluated) => self.go_on(root, evaluated, then),
            None => Step::Evaluate(Evaluating {
                drafts: self.drafts(),
                session: self,
                root,
                then,
            }),
        }
    }

    fn keep(mut self, root: Dir, evaluated: Evaluated, then: Then) -> Step {
        let evaluated = Rc::new(evaluated);
        let project = self.projects.entry(root.clone()).or_default();
        project.evaluated = Some(Rc::clone(&evaluated));
        self.go_on(root, evaluated, then)
    }

    fn go_on(self, root: Dir, evaluated: Rc<Evaluated>, then: Then) -> Step {
        match then {
            Then::Publish(rest) => self.published(&root, &evaluated.errors, rest),
            Then::Trace(Located { here, range, text }) => Step::Trace(Tracing {
                drafts: self.drafts(),
                session: self,
                root,
                evaluated,
                address: here.address,
                of: Traced::Located { range, text },
            }),
            Then::Places(located, side) => match &evaluated.outcome {
                Ok(declaration) => {
                    let mut defined: Vec<Definition> = located
                        .here
                        .written
                        .iter()
                        .filter_map(|address| match side {
                            Side::Winner => declaration.definition(address),
                            Side::Default => declaration.default_at(address),
                        })
                        .cloned()
                        .collect();
                    defined.dedup();
                    self.placed(defined.into_iter(), Vec::new())
                }
                Err(why) => Step::Answer(self, Answer::Failed(why.clone())),
            },
            Then::Survey(survey) => {
                let written = match &evaluated.outcome {
                    Ok(declared) => declared.defined_at(&survey.file, survey.offset, &survey.line),
                    Err(_) => Vec::new(),
                };
                self.surveyed(root, evaluated, written.into_iter(), survey)
            }
        }
    }

    /// Publishes the errors evaluating some projects gives, one project after the other.
    fn publish(self, roots: impl IntoIterator<Item = Dir>) -> Step {
        let mut roots = roots.into_iter().collect::<Vec<_>>().into_iter();
        match roots.next() {
            Some(root) => self.evaluated(root, Then::Publish(roots)),
            None => Step::Wait(self),
        }
    }

    /// Publishes a project's errors, and clears those published before in other files.
    fn published(mut self, root: &Dir, errors: &Placed, rest: IntoIter<Dir>) -> Step {
        let mut errors = errors.clone();
        errors.entry(root.file(DECLARATION)).or_default();
        let project = self.projects.entry(root.to_owned()).or_default();
        let files = errors.keys().cloned().collect();
        let before = std::mem::replace(&mut project.published, files);
        let gone = before.into_iter().filter(|file| !errors.contains_key(file));
        let cleared: Vec<_> = gone.map(|file| (file, Vec::new())).collect();
        Step::Publish(Publishing {
            session: self,
            diagnostics: cleared.into_iter().chain(errors).collect(),
            rest,
        })
    }

    /// Finds what gens wrote at the position asked about.
    fn searched(self, asked: Asked, root: Dir, text: String, search: Search) -> Step {
        let here = match search {
            Search::List(list) => {
                return Step::List(Listing {
                    session: self,
                    asked,
                    root,
                    text,
                    list,
                });
            }
            Search::Keys(file) => {
                return Step::Locate {
                    format: file.format,
                    text: text.clone(),
                    offset: file.offset,
                    next: Locating {
                        session: self,
                        asked,
                        root,
                        text,
                        file,
                    },
                };
            }
            Search::Found(None) => return self.elsewhere(asked),
            Search::Found(Some(here)) => here,
        };
        let lines = Lines::new(&text);
        let named = here.span.as_ref();
        let range = named.map(|span| lines.range(span, self.encoding));
        let located = Located { here, range, text };
        let then = match asked.question {
            Question::Trace => Then::Trace(located),
            Question::Definition => Then::Places(located, Side::Winner),
            Question::Default => Then::Places(located, Side::Default),
        };
        self.evaluated(root, then)
    }

    /// Answers about a position where gens wrote nothing.
    fn elsewhere(self, asked: Asked) -> Step {
        if asked.question != Question::Trace || !is_nickel(&asked.file) {
            return Step::Answer(self, Answer::Nothing);
        }
        match self.documents.get(&asked.file).cloned() {
            Some(text) => self.survey(asked, &text),
            None => Step::Read(Reading {
                session: self,
                file: asked.file.clone(),
                by: Reader::Nickel(asked),
            }),
        }
    }

    /// Traces what gens writes from the value defined at a position in a Nickel file, or from the
    /// registries' default overridden there.
    fn survey(self, asked: Asked, text: &str) -> Step {
        let lines = Lines::new(text);
        let Some(offset) = lines.offset(asked.position, self.encoding) else {
            return Step::Answer(self, Answer::Nothing);
        };
        let start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
        let end = text[offset..]
            .find('\n')
            .map_or(text.len(), |at| offset + at);
        let mut roots: BTreeSet<Dir> = self.projects.keys().cloned().collect();
        roots.extend(declared_by(&asked.file));
        self.surveying(Survey {
            file: asked.file,
            offset,
            line: start..end,
            roots: roots.into_iter().collect::<Vec<_>>().into_iter(),
            traced: Vec::new(),
        })
    }

    fn surveying(self, mut survey: Survey) -> Step {
        match survey.roots.next() {
            Some(root) => self.evaluated(root, Then::Survey(survey)),
            None if survey.traced.is_empty() => Step::Answer(self, Answer::Nothing),
            None => {
                let markdown = survey.traced.join("\n---\n\n");
                let range = None;
                Step::Answer(self, Answer::Trace { markdown, range })
            }
        }
    }

    fn surveyed(
        self,
        root: Dir,
        evaluated: Rc<Evaluated>,
        mut written: IntoIter<Address>,
        survey: Survey,
    ) -> Step {
        match written.next() {
            Some(address) => Step::Trace(Tracing {
                drafts: self.drafts(),
                session: self,
                root,
                evaluated,
                address,
                of: Traced::Survey {
                    rest: written,
                    survey,
                },
            }),
            None => self.surveying(survey),
        }
    }

    /// Answers with the places of what is left of some definitions.
    fn placed(self, mut left: IntoIter<Definition>, mut places: Vec<Place>) -> Step {
        while let Some(defined) = left.next() {
            match self.documents.get(&defined.file) {
                Some(text) => places.push(place(&defined, text, self.encoding)),
                None => {
                    return Step::Read(Reading {
                        session: self,
                        file: defined.file.clone(),
                        by: Reader::Place {
                            defined,
                            rest: left,
                            places,
                        },
                    });
                }
            }
        }
        let answer = if places.is_empty() {
            Answer::Nothing
        } else {
            Answer::Places(places)
        };
        Step::Answer(self, answer)
    }

    /// Places the refusals left of an evaluated project.
    fn refusals(self, mut refusals: Refusals) -> Step {
        while let Some(refused) = refusals.left.next() {
            let address = Address::unit(refused.file.clone(), refused.unit.clone());
            let defined = refusals.declaration.definition(&address).cloned();
            let draft = defined.as_ref();
            let draft = draft.and_then(|defined| refusals.drafts.get(&defined.file).cloned());
            match (defined, draft) {
                (Some(defined), None) => {
                    return Step::Read(Reading {
                        session: self,
                        file: defined.file.clone(),
                        by: Reader::Refused {
                            defined,
                            refused,
                            refusals: Box::new(refusals),
                        },
                    });
                }
                (Some(defined), Some(text)) => {
                    refusals.place(refused, Some((&defined, &text)), self.encoding);
                }
                (None, _) => refusals.place(refused, None, self.encoding),
            }
        }
        let Refusals {
            root,
            declaration,
            placed,
            then,
            ..
        } = refusals;
        let evaluated = Evaluated {
            outcome: Ok(declaration),
            errors: placed,
        };
        self.keep(root, evaluated, then)
    }
}

impl Refusals {
    fn place(&mut self, refused: Refused, at: Option<(&Definition, &str)>, encoding: Encoding) {
        let placing = Placing {
            declaration: &self.root.file(DECLARATION),
            drafts: &self.drafts,
            encoding,
        };
        placing.refused(&mut self.placed, refused, at);
    }
}

impl Evaluating {
    /// The project's root.
    #[must_use]
    pub fn root(&self) -> &Dir {
        &self.root
    }

    /// The unsaved text of the Nickel files the editor holds.
    #[must_use]
    pub fn drafts(&self) -> &BTreeMap<FilePath, String> {
        &self.drafts
    }

    /// Goes on with the project evaluated.
    #[must_use]
    pub fn evaluated(self, evaluation: Evaluation) -> Step {
        let Self {
            session,
            root,
            drafts,
            then,
        } = self;
        match evaluation {
            Evaluation::Declared {
                declaration,
                refused,
            } => session.refusals(Refusals {
                root,
                drafts,
                declaration,
                left: refused.into_iter(),
                placed: Placed::new(),
                then,
            }),
            Evaluation::Failed(failure) => {
                let placing = Placing {
                    declaration: &root.file(DECLARATION),
                    drafts: &drafts,
                    encoding: session.encoding,
                };
                let errors = placing.failure(&failure);
                let evaluated = Evaluated {
                    outcome: Err(failure.text()),
                    errors,
                };
                session.keep(root, evaluated, then)
            }
        }
    }
}

impl Reading {
    /// The file.
    #[must_use]
    pub fn file(&self) -> &FilePath {
        &self.file
    }

    /// Goes on with the file's text, or why it has none.
    #[must_use]
    pub fn read(self, text: Result<String, String>) -> Step {
        let Self { session, by, .. } = self;
        match (by, text) {
            (Reader::Written(asked, record), Ok(text)) => record.searched(session, asked, text),
            (Reader::Nickel(asked), Ok(text)) => session.survey(asked, &text),
            (
                Reader::Place {
                    defined,
                    rest,
                    mut places,
                },
                Ok(text),
            ) => {
                places.push(place(&defined, &text, session.encoding));
                session.placed(rest, places)
            }
            (Reader::Written(..) | Reader::Nickel(_) | Reader::Place { .. }, Err(why)) => {
                Step::Answer(session, Answer::Failed(why))
            }
            (
                Reader::Refused {
                    defined,
                    refused,
                    mut refusals,
                },
                text,
            ) => {
                let at = text.as_deref().ok().map(|text| (&defined, text));
                refusals.place(refused, at, session.encoding);
                session.refusals(*refusals)
            }
        }
    }
}

impl Publishing {
    /// The diagnostics of each file; none for a file that has none any more.
    #[must_use]
    pub fn diagnostics(&self) -> &[(FilePath, Vec<Diagnostic>)] {
        &self.diagnostics
    }

    /// Goes on once they are published.
    #[must_use]
    pub fn published(self) -> Step {
        self.session.publish(self.rest)
    }
}

impl LookingUp {
    /// The file.
    #[must_use]
    pub fn file(&self) -> &FilePath {
        &self.asked.file
    }

    /// Goes on with what gens wrote into the file, none for a file gens does not write; or why
    /// that is not known.
    #[must_use]
    pub fn looked_up(self, record: Result<Option<Record>, String>) -> Step {
        let Self { session, asked } = self;
        match record {
            Ok(Some(record)) => match session.documents.get(&asked.file).cloned() {
                Some(text) => record.searched(session, asked, text),
                None => Step::Read(Reading {
                    session,
                    file: asked.file.clone(),
                    by: Reader::Written(asked, record),
                }),
            },
            Ok(None) => session.elsewhere(asked),
            Err(why) => Step::Answer(session, Answer::Failed(why)),
        }
    }
}

impl Record {
    fn searched(self, session: Session, asked: Asked, text: String) -> Step {
        let Self {
            root,
            file,
            written,
        } = self;
        let offset = Lines::new(&text).offset(asked.position, session.encoding);
        let search = here(file, written, offset);
        session.searched(asked, root, text, search)
    }
}

impl Locating {
    /// Goes on with the keys leading to the position, outermost first.
    #[must_use]
    pub fn located(self, keys: Vec<Key>) -> Step {
        let Self {
            session,
            asked,
            root,
            text,
            file,
        } = self;
        session.searched(asked, root, text, file.located(keys))
    }
}

impl Listing {
    /// The file.
    #[must_use]
    pub fn file(&self) -> &FilePath {
        &self.asked.file
    }

    /// The file's text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The keys leading to the list.
    #[must_use]
    pub fn list(&self) -> &Keys {
        self.list.list()
    }

    /// Goes on with what the file holds there; none where that cannot be read.
    #[must_use]
    pub fn held(self, held: Option<&HeldValue>) -> Step {
        let Self {
            session,
            asked,
            root,
            text,
            list,
        } = self;
        session.searched(asked, root, text, list.held(held))
    }
}

impl Tracing {
    /// The project's root.
    #[must_use]
    pub fn root(&self) -> &Dir {
        &self.root
    }

    /// The address.
    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// What to trace it by: the project evaluated, or gens's record where it does not evaluate.
    #[must_use]
    pub fn basis(&self) -> Basis<'_> {
        match &self.evaluated.outcome {
            Ok(declaration) => Basis::Evaluated(declaration),
            Err(why) => Basis::Recorded(why.clone()),
        }
    }

    /// The file's text as the question found it; none for the text the project holds.
    #[must_use]
    pub fn held(&self) -> Option<&str> {
        match &self.of {
            Traced::Located { text, .. } => Some(text),
            Traced::Survey { .. } => None,
        }
    }

    /// The unsaved text of the Nickel files the editor holds.
    #[must_use]
    pub fn drafts(&self) -> &BTreeMap<FilePath, String> {
        &self.drafts
    }

    /// Goes on with the trace as markdown, none where the address cannot be traced. `unsaved`
    /// says whether a Nickel file the editor holds differs from the disk.
    #[must_use]
    pub fn traced(self, markdown: Option<String>, unsaved: bool) -> Step {
        let Self {
            session,
            root,
            evaluated,
            address,
            of,
            ..
        } = self;
        let markdown = markdown.map(|mut markdown| {
            if unsaved && evaluated.outcome.is_ok() {
                markdown.push_str("\n_From the Nickel files as the editor holds them, unsaved._\n");
            }
            markdown
        });
        match of {
            Traced::Located { range, .. } => {
                let answer = markdown.map_or(Answer::Nothing, |markdown| Answer::Trace {
                    markdown,
                    range,
                });
                Step::Answer(session, answer)
            }
            Traced::Survey { rest, mut survey } => {
                let traced = markdown.map(|markdown| format!("`{address}`\n\n{markdown}"));
                survey.traced.extend(traced);
                session.surveyed(root, evaluated, rest, survey)
            }
        }
    }
}

fn place(defined: &Definition, text: &str, encoding: Encoding) -> Place {
    Place {
        file: defined.file.clone(),
        range: Lines::new(text).range(&defined.span, encoding),
    }
}

fn is_nickel(file: &FilePath) -> bool {
    file.has_extension("ncl")
}

/// The root of the project whose `gens.ncl` a file is.
fn declared_by(file: &FilePath) -> Option<Dir> {
    file.is_named(DECLARATION).then(|| file.dir())
}

#[cfg(test)]
mod tests {
    use gens_outputs::{
        Acquired, Origin, Output, OutputFile, OutputUnit, OutputValues, Places, Policy, Reach,
        Source, Text, UnitPath, UnitSite, Value, Whence, Written, WrittenText, WrittenUnit,
        WrittenValues,
    };

    use super::*;
    use crate::fixture::{dir, source};
    use crate::written::KeyName;

    const DECLARED: &str = "/project/gens.ncl";
    const PACKAGE: &str = "/registry/main.ncl";

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn opened(file: &str, text: &str) -> Step {
        Session::new(Encoding::Utf16).opened(source(file), text.to_owned())
    }

    fn evaluates(step: Step) -> Evaluating {
        let Step::Evaluate(evaluating) = step else {
            panic!("evaluates nothing: {step:?}");
        };
        evaluating
    }

    fn waits(step: Step) -> Session {
        let Step::Wait(session) = step else {
            panic!("goes on: {step:?}");
        };
        session
    }

    fn answers(step: Step) -> Answer {
        let Step::Answer(_, answer) = step else {
            panic!("answers nothing: {step:?}");
        };
        answer
    }

    /// How many diagnostics a step publishes for each file, and what comes after.
    fn publishes(step: Step) -> (Vec<(String, usize)>, Step) {
        let Step::Publish(publishing) = step else {
            panic!("publishes nothing: {step:?}");
        };
        let counted = publishing.diagnostics().iter().map(|(file, diagnostics)| {
            let file = file.to_string();
            (file, diagnostics.len())
        });
        (counted.collect(), publishing.published())
    }

    fn failed(why: &str) -> Evaluation {
        Evaluation::Failed(Failure::Said(why.to_owned()))
    }

    /// A project whose package writes `file`, in the package's text at `at`.
    fn declaring(file: &str, written: OutputFile) -> Evaluation {
        let output = Output {
            origin: Origin::new("p".into(), "p.outputs".to_owned()),
            reach: Reach::Direct,
            files: BTreeMap::from([(ProjectFile::parse(file).unwrap(), written)]),
        };
        let declaration =
            Declaration::combine([output.claims(None)], Places::new(dir("/project"), [], []));
        Evaluation::Declared {
            declaration: declaration.unwrap(),
            refused: Vec::new(),
        }
    }

    fn at(file: &str, span: ops::Range<usize>) -> Definition {
        Definition {
            file: source(file),
            span,
        }
    }

    fn whole(defined: Definition) -> OutputFile {
        OutputFile::Whole(Text {
            body: "echo\n".to_owned(),
            policy: Policy::Enforce,
            defined: Some(defined),
            executable: false,
        })
    }

    fn values(units: impl IntoIterator<Item = (Keys, Definition)>) -> OutputFile {
        let units = units.into_iter().map(|(unit, defined)| {
            let written = OutputUnit {
                value: Ok(Value::Boolean(true)),
                policy: Policy::Enforce,
                comments: Vec::new(),
                inner: None,
                own: vec![defined],
                named: None,
            };
            (UnitSite::from(unit), written)
        });
        OutputFile::Values(OutputValues {
            format: DataFormat::Toml,
            units: units.collect(),
            containers: BTreeMap::new(),
            refused: BTreeMap::new(),
        })
    }

    /// Goes on with the record of a file the last sync wrote whole.
    fn recorded(step: Step, file: &str) -> Step {
        let Step::LookUp(looking_up) = step else {
            panic!("looks nothing up: {step:?}");
        };
        let written = Written::Whole(WrittenText {
            kept: gens_outputs::Kept::Merged("echo\n".to_owned()),
            origin: Origin::new("p".into(), "p.outputs".to_owned()),
            registry: None,
            source: Source::Project,
        });
        looking_up.looked_up(Ok(Some(Record {
            root: dir("/project"),
            file: ProjectFile::parse(file).unwrap(),
            written,
        })))
    }

    fn line(line: u32) -> Position {
        Position { line, character: 0 }
    }

    #[test]
    fn a_change_is_evaluated_once_the_editor_pauses() {
        let evaluated = evaluates(opened(DECLARED, "1")).evaluated(failed("no"));
        let session = waits(publishes(evaluated).1);
        assert_eq!(session.due(), None);
        let session = session.changed(&source(DECLARED), "2".to_owned(), ms(1000));
        assert_eq!(session.due(), Some(ms(1400)));
        let session = session.changed(&source(DECLARED), "3".to_owned(), ms(1300));
        assert_eq!(session.due(), Some(ms(1700)));
        let evaluating = evaluates(session.paused());
        assert_eq!(evaluating.root(), &dir("/project"));
        let held = Drafts::from([(source(DECLARED), "3".to_owned())]);
        assert_eq!(*evaluating.drafts(), held);
        let session = waits(publishes(evaluating.evaluated(failed("no"))).1);
        assert_eq!(session.due(), None);
        waits(session.paused());
    }

    #[test]
    fn a_change_evaluates_the_open_projects_it_may_feed() {
        let open = |session: Session, file: &str| {
            let evaluating = evaluates(session.opened(source(file), String::new()));
            waits(publishes(evaluating.evaluated(failed("no"))).1)
        };
        let session = open(Session::new(Encoding::Utf16), "/a/gens.ncl");
        let session = open(session, "/b/gens.ncl");
        let change = |session: Session, file: &str| {
            session.changed(&source(file), String::new(), Duration::ZERO)
        };
        let session = change(session, "/a/Cargo.toml");
        assert_eq!(session.due(), None);
        let evaluating = evaluates(change(session, "/b/gens.ncl").paused());
        assert_eq!(evaluating.root(), &dir("/b"));
        let session = waits(publishes(evaluating.evaluated(failed("no"))).1);
        let first = evaluates(change(session, PACKAGE).paused());
        assert_eq!(first.root(), &dir("/a"));
        let (_, second) = publishes(first.evaluated(failed("no")));
        assert_eq!(evaluates(second).root(), &dir("/b"));
    }

    #[test]
    fn two_projects_changed_in_one_pause_are_both_evaluated() {
        let session = Session::new(Encoding::Utf16);
        let session = ["/a/gens.ncl", "/b/gens.ncl"]
            .iter()
            .fold(session, |session, file| {
                let evaluating = evaluates(session.opened(source(file), String::new()));
                let session = waits(publishes(evaluating.evaluated(failed("no"))).1);
                session.changed(&source(file), "1".to_owned(), ms(0))
            });
        let first = evaluates(session.paused());
        assert_eq!(first.root(), &dir("/a"));
        let (_, second) = publishes(first.evaluated(failed("no")));
        assert_eq!(evaluates(second).root(), &dir("/b"));
    }

    #[test]
    fn a_closed_document_is_read_from_the_disk_again() {
        let evaluated = evaluates(opened(DECLARED, "{}")).evaluated(failed("no"));
        let session = waits(publishes(evaluated).1);
        let session = waits(session.opened(source(PACKAGE), "1".to_owned()));
        let session = session.closed(&source(PACKAGE), ms(0));
        let evaluating = evaluates(session.paused());
        let held = Drafts::from([(source(DECLARED), "{}".to_owned())]);
        assert_eq!(*evaluating.drafts(), held);
        let session = waits(publishes(evaluating.evaluated(failed("no"))).1);
        let session = session.closed(&source(DECLARED), ms(500));
        let session = session.changed(&source(PACKAGE), "2".to_owned(), ms(600));
        assert_eq!(session.due(), None);
    }

    #[test]
    fn a_save_evaluates_the_projects_around_the_file() {
        let evaluated = evaluates(opened("/a/gens.ncl", "")).evaluated(failed("no"));
        let session = waits(publishes(evaluated).1);
        let evaluated = evaluates(session.opened(source("/b/gens.ncl"), String::new()));
        let session = waits(publishes(evaluated.evaluated(failed("no"))).1);
        let evaluating = evaluates(session.saved(&source("/a/lib/x.ncl")));
        assert_eq!(evaluating.root(), &dir("/a"));
        waits(publishes(evaluating.evaluated(failed("no"))).1);
    }

    #[test]
    fn a_question_reuses_the_evaluation_until_a_save() {
        let project = || declaring("run.sh", whole(at(PACKAGE, 0..1)));
        let evaluated = evaluates(opened(DECLARED, "{}")).evaluated(project());
        let session = waits(publishes(evaluated).1);
        let script = source("/project/run.sh");
        let ask = |session: Session| {
            let asked = session.asked(Question::Trace, script.clone(), line(0));
            let Step::Read(reading) = recorded(asked, "run.sh") else {
                panic!("reads no file");
            };
            assert_eq!(reading.file(), &script);
            reading.read(Ok("echo mine\n".to_owned()))
        };
        let Step::Trace(tracing) = ask(session) else {
            panic!("traces nothing");
        };
        assert_eq!(tracing.address().to_string(), "run.sh");
        assert_eq!(tracing.held(), Some("echo mine\n"));
        let Step::Answer(session, answer) = tracing.traced(Some("traced".to_owned()), false) else {
            panic!("answers nothing");
        };
        let markdown = "traced".to_owned();
        let range = None;
        assert_eq!(answer, Answer::Trace { markdown, range });
        let saved = evaluates(session.saved(&script)).evaluated(project());
        waits(publishes(saved).1);
    }

    #[test]
    fn a_project_without_errors_any_more_clears_them() {
        let step = evaluates(opened(DECLARED, "{}")).evaluated(refused());
        let Step::Read(reading) = step else {
            panic!("reads no file: {step:?}");
        };
        let (_, step) = publishes(reading.read(Ok("{ x = 1 }".to_owned())));
        let evaluating = evaluates(waits(step).saved(&source(DECLARED)));
        let clean = declaring("run.sh", whole(at(PACKAGE, 0..1)));
        let (counted, step) = publishes(evaluating.evaluated(clean));
        let cleared = [(DECLARED.to_owned(), 0), (PACKAGE.to_owned(), 0)];
        assert_eq!(BTreeSet::from_iter(counted), BTreeSet::from(cleared));
        let evaluating = evaluates(waits(step).saved(&source(DECLARED)));
        let (counted, _) = publishes(evaluating.evaluated(failed("no")));
        assert_eq!(counted, [(DECLARED.to_owned(), 1)]);
    }

    /// A value the package writes at `2..3` that a layout refuses.
    fn refused() -> Evaluation {
        let written = values([(Keys::top("x"), at(PACKAGE, 2..3))]);
        let Evaluation::Declared { declaration, .. } = declaring("a.toml", written) else {
            panic!("declares nothing");
        };
        Evaluation::Declared {
            declaration,
            refused: vec![Refused {
                file: ProjectFile::parse("a.toml").unwrap(),
                unit: UnitPath::from(Keys::top("x")),
                reason: "crowded".to_owned(),
            }],
        }
    }

    #[test]
    fn a_refusal_lands_at_the_value_refused_and_atop_a_gens_ncl_in_sight() {
        let step = evaluates(opened(DECLARED, "{}")).evaluated(refused());
        let Step::Read(reading) = step else {
            panic!("reads no file: {step:?}");
        };
        assert_eq!(reading.file(), &source(PACKAGE));
        let (counted, step) = publishes(reading.read(Ok("{ x = 1 }".to_owned())));
        let both = [(DECLARED.to_owned(), 1), (PACKAGE.to_owned(), 1)];
        assert_eq!(counted, both);
        let session = waits(waits(step).opened(source(PACKAGE), "{ x = 1 }".to_owned()));
        let evaluating = evaluates(session.saved(&source(DECLARED)));
        let (counted, _) = publishes(evaluating.evaluated(refused()));
        assert_eq!(counted, [(DECLARED.to_owned(), 0), (PACKAGE.to_owned(), 1)]);
    }

    #[test]
    fn a_line_of_a_nickel_file_is_traced_by_what_gens_writes_from_it() {
        let text = "{\n  p.x = 1,\n}\n";
        let project = declaring("run.sh", whole(at(DECLARED, 4..11)));
        let evaluated = evaluates(opened(DECLARED, text)).evaluated(project);
        let session = waits(publishes(evaluated).1);
        let ask = |session: Session, question| {
            let step = session.asked(question, source(DECLARED), line(1));
            let Step::LookUp(looking_up) = step else {
                panic!("looks nothing up: {step:?}");
            };
            looking_up.looked_up(Ok(None))
        };
        let Step::Trace(tracing) = ask(session, Question::Trace) else {
            panic!("traces nothing");
        };
        assert_eq!(tracing.address().to_string(), "run.sh");
        assert_eq!(tracing.held(), None);
        let Step::Answer(session, answer) = tracing.traced(Some("traced".to_owned()), true) else {
            panic!("answers nothing");
        };
        let markdown =
            "`run.sh`\n\ntraced\n_From the Nickel files as the editor holds them, unsaved._\n";
        let markdown = markdown.to_owned();
        let range = None;
        assert_eq!(answer, Answer::Trace { markdown, range });
        let elsewhere = ask(session, Question::Definition);
        assert_eq!(answers(elsewhere), Answer::Nothing);
    }

    #[test]
    fn a_position_gens_writes_nothing_from_has_no_trace() {
        let session = Session::new(Encoding::Utf16);
        let ask = |session: Session, file: &str| {
            let Step::LookUp(looking_up) = session.asked(Question::Trace, source(file), line(0))
            else {
                panic!("looks nothing up");
            };
            looking_up.looked_up(Ok(None))
        };
        let Step::Answer(session, answer) = ask(session, "/project/Cargo.toml") else {
            panic!("answers nothing");
        };
        assert_eq!(answer, Answer::Nothing);
        let Step::Read(reading) = ask(session, DECLARED) else {
            panic!("reads no file");
        };
        let evaluating = evaluates(reading.read(Ok("{\n}\n".to_owned())));
        assert_eq!(evaluating.root(), &dir("/project"));
        let elsewhere = declaring("run.sh", whole(at(PACKAGE, 0..1)));
        assert_eq!(answers(evaluating.evaluated(elsewhere)), Answer::Nothing);
    }

    #[test]
    fn a_trace_by_the_last_syncs_record_owes_nothing_to_unsaved_files() {
        let evaluated = evaluates(opened(DECLARED, "{")).evaluated(failed("unclosed"));
        let session = waits(publishes(evaluated).1);
        let asked = session.asked(Question::Trace, source("/project/run.sh"), line(0));
        let Step::Read(reading) = recorded(asked, "run.sh") else {
            panic!("reads no file");
        };
        let Step::Trace(tracing) = reading.read(Ok(String::new())) else {
            panic!("traces nothing");
        };
        assert!(matches!(tracing.basis(), Basis::Recorded(why) if why == "unclosed"));
        let markdown = "traced".to_owned();
        let range = None;
        let answer = answers(tracing.traced(Some(markdown.clone()), true));
        assert_eq!(answer, Answer::Trace { markdown, range });
    }

    #[test]
    fn values_set_at_one_place_have_one_definition() {
        let list = "[t]\nx = 1\ny = 2\n";
        let units = || ["x", "y"].map(|name| Keys::top("t").child(name));
        let place = || at(DECLARED, 0..1);
        let project = declaring("a.toml", values(units().map(|unit| (unit, place()))));
        let evaluated = evaluates(opened(DECLARED, "{}")).evaluated(project);
        let session = waits(publishes(evaluated).1);
        let asked = session.asked(Question::Definition, source("/project/a.toml"), line(0));
        let Step::LookUp(looking_up) = asked else {
            panic!("looks nothing up");
        };
        let written = |unit: Keys| {
            let written = WrittenUnit {
                entry: gens_outputs::Entry {
                    hash: [0; 32].into(),
                    policy: Policy::Enforce,
                },
                from: Whence::Recorded {
                    origin: Origin::new("p".into(), "p.outputs".to_owned()),
                    source: Source::Registry,
                    acquired: Acquired::Wrote,
                },
            };
            (unit.into(), written)
        };
        let step = looking_up.looked_up(Ok(Some(Record {
            root: dir("/project"),
            file: ProjectFile::parse("a.toml").unwrap(),
            written: Written::Values(WrittenValues {
                format: DataFormat::Toml,
                units: units().map(written).into(),
                unaddressed: BTreeMap::new(),
                comments: BTreeMap::new(),
                made: BTreeSet::new(),
                registries: BTreeMap::new(),
                containers: BTreeMap::new(),
                created: false,
            }),
        })));
        let Step::Read(reading) = step else {
            panic!("reads no file");
        };
        let Step::Locate {
            format: DataFormat::Toml,
            text,
            offset: 0,
            next,
        } = reading.read(Ok(list.to_owned()))
        else {
            panic!("asks for no keys");
        };
        assert_eq!(text, list);
        let table = Key {
            name: KeyName::Field("t".to_owned()),
            span: 0..3,
        };
        let Answer::Places(places) = answers(next.located(vec![table])) else {
            panic!("places nothing");
        };
        assert_eq!(places.len(), 1);
    }

    #[test]
    fn a_definition_is_placed_in_the_text_the_editor_holds() {
        let project = declaring("run.sh", whole(at(DECLARED, 2..3)));
        let evaluated = evaluates(opened(DECLARED, "\n\nx")).evaluated(project);
        let session = waits(publishes(evaluated).1);
        let asked = session.asked(Question::Definition, source("/project/run.sh"), line(0));
        let Step::Read(reading) = recorded(asked, "run.sh") else {
            panic!("reads no file");
        };
        let range = Range {
            start: line(2),
            end: Position {
                line: 2,
                character: 1,
            },
        };
        let file = source(DECLARED);
        assert_eq!(
            answers(reading.read(Ok(String::new()))),
            Answer::Places(vec![Place { file, range }])
        );
    }

    #[test]
    fn a_definition_in_a_project_that_does_not_evaluate_is_an_error() {
        let evaluated = evaluates(opened(DECLARED, "{")).evaluated(failed("unclosed"));
        let session = waits(publishes(evaluated).1);
        let asked = session.asked(Question::Definition, source("/project/run.sh"), line(0));
        let Step::Read(reading) = recorded(asked, "run.sh") else {
            panic!("reads no file");
        };
        let answer = answers(reading.read(Ok(String::new())));
        assert_eq!(answer, Answer::Failed("unclosed".to_owned()));
    }
}
