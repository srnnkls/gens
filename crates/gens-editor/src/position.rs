//! Places in a text as an editor counts them: lines, and characters within a line.

use alloc::vec::Vec;
use core::ops;

use gens_registries::FilePath;

/// How positions count characters within a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// By bytes.
    Utf8,
    /// By UTF-16 code units.
    Utf16,
}

impl Encoding {
    fn width(self, char: char) -> usize {
        match self {
            Self::Utf8 => char.len_utf8(),
            Self::Utf16 => char.len_utf16(),
        }
    }
}

/// A position between two characters of a text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Position {
    /// The line, counted from 0.
    pub line: u32,
    /// The character within it, counted from 0.
    pub character: u32,
}

/// What lies between two positions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Range {
    /// Where it starts.
    pub start: Position,
    /// Where it ends.
    pub end: Position,
}

/// A range of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The file.
    pub file: FilePath,
    /// The range in it.
    pub range: Range,
}

/// A text by its lines, translating byte offsets and positions.
pub(crate) struct Lines<'t> {
    text: &'t str,
    starts: Vec<usize>,
}

impl<'t> Lines<'t> {
    pub(crate) fn new(text: &'t str) -> Self {
        let starts = core::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at.saturating_add(1)))
            .collect();
        Self { text, starts }
    }

    /// The bytes of the line a position lies in, without its line break.
    pub(crate) fn line(&self, position: Position) -> Option<ops::Range<usize>> {
        let mut starts = self.starts.iter().skip(position.line.try_into().ok()?);
        let start = *starts.next()?;
        let next = starts.next();
        let end = next.map_or(self.text.len(), |next| next.saturating_sub(1));
        Some(start..end)
    }

    /// The byte offset of a position; past a line's end, its end.
    pub(crate) fn offset(&self, position: Position, encoding: Encoding) -> Option<usize> {
        let character = usize::try_from(position.character).ok()?;
        let line = self.line(position)?;
        let text = self.text.get(line.clone())?;
        let mut units = 0_usize;
        let within = text
            .char_indices()
            .find(|(_, char)| {
                units = units.saturating_add(encoding.width(*char));
                units > character
            })
            .map_or(text.len(), |(at, _)| at);
        Some(line.start.saturating_add(within))
    }

    fn position(&self, offset: usize, encoding: Encoding) -> Position {
        let after = self.starts.partition_point(|start| *start <= offset);
        let line = after.saturating_sub(1);
        let start = self.starts.get(line).copied().unwrap_or_default();
        let before = self
            .text
            .get(start..offset.min(self.text.len()))
            .unwrap_or("");
        let character = before.chars().fold(0_usize, |units, char| {
            units.saturating_add(encoding.width(char))
        });
        Position {
            line: saturate(line),
            character: saturate(character),
        }
    }

    pub(crate) fn range(&self, span: &ops::Range<usize>, encoding: Encoding) -> Range {
        Range {
            start: self.position(span.start, encoding),
            end: self.position(span.end, encoding),
        }
    }
}

fn saturate(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn positions_count_utf16_units_and_offsets_bytes() {
        let lines = Lines::new("a = 1\nname = \"😀x\"\n");
        let x = "a = 1\nname = \"😀".len();
        assert_eq!(lines.position(x, Encoding::Utf16), at(1, 10));
        assert_eq!(lines.position(x, Encoding::Utf8), at(1, 12));
        assert_eq!(lines.offset(at(1, 10), Encoding::Utf16), Some(x));
        assert_eq!(lines.offset(at(1, 12), Encoding::Utf8), Some(x));
        assert_eq!(lines.offset(at(0, 99), Encoding::Utf16), Some(5));
    }

    #[test]
    fn a_line_ends_before_its_break() {
        let lines = Lines::new("a = 1\n\nb");
        let bytes = [0, 1, 2, 3].map(|line| lines.line(at(line, 0)));
        assert_eq!(bytes, [Some(0..5), Some(6..6), Some(7..8), None]);
    }
}
