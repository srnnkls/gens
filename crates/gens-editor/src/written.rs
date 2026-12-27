//! What gens wrote at a position of a file, by its record of the last sync.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec;
use alloc::vec::{IntoIter, Vec};
use core::iter::successors;
use core::ops::Range;

use gens_outputs::{
    Address, DataFormat, HeldValue, Keys, ListSite, Listed, ProjectFile, UnitPath, UnitSite,
    Whence, Written,
};

/// One key on the way to a position in a data file, and the bytes it is written at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// What it names.
    pub name: KeyName,
    /// The bytes; empty for an element of a list without a header of its own.
    pub span: Range<usize>,
}

/// What a key on the way to a position names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyName {
    /// A field.
    Field(String),
    /// A scalar element of a list by its value, as an address writes it.
    Element(String),
    /// Any other element of a list, by its place in it.
    Item(usize),
}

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
    Keys(InFile),
    List(InList),
}

/// A position in a file gens wrote values into, whose keys there are not known yet.
#[derive(Debug)]
pub(crate) struct InFile {
    pub(crate) format: DataFormat,
    pub(crate) offset: usize,
    file: ProjectFile,
    /// The units gens wrote and recorded the origin of.
    written: BTreeSet<UnitPath>,
}

/// A position in one of the tables of a keyed list, which only what the table holds tells from
/// the others.
#[derive(Debug)]
pub(crate) struct InList {
    pub(crate) format: DataFormat,
    list: ListSite,
    index: usize,
    key: Key,
    search: Values,
}

#[derive(Debug)]
struct Values {
    format: DataFormat,
    file: ProjectFile,
    /// The units gens wrote and recorded the origin of.
    written: BTreeSet<UnitPath>,
    /// The keys left to the position, outermost first.
    keys: IntoIter<Key>,
    /// The units the keys taken lead to.
    units: Vec<(UnitPath, Key)>,
}

/// Searches the `file` at the byte `offset`, none for a position past its end.
pub(crate) fn here(file: ProjectFile, written: Written, offset: Option<usize>) -> Search {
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
    let units = written.units.into_iter();
    Search::Keys(InFile {
        format: written.format,
        offset,
        file,
        written: units
            .filter_map(|(unit, written)| match written.from {
                Whence::Recorded { .. } => Some(unit),
                Whence::Unrecorded => None,
            })
            .collect(),
    })
}

impl InFile {
    /// Goes on with the keys leading to the position, outermost first.
    pub(crate) fn located(self, keys: Vec<Key>) -> Search {
        let Self {
            format,
            file,
            written,
            ..
        } = self;
        let search = Values {
            format,
            file,
            written,
            keys: keys.into_iter(),
            units: Vec::new(),
        };
        search.go_on()
    }
}

impl InList {
    /// The address of the list.
    pub(crate) fn list(&self) -> UnitPath {
        UnitSite::from(self.list.clone()).into()
    }

    /// Goes on with what the file holds at the list; none where that cannot be read.
    pub(crate) fn held(self, held: Option<&HeldValue>) -> Search {
        let Self {
            list,
            index,
            key,
            mut search,
            ..
        } = self;
        let tables = if let Some(HeldValue::List(tables)) = held {
            tables.as_slice()
        } else {
            &[]
        };
        let table = tables.get(index).and_then(|table| {
            let mut tables = search.tables(&list);
            tables.find(|listed| listed.names(table)).cloned()
        });
        if let Some(table) = table {
            search.units.push((UnitSite::from(table).into(), key));
        }
        search.go_on()
    }
}

impl Values {
    fn go_on(mut self) -> Search {
        while let Some(key) = self.keys.next() {
            let unit = match (self.units.last().map(|(unit, _)| unit), &key.name) {
                (None, KeyName::Field(name)) => Keys::top(name).into(),
                (Some(UnitPath::Declared(UnitSite::Value(above))), KeyName::Field(name)) => {
                    above.child(name).into()
                }
                (Some(UnitPath::Declared(UnitSite::Value(above))), KeyName::Element(literal)) => {
                    above.element(literal)
                }
                (Some(UnitPath::Declared(UnitSite::Listed(table))), KeyName::Field(name)) => {
                    match table.field(name) {
                        Some(field) => UnitSite::from(field).into(),
                        None => break,
                    }
                }
                (Some(UnitPath::Declared(UnitSite::Value(list))), KeyName::Item(index)) => {
                    let list = ListSite::from(list.clone());
                    if self.tables(&list).next().is_none() {
                        continue;
                    }
                    return Search::List(InList {
                        format: self.format,
                        list,
                        index: *index,
                        key,
                        search: self,
                    });
                }
                (Some(UnitPath::Declared(UnitSite::Field(field))), KeyName::Item(index)) => {
                    let list = ListSite::from(field.clone());
                    if self.tables(&list).next().is_none() {
                        break;
                    }
                    return Search::List(InList {
                        format: self.format,
                        list,
                        index: *index,
                        key,
                        search: self,
                    });
                }
                (
                    None | Some(UnitPath::Declared(UnitSite::Listed(_))),
                    KeyName::Element(_) | KeyName::Item(_),
                )
                | (
                    Some(UnitPath::Declared(UnitSite::Field(_))),
                    KeyName::Field(_) | KeyName::Element(_),
                )
                | (
                    Some(UnitPath::Element { .. }),
                    KeyName::Field(_) | KeyName::Element(_) | KeyName::Item(_),
                ) => break,
            };
            self.units.push((unit, key));
        }
        Search::Found(self.found())
    }

    /// The tables of the list gens wrote, or wrote into.
    fn tables(&self, list: &ListSite) -> impl Iterator<Item = &Listed> {
        let written = self.written.iter();
        let tables = written.flat_map(|unit| {
            let table = unit.site().and_then(UnitSite::table);
            successors(table, |table| table.around())
        });
        tables.filter(move |table| table.list() == list)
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
    use alloc::borrow::ToOwned as _;
    use alloc::collections::BTreeMap;
    use alloc::string::ToString as _;

    use gens_outputs::{
        Acquired, DataFormat, Entry, Extent, Origin, Policy, Source, WrittenUnit, WrittenValues,
    };

    use super::*;

    fn field(name: &str) -> Key {
        Key {
            name: KeyName::Field(name.to_owned()),
            span: 0..name.len(),
        }
    }

    fn element(literal: &str) -> Key {
        Key {
            name: KeyName::Element(literal.to_owned()),
            span: 0..literal.len(),
        }
    }

    fn item(index: usize) -> Key {
        Key {
            name: KeyName::Item(index),
            span: 0..0,
        }
    }

    /// What is found under some `keys` of a file gens wrote `units` into, which holds tables of
    /// these `crates` at the list asked about.
    fn found(units: &[&str], keys: Vec<Key>, crates: &[&str]) -> Option<Here> {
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
            comments: BTreeMap::new(),
            made: BTreeSet::new(),
            registries: BTreeMap::new(),
            created: false,
        });
        let file = ProjectFile::parse("deny.toml").unwrap();
        let Search::Keys(position) = here(file, written, Some(0)) else {
            panic!("asks for no keys");
        };
        match position.located(keys) {
            Search::Found(found) => found,
            Search::Keys(_) => panic!("asks for keys again"),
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
        let listed = |list: &str, index| vec![field(list), item(index)];
        let inside =
            |list: &str, index, key: &str| [listed(list, index), vec![field(key)]].concat();
        let store = [inside("deny", 1, "wrappers"), vec![element("\"store\"")]].concat();
        for (keys, expected) in [
            (inside("deny", 0, "crate"), None),
            (listed("deny", 1), Some(r#"deny[crate="redb"]"#)),
            (store, Some(r#"deny[crate="redb"]"#)),
            (listed("skip", 0), Some("skip")),
            (inside("skip", 0, "name"), Some("skip")),
        ] {
            let found = unit(found(&units, keys.clone(), &["regex", "redb"]));
            assert_eq!(found.as_deref(), expected, "{keys:?}");
        }
    }

    #[test]
    fn a_position_in_a_table_is_in_the_field_gens_wrote_or_the_table() {
        let units = [
            r#"deny[crate="redb"]"#,
            r#"deny[crate="redb"].reason"#,
            r#"deny[crate="regex"].reason"#,
        ];
        let redb = Some(r#"deny[crate="redb"]"#);
        let reason = Some(r#"deny[crate="redb"].reason"#);
        for (index, key, expected) in [
            (0, "crate", redb),
            (0, "reason", reason),
            (0, "mine", redb),
            (1, "reason", Some(r#"deny[crate="regex"].reason"#)),
            (1, "crate", Some(r#"deny[crate="regex"]"#)),
            (1, "mine", None),
        ] {
            let keys = vec![field("deny"), item(index), field(key)];
            let found = unit(found(&units, keys, &["redb", "regex"]));
            assert_eq!(found.as_deref(), expected, "{index} {key}");
        }
        let nested = vec![field("deny"), item(0), field("reason"), field("deep")];
        assert_eq!(unit(found(&units, nested, &["redb"])).as_deref(), reason);
    }

    #[test]
    fn a_table_is_looked_for_in_its_own_list() {
        let units = [r#"deny[crate="redb"]"#, r#"skip[crate="redb"]"#];
        let keys = vec![field("skip"), item(0), field("crate")];
        let here = found(&units, keys, &["redb"]).unwrap();
        assert_eq!(here.address.to_string(), r#"deny.toml#skip[crate="redb"]"#);
        assert_eq!(here.span, None);
    }

    #[test]
    fn a_table_gens_wrote_into_holds_what_it_wrote_there() {
        let units = ["lints.ours", "lints.warn", "name"];
        let found = |keys: &[&str]| {
            let keys = keys.iter().map(|name| field(name));
            found(&units, keys.collect(), &[])
        };
        let table = found(&["lints"]).unwrap();
        assert_eq!(table.address.to_string(), "deny.toml#lints");
        let written: Vec<String> = table.written.iter().map(Address::to_string).collect();
        assert_eq!(written, ["deny.toml#lints.ours", "deny.toml#lints.warn"]);
        let value = found(&["lints", "ours"]).unwrap();
        assert_eq!(value.address.to_string(), "deny.toml#lints.ours");
        assert_eq!(value.written, std::slice::from_ref(&value.address));
        assert_eq!(value.span, Some(0..4));
        for elsewhere in [&["lints", "mine"][..], &["other"], &["other", "x"], &[]] {
            assert_eq!(found(elsewhere), None, "{elsewhere:?}");
        }
    }
}
