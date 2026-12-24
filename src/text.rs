//! Files gens writes whole, as text, under meros's rules for one unit: a file is gens's while it
//! holds exactly what gens last wrote; gens creates it where nothing is, replaces it while it is
//! gens's, and removes it once no output writes it. Any other file is left alone and reported.
//! A seeded file is gens's on the same terms until its first edit, which leaves it to the project.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use meros::{Cause, Policy, ValueCause};
use sha2::{Digest, Sha256};

use crate::Result;
use crate::declaration::{Declaration, Text};
use crate::merge::{self, Merged};
use crate::state::{Kept, State, WrittenText};
use crate::sync::{self, Changed, Existing, Stop};
use crate::unit::ProjectFile;

/// What a sync does to one file written whole, and the record it leaves.
#[derive(Debug)]
pub(crate) struct Planned {
    pub(crate) file: ProjectFile,
    pub(crate) changed: Option<Changed>,
    pub(crate) written: Option<WrittenText>,
    path: PathBuf,
    /// The hash of what the file held when planned.
    pub(crate) read: Option<String>,
    write: Write,
    executable: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Write {
    Keep,
    Put(String),
    /// Sets the execute bits on a file that already holds its text.
    Execute,
    Delete,
}

/// Plans every file declared whole or last written whole.
pub(crate) fn plan(
    root: &Path,
    declaration: &Declaration,
    state: &State,
    existing: &Existing,
) -> Result<Vec<Planned>> {
    let declared: BTreeMap<&ProjectFile, &Text> = declaration.texts().collect();
    let recorded: BTreeMap<&ProjectFile, &WrittenText> = state
        .files()
        .filter_map(|file| Some((file, state.get(file)?.text.as_ref()?)))
        .collect();
    let files: BTreeSet<&ProjectFile> = declared.keys().chain(recorded.keys()).copied().collect();
    files
        .into_iter()
        .map(|file| {
            let path = file.under(root);
            let bytes = sync::held(root, file)?;
            let read = bytes.as_deref().map(hash);
            let recorded = recorded.get(file).copied();
            let executable = declared.get(file).is_some_and(|text| text.executable);
            let bare = executable && read.is_some() && !executes(&path)?;
            let (changed, write, written) = if let Some(text) = declared.get(file) {
                let origin = declaration
                    .text_lineage(file)
                    .map(|lineage| lineage.origin)
                    .ok_or("a declared text has an origin")?;
                let agrees = read.as_deref() == Some(hash(text.body.as_bytes()).as_str());
                let takes = existing.takes(file, None, agrees);
                let kept = recorded.map(|recorded| &recorded.kept);
                let edits = bytes
                    .filter(|_| text.policy != Policy::CreateOnly && !agrees && !takes)
                    .and_then(|held| edits(root, file, text, held, kept, existing));
                let (changed, write, kept) = match edits {
                    Some(edits) => edits.merged(text, bare),
                    None => declared_text(text, read.as_deref(), bare, kept, takes),
                };
                let written = kept.map(|kept| WrittenText {
                    kept,
                    origin,
                    source: text.source,
                });
                (changed, write, written)
            } else {
                let recorded = recorded.ok_or("an undeclared text was recorded")?;
                let mine = read.as_deref() == Some(&*recorded.kept.hash());
                let takes_values = declaration.file(file).is_some();
                if mine && !takes_values {
                    (Some(Changed::Removed), Write::Delete, None)
                } else {
                    (Some(Changed::Released), Write::Keep, None)
                }
            };
            Ok(Planned {
                file: file.clone(),
                changed,
                written,
                path,
                read,
                write,
                executable,
            })
        })
        .collect()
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
    existing: &Existing,
) -> Option<Edits> {
    let marks = *existing == Existing::Merge;
    let kept = kept.filter(|kept| kept.hash() != hash(&held))?;
    let base = match kept {
        Kept::Merged(base) => Some(base.clone()),
        _ if !marks => return None,
        kept if kept.hash() == hash(text.body.as_bytes()) => Some(text.body.clone()),
        kept => merge::committed(root, file, &kept.hash()),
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
    /// What the package's text does to the file: the change, the write, and the record after.
    fn merged(self, text: &Text, bare: bool) -> (Option<Changed>, Write, Option<Kept>) {
        let refused = |reason: &str| {
            let refused = Changed::Refused(reason.to_owned());
            (Some(refused), Write::Keep, None)
        };
        let (since, held, marks) = match self {
            Self::Since { base, held, marks } => (base, held, marks),
            Self::Unmergeable(reason) => return refused(reason),
        };
        if merge::marked(&held) {
            return refused("it holds overlapping changes between markers; resolve them there");
        }
        let kept = Some(Kept::Merged(text.body.clone()));
        match merge::merge(&since, &held, &text.body) {
            Merged::Clean(merged) if merged == held && bare => {
                (Some(Changed::Executable), Write::Execute, kept)
            }
            Merged::Clean(merged) if merged == held => (None, Write::Keep, kept),
            Merged::Clean(merged) => (Some(Changed::Merged), Write::Put(merged), kept),
            Merged::Overlapping(merged) if marks => {
                (Some(Changed::Marked), Write::Put(merged), kept)
            }
            Merged::Overlapping(_) => (Some(Changed::Overlaps), Write::Keep, None),
        }
    }
}

/// What a declared text does to its file: the change, the write, and the record after. A seeded
/// file the project edited or deleted keeps the hash it was written with; a file holding text
/// gens did not write, or lacking what gens wrote, conflicts, unless `takes` has gens record it
/// and write its text; one already holding the text is adopted, and stays so until gens writes
/// it. A file gens keeps that lacks the execute bits its text is marked with gets them.
fn declared_text(
    text: &Text,
    read: Option<&str>,
    bare: bool,
    recorded: Option<&Kept>,
    takes: bool,
) -> (Option<Changed>, Write, Option<Kept>) {
    let desired = hash(text.body.as_bytes());
    let put = || Write::Put(text.body.clone());
    let mine = recorded.is_some_and(|recorded| read == Some(&*recorded.hash()));
    if text.policy == Policy::CreateOnly {
        return match (read, recorded) {
            (None, None) => (Some(Changed::Created), put(), Some(Kept::Seeded(desired))),
            (Some(read), Some(_)) if read == desired => {
                (None, Write::Keep, Some(Kept::Seeded(desired)))
            }
            _ if mine => (Some(Changed::Replaced), put(), Some(Kept::Seeded(desired))),
            (_, recorded) => (
                None,
                Write::Keep,
                recorded.map(|recorded| Kept::Seeded(recorded.hash().into_owned())),
            ),
        };
    }
    let claimed = takes && read.is_some();
    let owned = Some(Kept::Written(desired.clone()));
    match (read, recorded) {
        (Some(read), _) if read == desired => {
            let kept = match recorded {
                Some(Kept::Merged(_)) => owned,
                Some(Kept::Adopted(_)) if mine => Some(Kept::Adopted(desired)),
                _ if mine => owned,
                _ => claimed.then_some(Kept::Adopted(desired)),
            };
            if bare && kept.is_some() {
                (Some(Changed::Executable), Write::Execute, kept)
            } else {
                (None, Write::Keep, kept)
            }
        }
        _ if mine || claimed => (Some(Changed::Replaced), put(), owned),
        (None, None) => (Some(Changed::Created), put(), owned),
        (None, Some(_)) if takes => (Some(Changed::Created), put(), owned),
        (None, Some(_)) => (
            Some(Changed::Conflict(
                Cause::Value(ValueCause::ForeignDeletion),
                true,
            )),
            Write::Keep,
            None,
        ),
        (Some(_), recorded) => (
            Some(Changed::Conflict(
                Cause::Value(ValueCause::ForeignEdit),
                recorded.is_some(),
            )),
            Write::Keep,
            None,
        ),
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
        if planned.write != Write::Keep {
            if stopped.is_some() {
                continue;
            }
            if let Err(stop) = write(root, &planned) {
                stopped = Some(stop);
                continue;
            }
            if planned.executable
                && planned.write != Write::Delete
                && let Err(why) = execute(&planned.path)
            {
                stopped = Some(Stop::at(planned.file.clone(), &why));
            }
        }
        settled.push(planned);
    }
    (settled, stopped)
}

/// Writes one planned file's text, or removes the file.
fn write(root: &Path, planned: &Planned) -> std::result::Result<(), Stop> {
    let file = || planned.file.clone();
    let now = match fs::read(&planned.path) {
        Ok(bytes) => Some(hash(&bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(Stop::at(file(), &error)),
    };
    if now != planned.read {
        return Err(Stop::changed(file()));
    }
    let written = match &planned.write {
        Write::Keep | Write::Execute => Ok(()),
        Write::Delete => remove(root, &planned.path),
        Write::Put(text) => put(&planned.path, text),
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

/// The text's SHA-256, in hex.
pub(crate) fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}
