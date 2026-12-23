//! A trace as markdown, for hover: a first line that answers alone, bullets for the rest, and a
//! link to each place.

use std::fmt::Write as _;
use std::path::Path;

use super::{Place, Trace, plain};

/// A trace as markdown, for hover: its first line answers alone; links open each place, where
/// its file has a `url`.
pub(crate) fn markdown(trace: &Trace, url: impl Fn(&Path) -> Option<String>) -> String {
    let link = |place: &Place| match url(&place.file) {
        Some(url) => format!("[{}]({url}#L{})", plain(place), place.at.0),
        None => plain(place),
    };
    let code = |text: &str| format!("`{text}`");
    let mut out = String::new();
    let address = &trace.address;
    let single = matches!(trace.parts.as_slice(), [part] if part.extent() == address.extent);
    if single {
        let part = &trace.parts[0];
        let mut head: Vec<String> = Vec::new();
        if let Some(held) = part.held() {
            head.push(code(held));
        }
        head.extend(part.setter_said(&link));
        let (_, said) = part.standing_said();
        head.push(said);
        let _ = writeln!(out, "{}", head.join(", "));
        let mut bullets = Vec::new();
        if let Some(said) = part.proposed_said(&code, &link) {
            bullets.push(format!("default: {said}"));
        }
        if let Some(said) = part.path_said(&code) {
            bullets.push(format!("path: {said}"));
        }
        bullets.extend(part.resolution_said());
        bullets.extend(trace.note());
        if !bullets.is_empty() {
            out.push('\n');
            for bullet in bullets {
                let _ = writeln!(out, "- {bullet}");
            }
        }
        return out;
    }
    let count = trace.parts.len();
    let values = if count == 1 { "value" } else { "values" };
    if trace.settled() {
        let _ = writeln!(out, "{count} {values}, {}", trace.settled_said());
    } else {
        let _ = writeln!(out, "{count} {values}");
    }
    out.push('\n');
    for part in &trace.parts {
        let (key, cell) = part.columns(&address.extent);
        let mut row = if key.is_empty() {
            format!("- {}", cell.shown(&code))
        } else {
            format!("- `{key}` {}", cell.shown(&code))
        };
        let mut said = part.row_said(&link);
        if !trace.settled() {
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
