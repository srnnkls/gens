//! gens and meros read and write one address syntax, each with its own code.

use gens_outputs::{Keys, UnitKey as RecordedKey, UnitPath};
use meros::{Segment, UnitKey};

/// Draws the same numbers in every run.
struct Random(usize);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) % limit
    }

    fn text(&mut self, parts: &[&str], most: usize) -> String {
        let count = self.below(most + 1);
        (0..count).map(|_| parts[self.below(parts.len())]).collect()
    }
}

const PARTS: &[&str] = &[
    "a",
    "b-c",
    "é",
    "😀",
    ".",
    " ",
    "\n",
    "\r",
    "\t",
    "\u{0}",
    "\u{1}",
    "\u{7f}",
    "\u{2028}",
    "#",
    "\"",
    "'",
    "\"\"\"",
    "'''",
    "\\",
    "\\n",
    "\\e",
    "\\x41",
    "\\u0041",
    "\\U0001F600",
    "[",
    "]",
    "=",
    "[=",
    "[]",
    "[a=1]",
    "[a=\"x\"]",
    "[=1]",
    "[=\"x\"]",
    "\"x\"",
    "'x'",
    "\"a.b\"",
    "0x1F",
    "0o17",
    "0b1",
    "1_0",
    "+5",
    "-5",
    "1.5",
    "1e5",
    "9223372036854775808",
    "1979-05-27",
    "true",
    "inf",
    "null",
    "{",
    "}",
    ":",
    ",",
    "[\"x\",1]",
    "{\"$float\":\"1.5\"}",
];

const JSON: &[&str] = &[
    "0",
    "1",
    "5",
    ".",
    "-",
    "+",
    "e",
    "E",
    "\"",
    "\\",
    "\\n",
    "\\/",
    "\\u001f",
    "\\u001F",
    "\u{1}",
    "é",
    "\"a\"",
    "\"b\"",
    "\"😀\"",
    "\"\u{ffff}\"",
    "[",
    "]",
    "{",
    "}",
    ",",
    ":",
    "null",
    "true",
    " ",
];

const DIGITS: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

/// Whether segments lead to a unit gens can declare or own.
fn lead_to_unit(segments: &[Segment]) -> bool {
    match segments {
        [list @ .., Segment::Element(_)] => lead_to_value(list),
        [list @ .., Segment::Select { .. }] => lead_to_value(list) || lead_to_field(list),
        value => lead_to_value(value) || lead_to_field(value),
    }
}

fn lead_to_value(segments: &[Segment]) -> bool {
    segments.iter().all(|step| matches!(step, Segment::Key(_)))
}

/// Whether segments lead to a field of a table of a keyed list but the one telling it apart.
fn lead_to_field(segments: &[Segment]) -> bool {
    match segments {
        [table @ .., Segment::Key(name)] => {
            matches!(table.last(), Some(Segment::Select { field, .. }) if field != name)
                && lead_to_unit(table)
        }
        _ => false,
    }
}

fn read_by_meros(text: &str) -> Option<String> {
    if let Ok(key) = UnitKey::try_from(text.to_owned()) {
        return lead_to_unit(key.segments()).then(|| key.as_str().to_owned());
    }
    let path = meros::Path::parse(text).ok()?;
    lead_to_unit(path.segments()).then(|| path.to_string())
}

fn assert_recorded_alike(text: &str) {
    let gens: Option<RecordedKey> = text.parse().ok();
    let meros = UnitKey::try_from(text.to_owned()).ok();
    assert_eq!(
        gens.as_ref().map(RecordedKey::as_str),
        meros.as_ref().map(UnitKey::as_str),
        "{text:?}"
    );
}

fn read_by_gens(text: &str) -> Option<String> {
    let unit: UnitPath = text.parse().ok()?;
    Some(unit.to_string())
}

#[test]
fn an_address_reads_in_gens_as_in_meros() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut read = 0;
    for _ in 0..300_000 {
        let text = random.text(PARTS, 8);
        let address = read_by_gens(&text);
        assert_eq!(address, read_by_meros(&text), "{text:?}");
        assert_recorded_alike(&text);
        read += usize::from(address.is_some());
    }
    assert!(read > 10_000, "only {read} addresses");
}

#[test]
fn an_address_in_a_nested_list_reads_in_gens_as_in_meros() {
    let steps = &[".a", ".b", "[a=1]", "[b=\"x\"]", "[=1]", "[]"];
    let mut random = Random(0x1B87_3593_CC9E_2D51);
    let mut read = 0;
    for _ in 0..300_000 {
        let text = format!("a{}", random.text(steps, 6));
        let address = read_by_gens(&text);
        assert_eq!(address, read_by_meros(&text), "{text:?}");
        read += usize::from(address.is_some_and(|address| address.matches('=').count() > 1));
    }
    assert!(read > 1_000, "only {read} nested addresses");
}

#[test]
fn an_element_is_canonical_json_in_gens_as_in_meros() {
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let mut read = 0;
    for round in 0..200_000 {
        let json = if round % 2 == 0 {
            random.text(JSON, 6)
        } else {
            let digits = random.text(DIGITS, 17);
            match random.below(4) {
                0 => digits,
                1 => format!("{}.{digits}", random.below(100)),
                2 => format!("0.00{digits}"),
                _ => format!("{}.{digits}e+{}", random.below(10), random.below(300)),
            }
        };
        let text = format!("a[={json}]");
        let address = read_by_gens(&text);
        assert_eq!(address, read_by_meros(&text), "{text:?}");
        assert_recorded_alike(&text);
        read += usize::from(address.is_some());
    }
    assert!(read > 10_000, "only {read} elements");
}

#[test]
fn a_key_of_any_text_is_written_in_gens_as_in_meros() {
    let mut random = Random(0xD1B5_4A32_D192_ED03);
    for _ in 0..100_000 {
        let name = random.text(PARTS, 5);
        let written = Keys::top(&name).to_string();
        let path = meros::Path::parse(&written).unwrap();
        assert_eq!(path.segments(), [Segment::Key(name)]);
        assert_eq!(path.to_string(), written);
    }
}
