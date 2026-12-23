//! A trace as the terminal shows it: the address and its value first, a labelled line per fact,
//! aligned rows for several values; colored on a terminal.

use std::fmt;

use gens_outputs::Extent;

use super::{Part, Place, Setter, Tone, Trace, plain};

/// A trace as the terminal shows it: colored where `color` holds.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Terminal<'t> {
    /// The trace.
    pub(crate) trace: &'t Trace,
    /// Whether it is colored.
    pub(crate) color: bool,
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
        match self.trace.parts.as_slice() {
            [part] if part.extent() == self.trace.address.extent => self.single(f, part),
            _ => self.several(f),
        }
    }
}

impl Terminal<'_> {
    /// The address and its value on the first line, then a labelled line per fact.
    fn single(&self, f: &mut fmt::Formatter<'_>, part: &Part) -> fmt::Result {
        let trace = self.trace;
        let link = |place: &Place| self.dim(&plain(place));
        let code = |text: &str| text.to_owned();
        let address = &trace.address;
        match part.held() {
            Some(held) => writeln!(f, "{address} = {held}")?,
            None if part.extent() == Extent::Whole => writeln!(f, "{address}, written whole")?,
            None => writeln!(f, "{address}, not in the file")?,
        }
        let (tone, said) = part.standing_said();
        let mut rows: Vec<(&str, String)> = vec![("", self.paint(tone, &said))];
        match &part.setter {
            Some(Setter::Project(Some(place))) => rows.push(("set in", link(place))),
            Some(Setter::Project(None)) => rows.push(("set in", "gens.ncl".to_owned())),
            Some(Setter::Through) => rows.push((
                "set by",
                "the package, from values the project sets".to_owned(),
            )),
            _ => {}
        }
        if let Some(said) = part.proposed_said(&code, &link) {
            rows.push(("default", said));
        }
        if let Some(said) = part.path_said(&code) {
            rows.push(("path", said));
        }
        if trace.created {
            rows.push((
                "",
                "created by gens; it goes once nothing gens wrote is left".to_owned(),
            ));
        }
        if let Some(resolution) = part.resolution_said() {
            rows.push(("", resolution));
        }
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
    fn several(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let trace = self.trace;
        let link = |place: &Place| self.dim(&plain(place));
        let code = |text: &str| text.to_owned();
        let address = &trace.address;
        let count = trace.parts.len();
        let values = if count == 1 { "value" } else { "values" };
        let settled = trace.settled();
        if settled {
            writeln!(
                f,
                "{address}: {count} {values}, {}",
                self.paint(Tone::Settled, &trace.settled_said())
            )?;
        } else {
            writeln!(f, "{address}: {count} {values}")?;
        }
        if trace.created {
            writeln!(
                f,
                "  created by gens; it goes once nothing gens wrote is left"
            )?;
        }
        let rows: Vec<(String, String, String)> = trace
            .parts
            .iter()
            .map(|part| {
                let (key, cell) = part.columns(&address.extent);
                let held = cell.shown(&code);
                let mut said = part.row_said(&link);
                if !settled {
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
            let key_pad = key_width - key.chars().count();
            let held_pad = held_width - held.chars().count();
            if key_width == 0 {
                writeln!(f, "  {held}{:held_pad$}  {said}", "")?;
            } else {
                writeln!(f, "  {key}{:key_pad$}  {held}{:held_pad$}  {said}", "", "")?;
            }
        }
        for part in &trace.parts {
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
