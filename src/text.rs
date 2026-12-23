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
use crate::state::{State, WrittenText};
use crate::sync::{Changed, Existing, Stop};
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
            let read = match fs::read(&path) {
                Ok(bytes) => Some(hash(&bytes)),
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(error) => return Err(format!("{file}: {error}").into()),
            };
            let recorded = recorded.get(file).copied();
            let executable = declared.get(file).is_some_and(|text| text.executable);
            let bare = executable && read.is_some() && !executes(&path)?;
            let (changed, write, written) = if let Some(text) = declared.get(file) {
                let origin = declaration
                    .text_lineage(file)
                    .map(|lineage| lineage.origin)
                    .ok_or("a declared text has an origin")?;
                let (changed, write, record) = declared_text(
                    text,
                    read.as_deref(),
                    bare,
                    recorded,
                    existing.takes(
                        file,
                        None,
                        read.as_deref() == Some(hash(text.body.as_bytes()).as_str()),
                    ),
                );
                let written = record.map(|record| WrittenText {
                    hash: record.hash,
                    seeded: record.seeded,
                    adopted: record.adopted,
                    origin,
                    source: text.source,
                });
                (changed, write, written)
            } else {
                let recorded = recorded.ok_or("an undeclared text was recorded")?;
                let mine = read.as_deref() == Some(recorded.hash.as_str());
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

/// The record a text leaves: the hash, and whether gens seeded it or adopted it as the file held
/// it without writing it.
struct Record {
    hash: String,
    seeded: bool,
    adopted: bool,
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
    recorded: Option<&WrittenText>,
    takes: bool,
) -> (Option<Changed>, Write, Option<Record>) {
    let desired = hash(text.body.as_bytes());
    let put = || Write::Put(text.body.clone());
    let record = |hash: String, seeded, adopted| Record {
        hash,
        seeded,
        adopted,
    };
    let mine = recorded.is_some_and(|recorded| read == Some(recorded.hash.as_str()));
    if text.policy == Policy::CreateOnly {
        return match (read, recorded) {
            (None, None) => (
                Some(Changed::Created),
                put(),
                Some(record(desired, true, false)),
            ),
            (Some(read), Some(_)) if read == desired => {
                (None, Write::Keep, Some(record(desired, true, false)))
            }
            _ if mine => (
                Some(Changed::Replaced),
                put(),
                Some(record(desired, true, false)),
            ),
            (_, recorded) => (
                None,
                Write::Keep,
                recorded.map(|recorded| record(recorded.hash.clone(), true, false)),
            ),
        };
    }
    let claimed = takes && read.is_some();
    let owned = Some(record(desired.clone(), false, false));
    match (read, recorded) {
        (Some(read), _) if read == desired => {
            let adopted = !mine || recorded.is_some_and(|recorded| recorded.adopted);
            let kept = mine || claimed;
            let kept = kept.then(|| record(desired.clone(), false, adopted));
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
