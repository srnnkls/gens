//! Merges what a package changes in a text into a file the project edited.

use std::path::Path;
use std::process::Command;

use gens_outputs::{ProjectFile, TextHash};

/// A project's edits and a package's change of one text, together.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Merged {
    Clean(String),
    /// Both change the same lines, which hold both versions between markers.
    Overlapping(String),
}

/// Joins what `edited` and `desired` each change in `base`.
pub(crate) fn merge(base: &str, edited: &str, desired: &str) -> Merged {
    match diffy::merge(base, edited, desired) {
        Ok(text) => Merged::Clean(text),
        Err(text) => Merged::Overlapping(text),
    }
}

/// Whether a text still holds a marker of an overlap.
pub(crate) fn marked(text: &str) -> bool {
    text.lines()
        .any(|line| matches!(line, "<<<<<<< ours" | ">>>>>>> theirs"))
}

/// The version of a file with this hash in git's history, where git has one.
pub(crate) fn committed(root: &Path, file: &ProjectFile, wanted: TextHash) -> Option<String> {
    let git = |arguments: &[&str]| {
        let output = Command::new("git")
            .arg("--literal-pathspecs")
            .args(arguments)
            .current_dir(root)
            .output()
            .ok()?;
        output.status.success().then_some(output.stdout)
    };
    let path = file.to_string();
    let log = git(&[
        "log",
        "--format=",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--",
        &path,
    ])?;
    String::from_utf8_lossy(&log)
        .lines()
        .filter_map(|line| line.split(' ').nth(3))
        .filter_map(|blob| git(&["cat-file", "blob", blob]))
        .find(|version| TextHash::of(version) == wanted)
        .and_then(|version| String::from_utf8(version).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "a\nb\nc\nd\ne\n";

    #[test]
    fn changes_to_separate_lines_come_together() {
        let merged = merge(BASE, "A\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\nf\n");
        assert_eq!(merged, Merged::Clean("A\nb\nc\nd\nE\nf\n".to_owned()));
        assert_eq!(merge(BASE, "a\n", BASE), Merged::Clean("a\n".to_owned()));
        assert_eq!(merge(BASE, "x\n", "x\n"), Merged::Clean("x\n".to_owned()));
    }

    #[test]
    fn changes_to_the_same_line_are_marked() {
        for end in ["\n", ""] {
            let ours = format!("a\nb\nmine{end}");
            let theirs = format!("a\nb\nnew{end}");
            let Merged::Overlapping(text) = merge("a\nb\nc", &ours, &theirs) else {
                panic!("merged");
            };
            assert!(marked(&text), "{text}");
            assert!(text.contains("mine") && text.contains("new"), "{text}");
        }
        assert!(!marked(BASE));
        assert!(!marked("<<<<<<< HEAD\n"));
    }
}
