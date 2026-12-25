//! Reads what a trace tells of: the state, the traced file and the files its places lie in.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use gens_editor::Drafts;
use gens_formats::InMemory;
use gens_nickel::state;
use gens_outputs::{Address, Basis, HeldFile, Trace, TraceStep, Tracing};
use gens_registries::FilePath;

use crate::Result;
use crate::paths;
use crate::sync;

/// Traces an address: every value it covers, by the plan of the next sync, or by the record of
/// the last when the project does not evaluate. `held` stands in for the file's text, as an
/// editor holds it; `drafts` for the Nickel files an editor holds.
pub(crate) fn trace(
    root: &Path,
    basis: &Basis,
    address: &Address,
    held: Option<&str>,
    drafts: &Drafts,
) -> Result<Trace> {
    let state = state::load(root)?.unwrap_or_default();
    let tracing = Tracing::of(basis, &state, address)?;
    let held = match held {
        Some(text) => Some(HeldFile {
            bytes: text.as_bytes().to_vec(),
            executable: gens_files::executes(&paths::under(root, &address.file)).unwrap_or(false),
        }),
        None => sync::held_file(root, &address.file)?,
    };
    let trace = match tracing {
        Tracing::Values(tracing) => {
            let bytes = held.map(|held| held.bytes);
            let target = tracing.target();
            let target = target.map_err(|unwritable| sync::invalid(root, &unwritable))?;
            let planned = InMemory::read(root, &target, bytes.as_deref())?.plan()?;
            let TraceStep::LookUp { asked, next } = tracing.planned(planned);
            next.found(&gens_formats::held(
                asked.format,
                bytes.as_deref(),
                &asked.units,
            )?)?
        }
        Tracing::Whole(tracing) => tracing.trace(held)?,
    };
    let texts = texts(trace.sources(), drafts);
    Ok(trace.lined(&texts))
}

/// The texts of the files places lie in: an editor's unsaved text first, then the disk.
pub(crate) fn texts<'p>(
    sources: impl IntoIterator<Item = &'p FilePath>,
    drafts: &Drafts,
) -> BTreeMap<FilePath, String> {
    let sources: BTreeSet<&FilePath> = sources.into_iter().collect();
    sources
        .into_iter()
        .filter_map(|path| {
            let text = drafts.get(path).cloned();
            let text = text.or_else(|| fs::read_to_string(paths::of_file(path)).ok())?;
            Some((path.clone(), text))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use gens_outputs::{
        DataFormat, Declaration, Holds, Kept, Keys, Origin, Output, OutputFile, OutputUnit,
        OutputValues, Places, Policy, ProjectFile, Reach, Refusal, Source, State, Terminal, Text,
        TextHash, UnitSite, Value, Written, WrittenText,
    };

    use super::*;
    use crate::store;

    /// The trace of `address` in a project with one file, which holds `disk` while an editor
    /// holds `unsaved`.
    fn traced(
        declared: OutputFile,
        state: &State,
        address: &str,
        disk: &str,
        unsaved: Option<&str>,
    ) -> Result<String> {
        let address: Address = address.parse()?;
        let output = Output {
            origin: Origin::new("rust".into(), "rust.lints".to_owned()),
            reach: Reach::Direct,
            files: BTreeMap::from([(address.file.clone(), declared)]),
        };
        let dir = tempfile::tempdir()?;
        let places = Places::new(paths::dir(dir.path())?, [], []);
        let declaration = Declaration::combine([output.claims(None)], places)?;
        fs::write(paths::under(dir.path(), &address.file), disk)?;
        store::save(dir.path(), None, state)?;
        let basis = Basis::Evaluated(declaration);
        let trace = trace(dir.path(), &basis, &address, unsaved, &Drafts::new())?;
        let terminal = Terminal {
            trace: &trace,
            color: false,
        };
        Ok(terminal.to_string())
    }

    #[test]
    fn a_file_written_whole_is_traced_by_its_unsaved_text() -> Result<()> {
        let wrote = "echo gens\n";
        let declared = || {
            OutputFile::Whole(Text {
                body: wrote.to_owned(),
                policy: Policy::Enforce,
                defined: None,
                executable: false,
            })
        };
        let written = WrittenText {
            kept: Kept::Written(TextHash::of(wrote.as_bytes())),
            origin: Origin::new("rust".into(), "rust.lints".to_owned()),
            registry: None,
            source: Source::Registry,
        };
        let file = ProjectFile::parse("run.sh")?;
        let state = State::from_iter([(file, Written::Whole(written))]);
        let saved = traced(declared(), &state, "run.sh", wrote, None)?;
        assert!(saved.contains("as gens wrote it"), "{saved}");
        let unsaved = traced(declared(), &state, "run.sh", wrote, Some("echo mine\n"))?;
        assert!(unsaved.contains("edited since gens wrote it"), "{unsaved}");
        Ok(())
    }

    #[test]
    fn a_layouts_refusal_is_traced_by_the_unsaved_table() -> Result<()> {
        let reason = "the member sets lints of its own";
        let unit = Keys::top("lints").child("workspace");
        let declared = || {
            let written = OutputUnit {
                value: Ok(Value::Boolean(true)),
                policy: Policy::Enforce,
                comments: Vec::new(),
                inner: None,
                own: Vec::new(),
                named: None,
            };
            let refusal = Refusal {
                reason: reason.to_owned(),
                holds: Holds::WhileCrowded,
            };
            OutputFile::Values(OutputValues {
                format: DataFormat::Toml,
                units: BTreeMap::from([(UnitSite::from(unit.clone()), written)]),
                containers: BTreeMap::new(),
                refused: BTreeMap::from([(unit.clone(), refusal)]),
            })
        };
        let (address, state) = ("Cargo.toml#lints.workspace", State::default());
        let (free, crowded) = (
            "[package]\n",
            "[package]\n[lints.rust]\nmissing_docs = \"warn\"\n",
        );
        for (disk, unsaved, refused) in [
            (free, None, false),
            (free, Some(crowded), true),
            (crowded, Some(free), false),
        ] {
            let said = traced(declared(), &state, address, disk, unsaved)?;
            assert_eq!(said.contains(reason), refused, "{said}");
        }
        Ok(())
    }
}
