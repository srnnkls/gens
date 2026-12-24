//! A trace as markdown, for hover: a first line that answers alone, bullets for the rest, and a
//! link to each place.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

use gens_registries::FilePath;

use crate::address::Extent;

use super::{Facts, Parts, Place, Trace, UnitPart, plain, settled_said};

/// A trace as markdown, for hover: its first line answers alone; links open each place, where
/// its file has a `url`.
pub fn markdown(trace: &Trace, url: impl Fn(&FilePath) -> Option<String>) -> String {
    let link = |place: &Place| match url(&place.file) {
        Some(url) => format!("[{}]({url}#L{})", plain(place), place.at.0),
        None => plain(place),
    };
    let code = |text: &str| format!("`{text}`");
    match &trace.parts {
        Parts::File(part) => single(trace, None, &part.facts(), &code, &link),
        Parts::Units(parts) => match parts.as_slice() {
            [part] if Extent::Unit(part.unit().clone()) == trace.address.extent => {
                single(trace, part.held(), &part.facts(), &code, &link)
            }
            parts => several(trace, parts, &code, &link),
        },
    }
}

/// What the file `held`, who set it and where it stands on the first line, then a bullet per
/// fact.
fn single(
    trace: &Trace,
    held: Option<&str>,
    facts: &Facts<'_>,
    code: &dyn Fn(&str) -> String,
    link: &dyn Fn(&Place) -> String,
) -> String {
    let Facts {
        standing: (_, standing),
        known,
        hold,
        resolution,
    } = facts;
    let mut first: Vec<String> = held.map(code).into_iter().collect();
    first.extend(known.setter_said(link));
    first.push(standing.clone());
    let mut out = first.join(", ");
    out.push('\n');
    let default = known.default_said(code, link);
    let path = known.path_said(*hold, code);
    let mut bullets: Vec<String> = default
        .map(|said| format!("default: {said}"))
        .into_iter()
        .collect();
    bullets.extend(path.map(|said| format!("path: {said}")));
    bullets.extend(resolution.clone());
    bullets.extend(trace.note());
    if !bullets.is_empty() {
        out.push('\n');
        for bullet in bullets {
            let _ = writeln!(out, "- {bullet}");
        }
    }
    out
}

/// How many values the address covers on the first line, then a bullet per value.
fn several(
    trace: &Trace,
    parts: &[UnitPart],
    code: &dyn Fn(&str) -> String,
    link: &dyn Fn(&Place) -> String,
) -> String {
    let mut out = String::new();
    let count = parts.len();
    let values = if count == 1 { "value" } else { "values" };
    let settled = settled_said(parts);
    let _ = match &settled {
        Some(said) => writeln!(out, "{count} {values}, {said}"),
        None => writeln!(out, "{count} {values}"),
    };
    out.push('\n');
    for part in parts {
        let (key, cell) = part.columns(&trace.address.extent);
        let mut row = if key.is_empty() {
            format!("- {}", cell.shown(code))
        } else {
            format!("- `{key}` {}", cell.shown(code))
        };
        let mut said = Vec::from_iter(part.known.row_said(link));
        if settled.is_none() {
            said.push(part.standing_said().1);
        }
        if !said.is_empty() {
            let _ = write!(row, ": {}", said.join("; "));
        }
        let _ = writeln!(out, "{row}");
    }
    if let Some(note) = trace.note() {
        let _ = writeln!(out, "- {note}");
    }
    out
}
