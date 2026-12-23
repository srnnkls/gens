//! Files gens writes whole, as text, under meros's rules for one unit: a file is gens's while it
//! holds exactly what gens last wrote; gens creates it where nothing is, replaces it while it is
//! gens's, and removes it once no output writes it. Any other file is left alone and reported.
//! A seeded file is gens's on the same terms until its first edit, which leaves it to the project.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use gens_outputs::{
    Address, ClaimedText, Declaration, Kept, ProjectFile, State, Text, TextHash, WrittenText,
};
use meros::Policy;

use crate::Result;
use crate::merge::{self, Merged};
use crate::sync::{self, Settle, Stop};

/// What a sync does to one file written whole.
#[derive(Debug)]
pub(crate) struct Planned {
    pub(crate) file: ProjectFile,
    /// The hash of what the file held when planned, none where it was absent.
    pub(crate) read: Option<TextHash>,
    pub(crate) decision: Decision,
}

/// What a sync does to a file written whole, with the record it leaves of a file gens keeps.
#[derive(Debug)]
pub(crate) enum Decision {
    /// Leaves the file as it is, gens's or not.
    Leave(Option<WrittenText>),
    /// Writes a text into the file.
    Write {
        wrote: Wrote,
        text: String,
        executable: bool,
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

/// What a sync does to a file written whole, when it does anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextChange {
    Wrote(Wrote),
    /// Given the execute bits its text is marked with.
    Executable,
    Removed,
    Released,
    Conflict(TextConflict),
}

/// The text a sync writes into a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wrote {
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
pub(crate) enum TextConflict {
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

impl Decision {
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

    /// Whether the sync leaves the file as it is.
    fn leaves(&self) -> bool {
        matches!(self, Self::Leave(_) | Self::Release | Self::Conflict(_))
    }

    /// Whether the sync sets the file's execute bits.
    fn executes(&self) -> bool {
        match self {
            Self::Write { executable, .. } => *executable,
            Self::Execute(_) => true,
            Self::Leave(_) | Self::Remove | Self::Release | Self::Conflict(_) => false,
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

    fn write(claimed: &ClaimedText, wrote: Wrote, text: String, kept: Kept) -> Self {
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

/// Plans every file declared whole or last written whole.
pub(crate) fn plan(
    root: &Path,
    declaration: &Declaration,
    state: &State,
    settle: &Settle,
) -> Result<Vec<Planned>> {
    let recorded = state.iter().map(|(file, _)| file);
    let files: BTreeSet<&ProjectFile> = declaration.files().chain(recorded).collect();
    let mut planned = Vec::new();
    for file in files {
        let (claimed, recorded) = (declaration.whole(file), state.whole(file));
        if claimed.is_none() && recorded.is_none() {
            continue;
        }
        let bytes = sync::held(root, file)?;
        let read = bytes.as_deref().map(TextHash::of);
        let decision = match (claimed, recorded) {
            (Some(claimed), recorded) => {
                let text = &claimed.text;
                let bare = text.executable && read.is_some() && !executes(&file.under(root))?;
                let agrees = read == Some(TextHash::of(text.body.as_bytes()));
                let takes = settle.takes(&Address::whole(file.clone()), agrees);
                let kept = recorded.map(|recorded| &recorded.kept);
                let edits = bytes
                    .filter(|_| text.policy != Policy::CreateOnly && !agrees && !takes)
                    .and_then(|held| edits(root, file, text, held, kept, settle));
                match edits {
                    Some(edits) => edits.merged(claimed, bare),
                    None => declared(claimed, read, bare, kept, takes),
                }
            }
            (None, Some(recorded))
                if read == Some(recorded.kept.hash()) && declaration.values(file).is_none() =>
            {
                Decision::Remove
            }
            (None, _) => Decision::Release,
        };
        planned.push(Planned {
            file: file.clone(),
            read,
            decision,
        });
    }
    Ok(planned)
}

/// A file holding the project's edits of a text gens wrote, which gens merges or is asked to.
enum Edits {
    /// Edited since `base`; an overlap is written into the file where `marks`.
    Since {
        base: String,
        held: String,
        marks: bool,
    },
    /// Edited in a way gens cannot merge, and why.
    Unmergeable(&'static str),
}

/// The edits a file holds, where gens merges them already or `--merge` has it start to.
fn edits(
    root: &Path,
    file: &ProjectFile,
    text: &Text,
    held: Vec<u8>,
    kept: Option<&Kept>,
    settle: &Settle,
) -> Option<Edits> {
    let marks = *settle == Settle::Merge;
    let kept = kept.filter(|kept| kept.hash() != TextHash::of(&held))?;
    let base = match kept {
        Kept::Merged(base) => Some(base.clone()),
        _ if !marks => return None,
        kept if kept.hash() == TextHash::of(text.body.as_bytes()) => Some(text.body.clone()),
        kept => merge::committed(root, file, kept.hash()),
    };
    Some(match (base, String::from_utf8(held)) {
        (Some(base), Ok(held)) => Edits::Since { base, held, marks },
        (_, Err(_)) => Edits::Unmergeable(
            "gens cannot merge it, since it is not UTF-8 text; --replace replaces it",
        ),
        (None, _) => Edits::Unmergeable(
            "gens cannot merge it, since git's history lacks the text gens last wrote; \
             gens sync names the other ways to settle it",
        ),
    })
}

impl Edits {
    /// What the package's text does to the file.
    fn merged(self, claimed: &ClaimedText, bare: bool) -> Decision {
        let unmergeable = |reason| Decision::Conflict(TextConflict::Unmergeable(reason));
        let (since, held, marks) = match self {
            Self::Since { base, held, marks } => (base, held, marks),
            Self::Unmergeable(reason) => return unmergeable(reason),
        };
        if merge::marked(&held) {
            return unmergeable("it holds overlapping changes between markers; resolve them there");
        }
        let body = &claimed.text.body;
        let kept = Kept::Merged(body.clone());
        match merge::merge(&since, &held, body) {
            Merged::Clean(merged) if merged == held => Decision::hold(claimed, kept, bare),
            Merged::Clean(merged) => Decision::write(claimed, Wrote::Merged, merged, kept),
            Merged::Overlapping(merged) if marks => {
                Decision::write(claimed, Wrote::Marked, merged, kept)
            }
            Merged::Overlapping(_) => Decision::Conflict(TextConflict::Overlapping),
        }
    }
}

/// What a declared text does to its file. A seeded file the project edited or deleted keeps the
/// hash it was written with; a file holding text gens did not write, or lacking what gens wrote,
/// conflicts, unless `takes` has gens record it and write its text; one already holding the text
/// is adopted, and stays so until gens writes it. A file gens keeps that lacks the execute bits
/// its text is marked with gets them.
fn declared(
    claimed: &ClaimedText,
    read: Option<TextHash>,
    bare: bool,
    recorded: Option<&Kept>,
    takes: bool,
) -> Decision {
    let desired = TextHash::of(claimed.text.body.as_bytes());
    let write = |wrote, kept| {
        let text = claimed.text.body.clone();
        Decision::write(claimed, wrote, text, kept)
    };
    let mine = recorded.is_some_and(|recorded| read == Some(recorded.hash()));
    if claimed.text.policy == Policy::CreateOnly {
        let seeded = |hash| Decision::Leave(Some(claimed.written(Kept::Seeded(hash))));
        return match (read, recorded) {
            (None, None) => write(Wrote::Created, Kept::Seeded(desired)),
            (Some(read), Some(_)) if read == desired => seeded(desired),
            _ if mine => write(Wrote::Replaced, Kept::Seeded(desired)),
            (_, Some(recorded)) => seeded(recorded.hash()),
            (Some(_), None) => Decision::Leave(None),
        };
    }
    let owned = Kept::Written(desired);
    match (read, recorded) {
        (Some(read), _) if read == desired => {
            let kept = match recorded {
                Some(Kept::Merged(_)) => owned,
                Some(Kept::Adopted(_)) if mine => Kept::Adopted(desired),
                _ if mine => owned,
                _ if takes => Kept::Adopted(desired),
                _ => return Decision::Leave(None),
            };
            Decision::hold(claimed, kept, bare)
        }
        (Some(_), _) if mine || takes => write(Wrote::Replaced, owned),
        (Some(_), Some(_)) => Decision::Conflict(TextConflict::Edited),
        (Some(_), None) => Decision::Conflict(TextConflict::Foreign),
        (None, Some(_)) if !takes => Decision::Conflict(TextConflict::Deleted),
        (None, _) => write(Wrote::Created, owned),
    }
}

/// Writes the planned files, each only if it still holds what was read, up to the first that
/// fails, or none when the sync `stopped` before. Returns the files that hold what was planned,
/// those that needed no write among them, and why the sync stopped.
pub(crate) fn apply(
    root: &Path,
    planned: Vec<Planned>,
    mut stopped: Option<Stop>,
) -> (Vec<Planned>, Option<Stop>) {
    let mut settled = Vec::with_capacity(planned.len());
    for planned in planned {
        if planned.decision.leaves() {
            settled.push(planned);
            continue;
        }
        if stopped.is_some() {
            continue;
        }
        if let Err(stop) = write(root, &planned) {
            stopped = Some(stop);
            continue;
        }
        if planned.decision.executes()
            && let Err(why) = execute(&planned.file.under(root))
        {
            stopped = Some(Stop::at(planned.file.clone(), &why));
        }
        settled.push(planned);
    }
    (settled, stopped)
}

/// Writes one planned file's text, or removes the file.
fn write(root: &Path, planned: &Planned) -> std::result::Result<(), Stop> {
    let file = || planned.file.clone();
    let path = planned.file.under(root);
    let now = match fs::read(&path) {
        Ok(bytes) => Some(TextHash::of(&bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(Stop::at(file(), &error)),
    };
    if now != planned.read {
        return Err(Stop::changed(file()));
    }
    let written = match &planned.decision {
        Decision::Write { text, .. } => put(&path, text),
        Decision::Remove => remove(root, &path),
        Decision::Leave(_) | Decision::Execute(_) | Decision::Release | Decision::Conflict(_) => {
            Ok(())
        }
    };
    written.map_err(|why| Stop::at(file(), &why))
}

/// Removes a file, and the directories below `root` it leaves empty.
pub(crate) fn remove(root: &Path, path: &Path) -> Result<()> {
    fs::remove_file(path)?;
    let mut dir = path.parent();
    while let Some(parent) = dir.filter(|dir| *dir != root && dir.starts_with(root)) {
        if fs::remove_dir(parent).is_err() {
            break;
        }
        dir = parent.parent();
    }
    Ok(())
}

/// Writes a file aside and moves it into place, so a reader never sees it partly written.
fn put(path: &Path, text: &str) -> Result<()> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let dir = real.parent().ok_or("a project file lies in a directory")?;
    fs::create_dir_all(dir)?;
    let name = real
        .file_name()
        .ok_or("a project file has a name")?
        .to_string_lossy();
    let aside = dir.join(format!(".{name}.gens-{}", std::process::id()));
    fs::write(&aside, text)?;
    if let Ok(metadata) = fs::metadata(&real) {
        fs::set_permissions(&aside, metadata.permissions())?;
    }
    fs::rename(&aside, &real)?;
    Ok(())
}

/// Whether a file carries an execute bit.
fn executes(path: &Path) -> Result<bool> {
    Ok(fs::metadata(path)?.permissions().mode() & 0o111 != 0)
}

/// Sets the execute bits wherever the file is readable, as git checks out an executable.
fn execute(path: &Path) -> Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    let mode = permissions.mode();
    permissions.set_mode(mode | (mode & 0o444) >> 2);
    fs::set_permissions(path, permissions)?;
    Ok(())
}
