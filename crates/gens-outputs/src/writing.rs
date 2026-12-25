//! What a sync writes, one file after another, and the state it leaves.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::file::ProjectFile;
use crate::hash::TextHash;
use crate::record::Record;
use crate::state::{State, Written, WrittenText};
use crate::sync::{Sync, SyncError, Untouched};
use crate::text::{PlannedText, TextWrite};

/// What a sync writes that can make every change: first the values, which are planned together,
/// then the files written whole.
#[derive(Debug)]
#[must_use]
pub struct Writes<'a> {
    pub(crate) sync: Sync<'a>,
    pub(crate) untouched: Untouched,
    pub(crate) absent: BTreeSet<ProjectFile>,
    pub(crate) values: BTreeSet<ProjectFile>,
    pub(crate) texts: Vec<PlannedText>,
}

/// The values a sync wrote.
#[derive(Debug, Default)]
pub struct Carried {
    /// The records of the files that hold what was planned, those that needed no write among them.
    pub values: BTreeMap<ProjectFile, Record>,
    /// Why it stopped before the others.
    pub stopped: Option<Stop>,
}

/// Where a sync stands that writes.
#[derive(Debug)]
#[must_use]
pub enum WriteStep<'a> {
    /// Write a file whole, if it still holds what the plan read.
    Write {
        /// The file.
        file: ProjectFile,
        /// The hash of what the plan read, none where the file was absent.
        read: Option<TextHash>,
        /// What there is to do to it.
        write: TextWrite,
        /// Takes how that went.
        next: Writing<'a>,
    },
    /// Remove a file gens created and no longer writes into, if nothing is left in it.
    Clear {
        /// The file.
        file: ProjectFile,
        /// Takes how that went.
        next: Clearing<'a>,
    },
    /// Everything is written that can be.
    Done {
        /// How the sync ended.
        ended: Ended,
    },
}

/// A sync that writes a file whole; it waits for how that went.
#[derive(Debug)]
#[must_use]
pub struct Writing<'a> {
    file: ProjectFile,
    written: Option<WrittenText>,
    progress: Box<Progress<'a>>,
}

/// A sync that removes a file; it waits for how that went.
#[derive(Debug)]
#[must_use]
pub struct Clearing<'a> {
    file: ProjectFile,
    progress: Box<Progress<'a>>,
}

/// How writing a file whole went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    /// As planned.
    Written,
    /// The file holds its text, but does not have the execute bits, and why.
    Unexecutable(String),
    /// The file holds something else than the plan read, and was left so.
    Changed,
    /// The file could not be written, and why.
    Failed(String),
}

/// How a sync ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// Everything is written, and this is the state to record.
    Done(State),
    /// Some files are not written; those that are leave a state to record, unless it is the one
    /// before.
    Stopped {
        /// Why.
        stop: Stop,
        /// The state.
        recorded: Option<State>,
    },
}

/// Why a sync stopped before it wrote every file: the one it could not write, and the reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{file}: {why}")]
pub struct Stop {
    file: ProjectFile,
    why: String,
}

impl Stop {
    /// Stops at a file for a reason.
    pub fn at(file: ProjectFile, why: &impl ToString) -> Self {
        let why = why.to_string();
        Self { file, why }
    }

    /// Stops at a file that holds something else than the plan read.
    #[must_use]
    pub fn changed(file: ProjectFile) -> Self {
        Self::at(file, &"changed while gens was syncing")
    }
}

/// A file written whole that needs a write.
#[derive(Debug)]
struct Pending {
    file: ProjectFile,
    read: Option<TextHash>,
    write: TextWrite,
    written: Option<WrittenText>,
}

/// What a sync wrote so far, and what is left.
#[derive(Debug)]
struct Progress<'a> {
    sync: Sync<'a>,
    untouched: Untouched,
    absent: BTreeSet<ProjectFile>,
    /// The records of the files that hold the values planned in them.
    values: BTreeMap<ProjectFile, Record>,
    /// The files that hold what was planned to be written whole, with the records they leave.
    texts: BTreeMap<ProjectFile, Option<WrittenText>>,
    pending: VecDeque<Pending>,
    emptied: VecDeque<ProjectFile>,
    /// The files that do not hold what was planned, or not yet.
    unwritten: BTreeSet<ProjectFile>,
    stopped: Option<Stop>,
}

impl<'a> Writes<'a> {
    /// Goes on with the files written whole once the values are `carried` out.
    ///
    /// # Errors
    ///
    /// Fails for a unit gens does not declare.
    pub fn carried(self, carried: Carried) -> Result<WriteStep<'a>, SyncError> {
        let values = self.values.into_iter();
        let mut progress = Progress {
            sync: self.sync,
            untouched: self.untouched,
            absent: self.absent,
            unwritten: values
                .filter(|file| !carried.values.contains_key(file))
                .collect(),
            values: carried.values,
            texts: BTreeMap::new(),
            pending: VecDeque::new(),
            emptied: VecDeque::new(),
            stopped: carried.stopped,
        };
        for PlannedText {
            file,
            read,
            decision,
        } in self.texts
        {
            let (write, written) = decision.split();
            match write {
                Some(write) => {
                    progress.unwritten.insert(file.clone());
                    progress.pending.push_back(Pending {
                        file,
                        read,
                        write,
                        written,
                    });
                }
                None => {
                    progress.texts.insert(file, written);
                }
            }
        }
        let values = progress.values.iter();
        progress.emptied = values
            .filter(|(file, record)| record.entries.is_empty() && progress.created(file))
            .map(|(file, _)| file.clone())
            .collect();
        Box::new(progress).step()
    }
}

impl<'a> Writing<'a> {
    /// Goes on with the next file, or with none that needs a write after one that failed.
    ///
    /// # Errors
    ///
    /// Fails for a unit gens does not declare.
    pub fn tried(self, attempt: &Attempt) -> Result<WriteStep<'a>, SyncError> {
        let Self {
            file,
            written,
            mut progress,
        } = self;
        progress.stopped = match attempt {
            Attempt::Written => None,
            Attempt::Unexecutable(why) | Attempt::Failed(why) => Some(Stop::at(file.clone(), why)),
            Attempt::Changed => Some(Stop::changed(file.clone())),
        };
        match attempt {
            Attempt::Written | Attempt::Unexecutable(_) => {
                progress.unwritten.remove(&file);
                progress.texts.insert(file, written);
            }
            Attempt::Changed | Attempt::Failed(_) => {}
        }
        progress.step()
    }
}

impl<'a> Clearing<'a> {
    /// Goes on with the next file; one that could not be removed, and why, stays recorded.
    ///
    /// # Errors
    ///
    /// Fails for a unit gens does not declare.
    pub fn cleared(self, cleared: Result<(), String>) -> Result<WriteStep<'a>, SyncError> {
        let Self { file, mut progress } = self;
        if let Err(why) = cleared {
            progress.unwritten.insert(file.clone());
            progress.stopped.get_or_insert_with(|| Stop::at(file, &why));
        }
        progress.step()
    }
}

impl<'a> Progress<'a> {
    fn step(mut self: Box<Self>) -> Result<WriteStep<'a>, SyncError> {
        if self.stopped.is_none()
            && let Some(Pending {
                file,
                read,
                write,
                written,
            }) = self.pending.pop_front()
        {
            return Ok(WriteStep::Write {
                file: file.clone(),
                read,
                write,
                next: Writing {
                    file,
                    written,
                    progress: self,
                },
            });
        }
        Ok(match self.emptied.pop_front() {
            Some(file) => WriteStep::Clear {
                file: file.clone(),
                next: Clearing {
                    file,
                    progress: self,
                },
            },
            None => WriteStep::Done {
                ended: self.ended()?,
            },
        })
    }

    fn created(&self, file: &ProjectFile) -> bool {
        let last = self.sync.state().values(file);
        self.absent.contains(file) || last.is_some_and(|last| last.created)
    }

    /// The files written are recorded; each other file keeps its last record.
    fn ended(self) -> Result<Ended, SyncError> {
        let before = self.sync.state();
        let mut state = State::default();
        for (file, record) in &self.values {
            let created = self.created(file);
            let written = self
                .sync
                .written(file, record.clone(), created, &self.untouched)?;
            if let Some(written) = written {
                state.insert(file.clone(), Written::Values(written));
            }
        }
        for (file, written) in self.texts {
            if let Some(text) = written {
                state.insert(file, Written::Whole(text));
            }
        }
        for file in &self.unwritten {
            state.revert(file, before);
        }
        Ok(match self.stopped {
            Some(stop) => Ended::Stopped {
                stop,
                recorded: (state != *before).then_some(state),
            },
            None => Ended::Done(state),
        })
    }
}

/// Whether a file holds nothing: no value, no comment.
#[must_use]
pub fn holds_nothing(bytes: &[u8]) -> bool {
    matches!(bytes.trim_ascii(), b"" | b"{}")
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;
    use alloc::vec;

    use super::*;
    use crate::declaration::Declaration;
    use crate::file::DataFormat;
    use crate::fixture::{declaration, file, text};
    use crate::hash::ValueHash;
    use crate::output::Policy;
    use crate::plan::Planned;
    use crate::record::Entry;
    use crate::state::WrittenValues;
    use crate::sync::{Found, Settle, SyncStep};
    use crate::text::TextStep;

    /// The writes of a sync in a project without files that plans none of the `values` ones.
    fn writes<'a>(declared: &'a Declaration, before: &'a State, values: &[&str]) -> Writes<'a> {
        let settle = &Settle::Leave;
        let sync = Sync::new(declared, before, settle).unwrap();
        let texts = sync.texts().map(|whole| match whole.decide(None, settle) {
            TextStep::Decided { planned } => planned,
            TextStep::Find { file, .. } => panic!("{file}"),
        });
        let planned = values.iter().map(|path| Planned {
            file: file(path),
            format: DataFormat::Toml,
            outcomes: BTreeMap::new(),
            record: Record::default(),
        });
        let found = Found {
            planned: planned.collect(),
            texts: texts.collect(),
            taken: Vec::new(),
            absent: BTreeSet::new(),
        };
        match sync.planned(found).unwrap() {
            SyncStep::Ready { next, .. } => *next,
            step => panic!("{step:?}"),
        }
    }

    fn recorded(ended: Ended) -> (Option<Stop>, Vec<ProjectFile>) {
        let (stop, state) = match ended {
            Ended::Done(state) => (None, Some(state)),
            Ended::Stopped { stop, recorded } => (Some(stop), recorded),
        };
        let files = state.iter().flat_map(State::iter);
        (stop, files.map(|(file, _)| file.clone()).collect())
    }

    #[test]
    fn no_file_is_written_after_one_that_fails_and_those_that_hold_their_text_are_recorded() {
        let whole = || text("text\n", Policy::Enforce);
        let declared = declaration([("a", whole()), ("b", whole()), ("c", whole())]);
        let before = State::default();
        let (a, b, c) = (file("a"), file("b"), file("c"));
        let why = || "read-only file system".to_owned();
        let failed = || Some(Stop::at(b.clone(), &why()));
        for (attempt, offered, ends) in [
            (
                Attempt::Written,
                vec![&a, &b, &c],
                (None, vec![a.clone(), b.clone(), c.clone()]),
            ),
            (
                Attempt::Unexecutable(why()),
                vec![&a, &b],
                (failed(), vec![a.clone(), b.clone()]),
            ),
            (
                Attempt::Failed(why()),
                vec![&a, &b],
                (failed(), vec![a.clone()]),
            ),
            (
                Attempt::Changed,
                vec![&a, &b],
                (Some(Stop::changed(b.clone())), vec![a.clone()]),
            ),
        ] {
            let writes = writes(&declared, &before, &[]);
            let mut step = writes.carried(Carried::default()).unwrap();
            let mut seen = Vec::new();
            let ended = loop {
                let WriteStep::Write { file, next, .. } = step else {
                    break step;
                };
                let went = if file == b {
                    &attempt
                } else {
                    &Attempt::Written
                };
                step = next.tried(went).unwrap();
                seen.push(file);
            };
            assert_eq!(seen.iter().collect::<Vec<_>>(), offered);
            let WriteStep::Done { ended } = ended else {
                panic!("{ended:?}");
            };
            assert_eq!(recorded(ended), ends);
        }
    }

    /// The state of a project whose files gens created and wrote values into.
    fn created<const N: usize>(files: [&str; N]) -> State {
        let written = files.map(|path| {
            let values = WrittenValues {
                format: DataFormat::Toml,
                units: BTreeMap::new(),
                unaddressed: BTreeMap::new(),
                comments: BTreeMap::new(),
                made: BTreeSet::new(),
                registries: BTreeMap::new(),
                containers: BTreeMap::new(),
                created: true,
            };
            (file(path), Written::Values(values))
        });
        State::from_iter(written)
    }

    #[test]
    fn a_file_gens_created_goes_once_no_value_is_left_in_it() {
        let declared = declaration([]);
        let before = created(["a.toml", "b.toml"]);
        let entry = Entry {
            hash: ValueHash::from([0; 32]),
            policy: Policy::Enforce,
        };
        let holding = Record {
            entries: BTreeMap::from([("x".parse().unwrap(), entry)]),
            ..Record::default()
        };
        let carried = Carried {
            values: [
                (file("a.toml"), holding),
                (file("b.toml"), Record::default()),
            ]
            .into(),
            stopped: None,
        };
        let step = writes(&declared, &before, &["a.toml", "b.toml"]).carried(carried);
        let WriteStep::Clear {
            file: emptied,
            next,
        } = step.unwrap()
        else {
            panic!("removes nothing");
        };
        assert_eq!(emptied, file("b.toml"));
        let WriteStep::Done { ended } = next.cleared(Ok(())).unwrap() else {
            panic!("goes on");
        };
        assert_eq!(recorded(ended), (None, vec![file("a.toml")]));
    }

    #[test]
    fn a_sync_stops_for_the_first_file_that_fails() {
        let declared = declaration([("notes.md", text("text\n", Policy::Enforce))]);
        let before = created(["a.toml"]);
        let carried = Carried {
            values: [(file("a.toml"), Record::default())].into(),
            stopped: None,
        };
        let step = writes(&declared, &before, &["a.toml"]).carried(carried);
        let WriteStep::Write { next, .. } = step.unwrap() else {
            panic!("writes nothing");
        };
        let why = "read-only file system".to_owned();
        let step = next.tried(&Attempt::Failed(why.clone()));
        let WriteStep::Clear { next, .. } = step.unwrap() else {
            panic!("removes nothing");
        };
        let step = next.cleared(Err("permission denied".to_owned()));
        let WriteStep::Done { ended } = step.unwrap() else {
            panic!("goes on");
        };
        let failed = Stop::at(file("notes.md"), &why);
        assert_eq!(
            ended,
            Ended::Stopped {
                stop: failed,
                recorded: None,
            }
        );
    }

    #[test]
    fn a_file_that_cannot_be_removed_stays_recorded_and_the_next_goes() {
        let declared = declaration([]);
        let before = created(["a.toml", "b.toml"]);
        let carried = Carried {
            values: [file("a.toml"), file("b.toml")]
                .map(|file| (file, Record::default()))
                .into(),
            stopped: None,
        };
        let step = writes(&declared, &before, &["a.toml", "b.toml"]).carried(carried);
        let WriteStep::Clear { file: first, next } = step.unwrap() else {
            panic!("removes nothing");
        };
        let why = "permission denied".to_owned();
        let step = next.cleared(Err(why.clone()));
        let WriteStep::Clear { file: second, next } = step.unwrap() else {
            panic!("removes one file alone");
        };
        assert_eq!([first, second], [file("a.toml"), file("b.toml")]);
        let WriteStep::Done { ended } = next.cleared(Ok(())).unwrap() else {
            panic!("goes on");
        };
        let failed = Some(Stop::at(file("a.toml"), &why));
        assert_eq!(recorded(ended), (failed, vec![file("a.toml")]));
    }
}
