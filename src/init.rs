//! `gens init`: starts or extends a project's `gens.ncl`, fills the values it leaves out and
//! syncs.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs};

use gens_nickel::{lock::LOCK, project};
use gens_project::{
    Captured, Cleared, DECLARATION, Draft, FieldPath, Filled, Given, ImportName, Named, Setting,
    Term,
};

use crate::Result;
use crate::ask;
use crate::change::{self, Before, Change};
use crate::cli::InitArgs;
use crate::evaluation;
use crate::graph;
use crate::keep;
use crate::sync::Failed;

pub(crate) fn init(project: &Path, arguments: InitArgs) -> Result<ExitCode> {
    let InitArgs {
        entries,
        registry,
        settle,
        sets,
        refresh,
        yes,
    } = arguments;
    let root = fs::canonicalize(project)?;
    let declaration = root.join(DECLARATION);
    let before = Change {
        declaration: Before::read(&root, DECLARATION)?,
        lock: Some(Before::read(&root, LOCK)?),
    };
    let forges = gens_git::forges();
    let named = match registry.declared(&forges)? {
        Some(registry) => Some(Named {
            name: ImportName::try_from(graph::name(&root, &registry)?)?,
            registry,
        }),
        None => None,
    };
    let entries = entries
        .into_iter()
        .map(|entry| entry.within(named.as_ref().map(|named| named.name.name())))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut draft = match before.declaration.text.clone() {
        Some(text) => {
            let spans = project::refilled(&declaration, &text, &refresh)?;
            let cleared = Cleared::new(text, spans);
            let top = project::top_level(&declaration, cleared.text(), &forges)?;
            Draft::of(cleared, &top, named.as_ref(), &entries)?
        }
        None => Draft::new(env!("CARGO_PKG_VERSION"), named.as_ref(), &entries)?,
    };
    let sets = sets
        .into_iter()
        .map(|(path, value)| set(Setting::new(&path, value)?))
        .collect::<Result<Vec<_>>>()?;
    for (path, value) in sets {
        draft.set(path, value)?;
    }
    let text = draft.text();
    if let Some(text) = &text {
        change::replace(&root, DECLARATION, text)?;
    }
    let interactive = !yes && ask::possible();
    let synced = fill(&root, draft, interactive)
        .map_err(Failed::from)
        .and_then(|captured| Ok((captured, keep::sync(&root, &BTreeMap::new(), &settle.0)?)));
    let (captured, (synced, kept)) = match synced {
        Ok(synced) => synced,
        Err(error) => return Err(before.failed(&error, settle.command())?.into()),
    };
    if text.is_some() || !kept.is_empty() || !captured.is_empty() {
        let written = if before.declaration.text.is_some() {
            "replaced"
        } else {
            "created"
        };
        println!("{DECLARATION}: {written}");
    }
    for captured in &captured {
        println!("{captured}");
    }
    for kept in &kept {
        println!("{kept}");
    }
    Ok(crate::report(&synced))
}

/// The value `--set` gives, a Nickel expression once Nickel can read it.
fn set(Setting { path, given }: Setting) -> Result<(FieldPath, Term)> {
    let value = match given {
        Given::Expression(source) => project::expression(&path, source)?,
        Given::Text(text) => Term::Text(text),
        Given::Variable(name) => Term::Text(env::var(&name).map_err(|_| {
            let path = path.dotted();
            format!("--set {path}=@env:{name}: {name} is not set")
        })?),
    };
    Ok((path, value))
}

/// Fills the values `gens.ncl` leaves out, in one record with the ones `--set` gives: as the
/// person at the terminal answers, or from the host.
fn fill(root: &Path, mut draft: Draft, interactive: bool) -> Result<Vec<Captured>> {
    let unfilled = evaluation::unfilled(root)?;
    let captured = if interactive {
        unfilled.answered(ask::ask)?
    } else {
        let mut captured = Vec::new();
        for filled in unfilled.filled()? {
            match filled {
                Filled::Set(value) => captured.push(value),
                Filled::LeftOut(left) => eprintln!("warning: {left}"),
            }
        }
        captured
    };
    if !captured.is_empty() {
        draft.fill(&captured)?;
        if let Some(text) = draft.text() {
            change::replace(root, DECLARATION, &text)?;
        }
    }
    Ok(captured)
}
