//! Files gens writes whole, as text, by the rules it keeps one value by: a file is gens's while it
//! holds exactly what gens last wrote; gens creates it where nothing is, replaces it while it is
//! gens's, and removes it once no output writes it. Any other file is left alone and reported.
//! A seeded file is gens's on the same terms until its first edit, which leaves it to the project.

use alloc::string::String;
use alloc::vec::Vec;

use crate::address::Address;
use crate::declaration::{ClaimedFile, ClaimedText};
use crate::file::ProjectFile;
use crate::hash::TextHash;
use crate::held::HeldFile;
use crate::merge::{self, Merged};
use crate::output::Policy;
use crate::state::{Kept, Written, WrittenText};
use crate::sync::Settle;

/// A file an output writes whole, or one wrote whole last.
#[derive(Debug, Clone, Copy)]
pub struct WholeFile<'a> {
    file: &'a ProjectFile,
    writer: Writer<'a>,
}

#[derive(Debug, Clone, Copy)]
enum Writer<'a> {
    /// An output writes it, and gens keeps it already where it is `recorded`.
    Now {
        claimed: &'a ClaimedText,
        recorded: Option<&'a Kept>,
    },
    /// No output writes it whole any more; one may write `values` into it.
    Before { recorded: &'a Kept, values: bool },
}

/// What a sync does to a file written whole, or the text it needs first.
#[derive(Debug)]
pub enum TextStep<'a> {
    /// The decision.
    Decided(PlannedText),
    /// The text gens last wrote is known by its hash alone, and only git's history may have it.
    Lost(LostText<'a>),
}

/// The edits of a file, waiting for the text they were made in.
#[derive(Debug)]
pub struct LostText<'a> {
    edits: Edits<'a>,
    wrote: TextHash,
}

/// The project's edits of a text gens wrote.
#[derive(Debug)]
struct Edits<'a> {
    file: &'a ProjectFile,
    claimed: &'a ClaimedText,
    held: String,
    read: TextHash,
    /// Whether an overlap is written into the file.
    marks: bool,
    /// Whether the file lacks the execute bits its text is marked with.
    bare: bool,
}

/// What a sync does to one file written whole.
#[derive(Debug)]
pub struct PlannedText {
    /// The file.
    pub file: ProjectFile,
    /// The hash of what the file held when planned, none where it was absent.
    pub read: Option<TextHash>,
    /// What happens to it.
    pub decision: TextDecision,
}

/// What a sync does to a file written whole, with the record it leaves of a file gens keeps.
#[derive(Debug)]
pub enum TextDecision {
    /// Leaves the file as it is, gens's or not.
    Leave(Option<WrittenText>),
    /// Writes a text into the file.
    Write {
        /// Which text.
        wrote: Wrote,
        /// The text.
        text: String,
        /// Whether the file gets the execute bits.
        executable: bool,
        /// The record.
        written: WrittenText,
    },
    /// Sets the execute bits on a file that already holds its text.
    Execute(WrittenText),
    /// Removes a file no output writes any more.
    Remove,
    /// Leaves a file no output writes whole any more to the project.
    Release,
    /// Leaves the file as it is, though gens would write it.
    Conflict(TextConflict),
}

/// What there is to do to a file written whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextWrite<'a> {
    /// Give it a text.
    Text {
        /// The text.
        text: &'a str,
        /// Whether the file gets the execute bits after it.
        executable: bool,
    },
    /// Set its execute bits.
    Execute,
    /// Remove it.
    Remove,
}

/// What a sync does to a file written whole, when it does anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextChange {
    /// Given a text.
    Wrote(Wrote),
    /// Given the execute bits its text is marked with.
    Executable,
    /// Removed.
    Removed,
    /// Left to the project.
    Released,
    /// Left as it is.
    Conflict(TextConflict),
}

/// The text a sync writes into a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrote {
    /// The package's, where there was no file.
    Created,
    /// The package's, over what the file held.
    Replaced,
    /// What the package changes beside the project's edits.
    Merged,
    /// Both versions of the lines the package and the project change, between markers.
    Marked,
}

/// Why a sync leaves a file written whole as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextConflict {
    /// Edited since gens wrote it.
    Edited,
    /// Holds a text gens never wrote.
    Foreign,
    /// Deleted since gens wrote it.
    Deleted,
    /// The package and the project change the same lines.
    Overlapping,
    /// Edited in a way gens cannot merge, and why.
    Unmergeable(&'static str),
}

impl TextChange {
    /// Why the file is left as it is, when it is.
    pub(crate) fn conflict(self) -> Option<TextConflict> {
        match self {
            Self::Conflict(conflict) => Some(conflict),
            Self::Wrote(_) | Self::Executable | Self::Removed | Self::Released => None,
        }
    }

    /// Whether the file holds a text gens did not write, set before gens or edited since.
    pub(crate) fn finds_another(self) -> bool {
        self.conflict().is_some_and(|conflict| match conflict {
            TextConflict::Edited | TextConflict::Foreign => true,
            TextConflict::Deleted | TextConflict::Overlapping | TextConflict::Unmergeable(_) => {
                false
            }
        })
    }
}

impl TextDecision {
    /// What the sync does to the file, when it does anything.
    pub(crate) fn change(&self) -> Option<TextChange> {
        Some(match self {
            Self::Leave(_) => return None,
            Self::Write { wrote, .. } => TextChange::Wrote(*wrote),
            Self::Execute(_) => TextChange::Executable,
            Self::Remove => TextChange::Removed,
            Self::Release => TextChange::Released,
            Self::Conflict(conflict) => TextChange::Conflict(*conflict),
        })
    }

    /// What there is to do to the file, none where the sync leaves it as it is.
    #[must_use]
    pub fn write(&self) -> Option<TextWrite<'_>> {
        match self {
            Self::Write {
                text, executable, ..
            } => Some(TextWrite::Text {
                text,
                executable: *executable,
            }),
            Self::Execute(_) => Some(TextWrite::Execute),
            Self::Remove => Some(TextWrite::Remove),
            Self::Leave(_) | Self::Release | Self::Conflict(_) => None,
        }
    }

    /// The record the sync leaves of the file.
    pub(crate) fn written(self) -> Option<WrittenText> {
        match self {
            Self::Leave(written) => written,
            Self::Write { written, .. } | Self::Execute(written) => Some(written),
            Self::Remove | Self::Release | Self::Conflict(_) => None,
        }
    }

    fn writing(claimed: &ClaimedText, wrote: Wrote, text: String, kept: Kept) -> Self {
        Self::Write {
            wrote,
            text,
            executable: claimed.text.executable,
            written: claimed.written(kept),
        }
    }

    /// Leaves a file that already holds its text, but for the execute bits when it lacks them.
    fn hold(claimed: &ClaimedText, kept: Kept, bare: bool) -> Self {
        let written = claimed.written(kept);
        if bare {
            Self::Execute(written)
        } else {
            Self::Leave(Some(written))
        }
    }
}

impl<'a> WholeFile<'a> {
    /// The file, if it is `declared` whole or was last `written` whole.
    #[must_use]
    pub fn of(
        file: &'a ProjectFile,
        declared: Option<&'a ClaimedFile>,
        written: Option<&'a Written>,
    ) -> Option<Self> {
        let recorded = match written {
            Some(Written::Whole(text)) => Some(&text.kept),
            Some(Written::Values(_)) | None => None,
        };
        let writer = match (declared, recorded) {
            (Some(ClaimedFile::Whole(claimed)), recorded) => Writer::Now { claimed, recorded },
            (Some(ClaimedFile::Values(_)), Some(recorded)) => Writer::Before {
                recorded,
                values: true,
            },
            (None, Some(recorded)) => Writer::Before {
                recorded,
                values: false,
            },
            (Some(ClaimedFile::Values(_)) | None, None) => return None,
        };
        Some(Self { file, writer })
    }

    /// The file.
    #[must_use]
    pub fn file(&self) -> &'a ProjectFile {
        self.file
    }

    /// What a sync does to the file, which the project `held` so, or not at all.
    #[must_use]
    pub fn decide(self, held: Option<HeldFile>, settle: &Settle) -> TextStep<'a> {
        let read = held.as_ref().map(|held| TextHash::of(&held.bytes));
        let decided = |decision| {
            TextStep::Decided(PlannedText {
                file: self.file.clone(),
                read,
                decision,
            })
        };
        let (claimed, recorded) = match self.writer {
            Writer::Now { claimed, recorded } => (claimed, recorded),
            Writer::Before { recorded, values } if read == Some(recorded.hash()) && !values => {
                return decided(TextDecision::Remove);
            }
            Writer::Before { .. } => return decided(TextDecision::Release),
        };
        let desired = TextHash::of(claimed.text.body.as_bytes());
        let agrees = read == Some(desired);
        let takes = settle.takes(&Address::whole(self.file.clone()), agrees);
        let bare = claimed.text.executable && held.as_ref().is_some_and(|held| !held.executable);
        let marks = *settle == Settle::Merge;
        let unedited = agrees || takes || claimed.text.policy == Policy::Seed;
        let merges = |kept: &Kept| match kept {
            Kept::Merged(_) => true,
            Kept::Written(_) | Kept::Adopted(_) | Kept::Seeded(_) => marks,
        };
        let edited = held
            .zip(read)
            .zip(recorded)
            .filter(|((_, read), kept)| !unedited && *read != kept.hash() && merges(kept));
        let Some(((held, read), kept)) = edited else {
            return decided(declared(claimed, read, bare, recorded, takes));
        };
        let Ok(held) = String::from_utf8(held.bytes) else {
            return decided(TextDecision::Conflict(TextConflict::Unmergeable(
                "gens cannot merge it, since it is not UTF-8 text; --replace replaces it",
            )));
        };
        let edits = Edits {
            file: self.file,
            claimed,
            held,
            read,
            marks,
            bare,
        };
        match kept {
            Kept::Merged(text) => TextStep::Decided(edits.since(text)),
            Kept::Written(wrote) | Kept::Adopted(wrote) | Kept::Seeded(wrote)
                if *wrote == desired =>
            {
                TextStep::Decided(edits.since(&claimed.text.body))
            }
            Kept::Written(wrote) | Kept::Adopted(wrote) | Kept::Seeded(wrote) => {
                TextStep::Lost(LostText {
                    edits,
                    wrote: *wrote,
                })
            }
        }
    }
}

impl LostText<'_> {
    /// The file whose history may have the text.
    #[must_use]
    pub fn file(&self) -> &ProjectFile {
        self.edits.file
    }

    /// Whether a version of the file is the text gens last wrote.
    #[must_use]
    pub fn is(&self, version: &[u8]) -> bool {
        TextHash::of(version) == self.wrote
    }

    /// What a sync does to the file, given the text, if git's history has it.
    #[must_use]
    pub fn found(self, text: Option<Vec<u8>>) -> PlannedText {
        match text.and_then(|text| String::from_utf8(text).ok()) {
            Some(base) => self.edits.since(&base),
            None => self
                .edits
                .planned(TextDecision::Conflict(TextConflict::Unmergeable(
                    "gens cannot merge it, since git's history lacks the text gens last wrote; \
                     gens sync names the other ways to settle it",
                ))),
        }
    }
}

impl Edits<'_> {
    fn planned(&self, decision: TextDecision) -> PlannedText {
        PlannedText {
            file: self.file.clone(),
            read: Some(self.read),
            decision,
        }
    }

    /// What the package's text does to the file, whose edits were made in `base`.
    fn since(&self, base: &str) -> PlannedText {
        let Self { claimed, held, .. } = self;
        if merge::marked(held) {
            return self.planned(TextDecision::Conflict(TextConflict::Unmergeable(
                "it holds overlapping changes between markers; resolve them there",
            )));
        }
        let body = &claimed.text.body;
        let kept = Kept::Merged(body.clone());
        self.planned(match merge::merge(base, held, body) {
            Merged::Clean(merged) if merged == *held => {
                TextDecision::hold(claimed, kept, self.bare)
            }
            Merged::Clean(merged) => TextDecision::writing(claimed, Wrote::Merged, merged, kept),
            Merged::Overlapping(merged) if self.marks => {
                TextDecision::writing(claimed, Wrote::Marked, merged, kept)
            }
            Merged::Overlapping(_) => TextDecision::Conflict(TextConflict::Overlapping),
        })
    }
}

/// What a declared text does to a file the project did not edit, or that gens may not merge. A
/// seeded file the project edited or deleted keeps the hash it was written with; a file holding
/// text gens did not write, or lacking what gens wrote, conflicts, unless `takes` has gens record
/// it and write its text; one already holding the text is adopted, and stays so until gens writes
/// it. A file gens keeps that lacks the execute bits its text is marked with gets them.
fn declared(
    claimed: &ClaimedText,
    read: Option<TextHash>,
    bare: bool,
    recorded: Option<&Kept>,
    takes: bool,
) -> TextDecision {
    let desired = TextHash::of(claimed.text.body.as_bytes());
    let write = |wrote, kept| {
        let text = claimed.text.body.clone();
        TextDecision::writing(claimed, wrote, text, kept)
    };
    let last = recorded.map(Kept::hash);
    let mine = last.is_some() && read == last;
    if claimed.text.policy == Policy::Seed {
        let seeded = |hash| TextDecision::Leave(Some(claimed.written(Kept::Seeded(hash))));
        return match (read, last) {
            (None, None) => write(Wrote::Created, Kept::Seeded(desired)),
            (Some(read), Some(_)) if read == desired => seeded(desired),
            (Some(_), Some(_)) if mine => write(Wrote::Replaced, Kept::Seeded(desired)),
            (Some(_) | None, Some(last)) => seeded(last),
            (Some(_), None) => TextDecision::Leave(None),
        };
    }
    let owned = Kept::Written(desired);
    match (read, last) {
        (Some(read), _) if read == desired => {
            let kept = match recorded {
                Some(Kept::Merged(_)) => owned,
                Some(Kept::Adopted(_)) if mine => Kept::Adopted(desired),
                Some(Kept::Written(_) | Kept::Seeded(_)) if mine => owned,
                Some(Kept::Written(_) | Kept::Adopted(_) | Kept::Seeded(_)) | None => {
                    if !takes {
                        return TextDecision::Leave(None);
                    }
                    Kept::Adopted(desired)
                }
            };
            TextDecision::hold(claimed, kept, bare)
        }
        (Some(_), _) if mine || takes => write(Wrote::Replaced, owned),
        (Some(_), Some(_)) => TextDecision::Conflict(TextConflict::Edited),
        (Some(_), None) => TextDecision::Conflict(TextConflict::Foreign),
        (None, Some(_)) if !takes => TextDecision::Conflict(TextConflict::Deleted),
        (None, _) => write(Wrote::Created, owned),
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;
    use alloc::boxed::Box;

    use std::error::Error;

    use crate::fixture::{declaration, file, origin, text};
    use crate::origin::Source;
    use crate::state::State;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    const WROTE: &str = "a\nb\nc\nd\n";
    const PACKAGE: &str = "a\nb\nc\nD\n";
    const ENFORCED: Option<(&str, Policy)> = Some((PACKAGE, Policy::Enforce));
    const EDITED: &str = "A\nb\nc\nd\n";
    const BOTH: &str = "A\nb\nc\nD\n";
    const OVERLAPPING: &str = "a\nb\nc\nmine\n";

    fn hash(text: &str) -> TextHash {
        TextHash::of(text.as_bytes())
    }

    /// What a sync does to `run.sh`, which holds `held`, for a package declaring `declared` where
    /// gens `recorded` it so.
    fn step<T>(
        declared: Option<(&str, Policy)>,
        recorded: Option<Kept>,
        held: Option<&str>,
        settle: &Settle,
        read: impl FnOnce(TextStep<'_>) -> T,
    ) -> Result<T, Box<dyn Error>> {
        let file = file("run.sh");
        let declaration = match declared {
            Some((body, policy)) => declaration([("run.sh", text(body, policy))]),
            None => declaration([]),
        };
        let mut state = State::default();
        if let Some(kept) = recorded {
            let written = WrittenText {
                kept,
                origin: origin(),
                registry: None,
                source: Source::Registry,
            };
            state.insert(file.clone(), Written::Whole(written));
        }
        let whole = WholeFile::of(&file, declaration.file(&file), state.get(&file));
        let whole = whole.ok_or("no whole file")?;
        let held = held.map(|held| HeldFile {
            bytes: held.as_bytes().to_vec(),
            executable: false,
        });
        Ok(read(whole.decide(held, settle)))
    }

    fn decided(step: TextStep<'_>) -> Option<TextDecision> {
        match step {
            TextStep::Decided(planned) => Some(planned.decision),
            TextStep::Lost(_) => None,
        }
    }

    #[test]
    fn an_edited_file_is_merged_once_asked_with_the_text_history_has() -> TestResult {
        let wrote = || Some(Kept::Written(hash(WROTE)));
        let left = step(ENFORCED, wrote(), Some(EDITED), &Settle::Leave, decided)?;
        let change = left.and_then(|decision| decision.change());
        assert_eq!(change, Some(TextChange::Conflict(TextConflict::Edited)));

        let found = |text: Option<&'static str>| {
            step(
                ENFORCED,
                wrote(),
                Some(EDITED),
                &Settle::Merge,
                move |step| match step {
                    TextStep::Lost(lost) => {
                        assert!(lost.is(WROTE.as_bytes()) && !lost.is(EDITED.as_bytes()));
                        Some(lost.found(text.map(|text| text.as_bytes().to_vec())))
                    }
                    TextStep::Decided(_) => None,
                },
            )
        };
        let merged = found(Some(WROTE))?.ok_or("asks for no text")?;
        assert_eq!(merged.read, Some(hash(EDITED)));
        let TextDecision::Write { text, written, .. } = merged.decision else {
            return Err("writes nothing".into());
        };
        assert_eq!(text, BOTH);
        assert_eq!(written.kept, Kept::Merged(PACKAGE.to_owned()));

        let lost = found(None)?.and_then(|planned| planned.decision.change());
        assert!(matches!(
            lost,
            Some(TextChange::Conflict(TextConflict::Unmergeable(_)))
        ));
        Ok(())
    }

    #[test]
    fn a_file_without_edits_is_replaced_though_asked_to_merge() -> TestResult {
        for kept in [Kept::Written(hash(WROTE)), Kept::Merged(WROTE.to_owned())] {
            let decision = step(ENFORCED, Some(kept), Some(WROTE), &Settle::Merge, decided)?;
            let decision = decision.ok_or("asks for a text")?;
            assert_eq!(decision.change(), Some(TextChange::Wrote(Wrote::Replaced)));
            let written = decision.written().ok_or("records nothing")?;
            assert_eq!(written.kept, Kept::Written(hash(PACKAGE)));
        }
        Ok(())
    }

    #[test]
    fn a_merged_file_goes_on_merging_until_both_change_a_line() -> TestResult {
        let change = |held: &str, settle: &Settle| -> Result<_, Box<dyn Error>> {
            let merged = Some(Kept::Merged(WROTE.to_owned()));
            let decision = step(ENFORCED, merged, Some(held), settle, decided)?;
            Ok(decision.ok_or("asks for a text")?)
        };
        let changed = |held: &str, settle: &Settle| -> Result<_, Box<dyn Error>> {
            Ok(change(held, settle)?.change())
        };
        let conflict = |conflict| Some(TextChange::Conflict(conflict));
        assert_eq!(
            changed(EDITED, &Settle::Leave)?,
            Some(TextChange::Wrote(Wrote::Merged))
        );
        assert_eq!(changed(BOTH, &Settle::Leave)?, None);
        assert_eq!(
            changed(OVERLAPPING, &Settle::Leave)?,
            conflict(TextConflict::Overlapping)
        );
        let TextDecision::Write { wrote, text, .. } = change(OVERLAPPING, &Settle::Merge)? else {
            return Err("writes nothing".into());
        };
        assert_eq!(wrote, Wrote::Marked);
        assert!(matches!(
            changed(&text, &Settle::Merge)?,
            Some(TextChange::Conflict(TextConflict::Unmergeable(_)))
        ));
        assert_eq!(
            changed(OVERLAPPING, &Settle::Replace)?,
            Some(TextChange::Wrote(Wrote::Replaced))
        );
        Ok(())
    }

    #[test]
    fn a_seeded_file_is_the_projects_from_its_first_edit_or_removal() -> TestResult {
        let after = |held: Option<&str>| {
            let seeded = Some(Kept::Seeded(hash(WROTE)));
            let declared = Some((PACKAGE, Policy::Seed));
            step(declared, seeded, held, &Settle::Replace, |step| {
                let decision = decided(step)?;
                Some((decision.change(), decision.written()?.kept))
            })
        };
        let kept = |change, text| Some((change, Kept::Seeded(hash(text))));
        assert_eq!(after(Some(EDITED))?, kept(None, WROTE));
        assert_eq!(after(None)?, kept(None, WROTE));
        assert_eq!(
            after(Some(WROTE))?,
            kept(Some(TextChange::Wrote(Wrote::Replaced)), PACKAGE)
        );
        Ok(())
    }

    #[test]
    fn a_file_no_output_writes_goes_unless_the_project_edited_it() -> TestResult {
        for (held, change) in [(WROTE, TextChange::Removed), (EDITED, TextChange::Released)] {
            let wrote = Some(Kept::Written(hash(WROTE)));
            let decision = step(None, wrote, Some(held), &Settle::Replace, decided)?;
            assert_eq!(
                decision.and_then(|decision| decision.change()),
                Some(change)
            );
        }
        Ok(())
    }
}
