//! Places in a text as an editor counts them: lines, and characters within a line.

use std::ops;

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
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self { text, starts }
    }

    fn line(&self, line: usize) -> Option<&'t str> {
        let start = *self.starts.get(line)?;
        let end = self
            .starts
            .get(line + 1)
            .map_or(self.text.len(), |end| end - 1);
        self.text.get(start..end)
    }

    /// The byte offset of a position; past a line's end, its end.
    pub(crate) fn offset(&self, position: Position, encoding: Encoding) -> Option<usize> {
        let line = usize::try_from(position.line).ok()?;
        let character = usize::try_from(position.character).ok()?;
        let text = self.line(line)?;
        let mut units = 0;
        let within = text
            .char_indices()
            .find(|(_, char)| {
                units += encoding.width(*char);
                units > character
            })
            .map_or(text.len(), |(at, _)| at);
        Some(self.starts[line] + within)
    }

    fn position(&self, offset: usize, encoding: Encoding) -> Position {
        let line = self.starts.partition_point(|start| *start <= offset) - 1;
        let start = self.starts[line];
        let before = self
            .text
            .get(start..offset.min(self.text.len()))
            .unwrap_or("");
        let character: usize = before.chars().map(|char| encoding.width(char)).sum();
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
}
