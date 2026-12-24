//! What gens wrote at a position of a file, by its record of the last sync.

use std::collections::BTreeSet;
use std::ops::Range;
use std::vec::IntoIter;

use gens_outputs::{Address, HeldValue, Keys, ProjectFile, UnitPath, UnitSite, Whence, Written};

use crate::locate::{Key, Step, keys_at};

/// The unit gens wrote at a position, or the table or list there, or the file written whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Here {
    pub(crate) address: Address,
    /// What gens wrote in it.
    pub(crate) written: Vec<Address>,
    /// The bytes naming it.
    pub(crate) span: Option<Range<usize>>,
}

#[derive(Debug)]
pub(crate) enum Search {
    Found(Option<Here>),
    List(InList),
}

/// A position in one of the tables of a keyed list, which only what the table holds tells from
/// the others.
#[derive(Debug)]
pub(crate) struct InList {
    list: Keys,
    index: usize,
    key: Key,
    search: Values,
}

#[derive(Debug)]
struct Values {
    file: ProjectFile,
    /// The units gens wrote and recorded the origin of.
    written: BTreeSet<UnitPath>,
    /// The steps left to the position, outermost first.
    keys: IntoIter<Key>,
    /// The units the steps taken lead to.
    units: Vec<(UnitPath, Key)>,
}

/// Searches the `file` holding `text` at the byte `offset`, none for a position past its end.
pub(crate) fn here(
    file: ProjectFile,
    written: Written,
    text: &str,
    offset: Option<usize>,
) -> Search {
    let written = match written {
        Written::Values(written) => written,
        Written::Whole(_) => {
            let address = Address::whole(file);
            return Search::Found(Some(Here {
                written: vec![address.clone()],
                address,
                span: None,
            }));
        }
    };
    let Some(offset) = offset else {
        return Search::Found(None);
    };
    let keys = keys_at(written.format, text, offset).into_iter();
    let units = written.units.into_iter();
    let search = Values {
        file,
        written: units
            .filter_map(|(unit, written)| match written.from {
                Whence::Recorded { .. } => Some(unit),
                Whence::Unrecorded => None,
            })
            .collect(),
        keys,
        units: Vec::new(),
    };
    search.go_on()
}

impl InList {
    /// The keys leading to the list.
    pub(crate) fn list(&self) -> &Keys {
        &self.list
    }

    /// Goes on with what the file holds at the list; none where that cannot be read.
    pub(crate) fn held(self, held: Option<&HeldValue>) -> Search {
        let Self {
            list,
            index,
            key,
            mut search,
        } = self;
        let tables = if let Some(HeldValue::List(tables)) = held {
            tables.as_slice()
        } else {
            &[]
        };
        let table = tables.get(index).and_then(|table| {
            let mut tables = search.written.iter();
            tables.find(|unit| match unit {
                UnitPath::Declared(UnitSite::Listed(listed)) => {
                    *unit.keys() == list && listed.names(table)
                }
                UnitPath::Declared(UnitSite::Value(_)) | UnitPath::Element { .. } => false,
            })
        });
        if let Some(table) = table.cloned() {
            search.units.push((table, key));
        }
        search.go_on()
    }
}

impl Values {
    fn go_on(mut self) -> Search {
        while let Some(key) = self.keys.next() {
            let unit = match (self.units.last().map(|(unit, _)| unit), &key.step) {
                (None, Step::Key(name)) => Keys::top(name).into(),
                (Some(UnitPath::Declared(UnitSite::Value(above))), Step::Key(name)) => {
                    above.child(name).into()
                }
                (Some(UnitPath::Declared(UnitSite::Value(above))), Step::Element(literal)) => {
                    above.element(literal)
                }
                (Some(UnitPath::Declared(UnitSite::Value(list))), Step::Item(index)) => {
                    if !self.keyed(list) {
                        continue;
                    }
                    return Search::List(InList {
                        list: list.clone(),
                        index: *index,
                        key,
                        search: self,
                    });
                }
                (None, Step::Element(_) | Step::Item(_))
                | (
                    Some(UnitPath::Declared(UnitSite::Listed(_)) | UnitPath::Element { .. }),
                    Step::Key(_) | Step::Element(_) | Step::Item(_),
                ) => break,
            };
            self.units.push((unit, key));
        }
        Search::Found(self.found())
    }

    /// Whether gens wrote tables into the list.
    fn keyed(&self, list: &Keys) -> bool {
        self.written.iter().any(|unit| match unit {
            UnitPath::Declared(UnitSite::Listed(_)) => unit.keys() == list,
            UnitPath::Declared(UnitSite::Value(_)) | UnitPath::Element { .. } => false,
        })
    }

    /// The innermost unit gens wrote on the way, or else the innermost table or list if gens
    /// wrote something in it.
    fn found(self) -> Option<Here> {
        let Self {
            file,
            written,
            units,
            ..
        } = self;
        let innermost = units.iter().rfind(|(unit, _)| written.contains(unit));
        let (unit, key) = innermost.or(units.last())?;
        let inside = written.iter().filter(|inside| unit.covers(inside));
        let written: Vec<Address> = inside
            .map(|unit| Address::unit(file.clone(), unit.clone()))
            .collect();
        (!written.is_empty()).then(|| Here {
            address: Address::unit(file, unit.clone()),
            written,
            span: Some(key.span.clone()).filter(|span| !span.is_empty()),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use gens_outputs::{
        Acquired, DataFormat, Entry, Extent, Origin, Policy, Source, WrittenUnit, WrittenValues,
    };

    use super::*;

    /// What is found at the first `marker` of a file gens wrote `units` into, which holds `text`
    /// and at the list asked about tables of these `crates`.
    fn found(units: &[&str], text: &str, marker: &str, crates: &[&str]) -> Option<Here> {
        let unit = |unit: &&str| {
            let written = WrittenUnit {
                entry: Entry {
                    hash: [0; 32].into(),
                    policy: Policy::Enforce,
                },
                from: Whence::Recorded {
                    origin: Origin::new("p".into(), "p.outputs".to_owned()),
                    source: Source::Registry,
                    acquired: Acquired::Wrote,
                },
            };
            (unit.parse().unwrap(), written)
        };
        let written = Written::Values(WrittenValues {
            format: DataFormat::Toml,
            units: units.iter().map(unit).collect(),
            unaddressed: BTreeMap::new(),
            comments: BTreeMap::new(),
            made: BTreeSet::new(),
            registries: BTreeMap::new(),
            containers: BTreeMap::new(),
            created: false,
        });
        let file = ProjectFile::parse("deny.toml").unwrap();
        match here(file, written, text, text.find(marker)) {
            Search::Found(found) => found,
            Search::List(list) => {
                let table = |name: &&str| {
                    let name = HeldValue::Text((*name).to_owned());
                    HeldValue::Table([("crate".to_owned(), name)].into())
                };
                let held = HeldValue::List(crates.iter().map(table).collect());
                let Search::Found(found) = list.held(Some(&held)) else {
                    panic!("searches another list");
                };
                found
            }
        }
    }

    fn unit(here: Option<Here>) -> Option<String> {
        match here?.address.extent {
            Extent::Unit(unit) => Some(unit.to_string()),
            Extent::Whole => None,
        }
    }

    #[test]
    fn a_position_in_a_list_of_tables_is_in_the_table_recorded_or_the_list_owned_whole() {
        let units = [r#"deny[crate="redb"]"#, "skip"];
        let text = "[[deny]]\ncrate = \"regex\"\n\n[[deny]] # ours\ncrate = \"redb\"\nwrappers = [\"store\"]\n\n[[skip]]\nname = \"syn\"\n";
        for (marker, expected) in [
            ("\"regex\"", None),
            ("[[deny]] # ours", Some(r#"deny[crate="redb"]"#)),
            ("\"store\"", Some(r#"deny[crate="redb"]"#)),
            ("[[skip]]", Some("skip")),
            ("\"syn\"", Some("skip")),
        ] {
            let found = unit(found(&units, text, marker, &["regex", "redb"]));
            assert_eq!(found.as_deref(), expected, "{marker}");
        }
    }

    #[test]
    fn a_table_is_looked_for_in_its_own_list() {
        let units = [r#"deny[crate="redb"]"#, r#"skip[crate="redb"]"#];
        let text = "skip = [{ crate = \"redb\" }]\n";
        let here = found(&units, text, "redb", &["redb"]).unwrap();
        assert_eq!(here.address.to_string(), r#"deny.toml#skip[crate="redb"]"#);
        assert_eq!(here.span, None);
    }

    #[test]
    fn a_table_gens_wrote_into_holds_what_it_wrote_there() {
        let text = "[lints]\nmine = 1\nours = 2\n\n[other]\nx = 1\n";
        let units = ["lints.ours", "lints.warn", "name"];
        let table = found(&units, text, "[lints]", &[]).unwrap();
        assert_eq!(table.address.to_string(), "deny.toml#lints");
        let written: Vec<String> = table.written.iter().map(Address::to_string).collect();
        assert_eq!(written, ["deny.toml#lints.ours", "deny.toml#lints.warn"]);
        let value = found(&units, text, "2", &[]).unwrap();
        assert_eq!(value.address.to_string(), "deny.toml#lints.ours");
        assert_eq!(value.written, std::slice::from_ref(&value.address));
        assert_eq!(&text[value.span.unwrap()], "ours");
        for elsewhere in ["1\nours", "[other]", "x"] {
            assert_eq!(found(&units, text, elsewhere, &[]), None, "{elsewhere}");
        }
    }
}
