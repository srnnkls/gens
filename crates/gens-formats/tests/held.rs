//! What a file holds at a unit.

#![cfg(test)]

use std::collections::BTreeSet;

use gens_outputs::{DataFormat, HeldValue, UnitPath};

fn at(format: DataFormat, text: &str, address: &str) -> Option<HeldValue> {
    let unit: UnitPath = address.parse().unwrap();
    let asked = BTreeSet::from([unit.clone()]);
    let held = gens_formats::held(format, Some(text.as_bytes()), &asked).unwrap();
    held.at(&unit).cloned()
}

#[test]
fn a_value_is_read_past_the_comments_around_it() {
    let text = "{\n  // mine\n  \"a\": { \"b\": [1, 2,], }, // too\n}\n";
    let list = HeldValue::List(vec![HeldValue::Integer(1), HeldValue::Integer(2)]);
    assert_eq!(at(DataFormat::Jsonc, text, "a.b"), Some(list));
    assert_eq!(at(DataFormat::Jsonc, text, "a.c"), None);
}

#[test]
fn a_table_of_a_keyed_list_is_declared_without_its_key() {
    let text = "[[tools]]\nid = \"a\"\nv = 1\n\n[[tools]]\nid = \"b\"\nv = 2.5\n";
    let address = "tools[id=\"b\"]";
    let unit: UnitPath = address.parse().unwrap();
    let held = at(DataFormat::Toml, text, address);
    assert_eq!(
        held.zip(unit.site())
            .map(|(held, site)| site.declares(held)),
        Some(HeldValue::Table(
            [("v".to_owned(), HeldValue::Float(2.5))].into()
        ))
    );
    assert_eq!(at(DataFormat::Toml, text, "tools[id=\"c\"]"), None);
}
