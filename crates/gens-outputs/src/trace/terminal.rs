//! A trace as the terminal shows it: the address and its value first, a labelled line per fact,
//! aligned rows for several values; colored on a terminal.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::address::Extent;
use crate::origin::Source;

use super::{Facts, Known, Parts, Place, Set, Tone, Trace, UnitPart, plain, settled_said};

/// A trace as the terminal shows it: colored where `color` holds.
#[derive(Debug, Clone, Copy)]
pub struct Terminal<'t> {
    /// The trace.
    pub trace: &'t Trace,
    /// Whether it is colored.
    pub color: bool,
}

impl Terminal<'_> {
    fn paint(&self, tone: Tone, text: &str) -> String {
        let code = match tone {
            Tone::Settled => "32",
            Tone::Pending => "33",
            Tone::Conflict => "31",
            Tone::Quiet => "2",
        };
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    fn dim(&self, text: &str) -> String {
        self.paint(Tone::Quiet, text)
    }
}

impl fmt::Display for Terminal<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Trace { address, parts, .. } = self.trace;
        match parts {
            Parts::File(part) => {
                self.single(f, &format!("{address}, written whole"), &part.facts())
            }
            Parts::Units(parts) => match parts.as_slice() {
                [part] if Extent::Unit(part.unit().clone()) == address.extent => {
                    let head = match part.held() {
                        Some(held) => format!("{address} = {held}"),
                        None => format!("{address}, not in the file"),
                    };
                    self.single(f, &head, &part.facts())
                }
                parts => self.several(f, parts),
            },
        }
    }
}

impl Terminal<'_> {
    /// The address and its value, `head`, on the first line, then a labelled line per fact.
    fn single(&self, f: &mut fmt::Formatter<'_>, head: &str, facts: &Facts<'_>) -> fmt::Result {
        let trace = self.trace;
        let link = |place: &Place| self.dim(&plain(place));
        let code = |text: &str| text.to_owned();
        writeln!(f, "{head}")?;
        let Facts {
            standing: (tone, said),
            known,
            hold,
            resolution,
        } = facts;
        let mut rows: Vec<(&str, String)> = vec![("", self.paint(*tone, said))];
        match known {
            Known::Declared(_, Set::Project { at, .. }) => rows.push(match at {
                Some(place) => ("set in", link(place)),
                None => (
                    "set by",
                    "the package, from values the project sets".to_owned(),
                ),
            }),
            Known::Recorded(lineage) => match lineage.source {
                Source::Project => rows.push(("set in", "gens.ncl".to_owned())),
                Source::Registry | Source::Unregistered => {}
            },
            Known::Declared(_, Set::Registry(_) | Set::Unregistered) | Known::Nothing => {}
        }
        if let Some(said) = known.default_said(&code, &link) {
            rows.push(("default", said));
        }
        if let Some(said) = known.path_said(*hold, &code) {
            rows.push(("path", said));
        }
        if trace.created {
            rows.push((
                "",
                "created by gens; it goes once nothing gens wrote is left".to_owned(),
            ));
        }
        rows.extend(resolution.iter().map(|said| ("", said.clone())));
        if let Some(note) = trace.note() {
            rows.push(("", self.dim(&note)));
        }
        let width = rows.iter().map(|(label, _)| label.len()).max().unwrap_or(0);
        for (label, text) in rows {
            if label.is_empty() {
                writeln!(f, "  {text}")?;
            } else {
                writeln!(f, "  {label:<width$}  {text}")?;
            }
        }
        Ok(())
    }

    /// The address and how many values it covers, then a row per value, aligned in columns.
    fn several(&self, f: &mut fmt::Formatter<'_>, parts: &[UnitPart]) -> fmt::Result {
        let trace = self.trace;
        let link = |place: &Place| self.dim(&plain(place));
        let code = |text: &str| text.to_owned();
        let address = &trace.address;
        let count = parts.len();
        let values = if count == 1 { "value" } else { "values" };
        let settled = settled_said(parts);
        match &settled {
            Some(said) => writeln!(
                f,
                "{address}: {count} {values}, {}",
                self.paint(Tone::Settled, said)
            )?,
            None => writeln!(f, "{address}: {count} {values}")?,
        }
        if trace.created {
            writeln!(
                f,
                "  created by gens; it goes once nothing gens wrote is left"
            )?;
        }
        let rows: Vec<(String, String, String)> = parts
            .iter()
            .map(|part| {
                let (key, cell) = part.columns(&address.extent);
                let held = cell.shown(&code);
                let mut said = Vec::from_iter(part.known.row_said(&link));
                if settled.is_none() {
                    let (tone, standing) = part.standing_said();
                    said.push(self.paint(tone, &standing));
                }
                (key, held, said.join("; "))
            })
            .collect();
        let key_width = rows
            .iter()
            .map(|(key, _, _)| key.chars().count())
            .max()
            .unwrap_or(0);
        let held_width = rows
            .iter()
            .map(|(_, held, _)| held.chars().count())
            .max()
            .unwrap_or(0);
        for (key, held, said) in rows {
            let key_pad = key_width.saturating_sub(key.chars().count());
            let held_pad = held_width.saturating_sub(held.chars().count());
            if key_width == 0 {
                writeln!(f, "  {held}{:held_pad$}  {said}", "")?;
            } else {
                writeln!(f, "  {key}{:key_pad$}  {held}{:held_pad$}  {said}", "", "")?;
            }
        }
        for part in parts {
            if let Some(resolution) = part.resolution_said() {
                let (key, cell) = part.columns(&address.extent);
                writeln!(f, "  {key} {}: {resolution}", cell.shown(&code))?;
            }
        }
        if let Some(note) = trace.note() {
            writeln!(f, "  {}", self.dim(&note))?;
        }
        Ok(())
    }
}
