//! Where a unit lies in its file.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::str::FromStr;

use crate::json;
use crate::record::UnitKey;
use crate::syntax::{self, Step};
use crate::value::HeldValue;

/// The keys leading from a file's root to a value, at least one: where a declared value or its
/// container lies. Written as TOML writes them, quoted where not bare, as in `a."b.c"`, and
/// ordered by that text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys(Vec<String>);

/// A unit's address in its file, ordered by its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitPath {
    /// A unit an output declares.
    Declared(UnitSite),
    /// The element of the list at its keys that `literal`, canonical JSON, writes, as `a.b[="x"]`.
    Element {
        /// The list.
        list: Keys,
        /// The element.
        literal: String,
    },
}

/// Where a unit is declared: a value at its keys, as `a.b`, or in a keyed list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitSite {
    /// The value at its keys.
    Value(Keys),
    /// A table of a keyed list, with nothing but the field telling it apart.
    Listed(Listed),
    /// Any other field of such a table.
    Field(ListedField),
}

/// The table of a list whose field `by` holds `id`, as `a.b[name="x"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    list: Keys,
    by: String,
    id: Id,
}

/// A field of a table of a keyed list but the one telling it apart, as `a.b[name="x"].c`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedField {
    table: Listed,
    name: String,
}

/// What tells a table of a keyed list from the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Id {
    Text(String),
    Integer(i64),
    Boolean(bool),
}

/// Text that addresses no unit gens declares.
#[derive(Debug, thiserror::Error)]
#[error(
    "{0}: a value's address is written `a.b`, a list element's `a.b[=\"x\"]`, a table's in \
     a keyed list `a.b[name=\"x\"]`, a value's in that table `a.b[name=\"x\"].c`"
)]
pub struct MalformedUnit(String);

impl Keys {
    /// The top-level key.
    #[must_use]
    pub fn top(key: &str) -> Self {
        Self(vec![key.to_owned()])
    }

    /// `key` inside the value at these keys.
    #[must_use]
    pub fn child(&self, key: &str) -> Self {
        Self(self.0.iter().cloned().chain([key.to_owned()]).collect())
    }

    /// The keys of the table holding the value, unless that is the file's root.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let (_, parent) = self.0.split_last()?;
        (!parent.is_empty()).then(|| Self(parent.to_vec()))
    }

    /// The element `literal` writes of the list at these keys.
    #[must_use]
    pub fn element(&self, literal: &str) -> UnitPath {
        UnitPath::Element {
            list: self.clone(),
            literal: literal.to_owned(),
        }
    }

    /// The table declared under `name` in the list here, whose own field `by` may be left out.
    ///
    /// # Errors
    ///
    /// Fails for a table whose field holds another name.
    pub fn listed(
        &self,
        by: &str,
        name: &str,
        table: &BTreeMap<String, HeldValue>,
    ) -> Result<Listed, Misnamed> {
        table
            .get(by)
            .map_or_else(|| Some(Id::Text(name.to_owned())), Id::held)
            .filter(|id| id.to_string() == name)
            .map(|id| Listed {
                list: self.clone(),
                by: by.to_owned(),
                id,
            })
            .ok_or_else(|| Misnamed {
                by: by.to_owned(),
                name: name.to_owned(),
            })
    }

    /// The keys leading on from `outer`, as text; none where these do not lie below it.
    #[must_use]
    pub fn below(&self, outer: &Self) -> String {
        joined(self.0.strip_prefix(outer.0.as_slice()).unwrap_or_default())
    }

    /// The keys, outermost first.
    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    /// Whether `other` leads to the same value or to one inside it.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        other.0.starts_with(&self.0)
    }

    /// Whether two values are the same or one lies inside the other.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.covers(other) || other.covers(self)
    }

    /// The Nickel path these keys write below a record.
    #[must_use]
    pub fn nickel(&self) -> String {
        let bare = |key: &str| {
            !key.is_empty()
                && key
                    .chars()
                    .all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '-')
        };
        let names: Vec<String> = self
            .0
            .iter()
            .map(|key| match key {
                key if bare(key) => key.clone(),
                key => json::quoted(key),
            })
            .collect();
        names.join(".")
    }
}

fn joined(keys: &[String]) -> String {
    let keys: Vec<String> = keys.iter().map(|key| syntax::key(key)).collect();
    keys.join(".")
}

impl Id {
    fn held(value: &HeldValue) -> Option<Self> {
        match value {
            HeldValue::Text(text) => Some(Self::Text(text.clone())),
            HeldValue::Integer(number) => Some(Self::Integer(*number)),
            HeldValue::Boolean(boolean) => Some(Self::Boolean(*boolean)),
            HeldValue::Null
            | HeldValue::LongInteger(_)
            | HeldValue::Float(_)
            | HeldValue::Date(_)
            | HeldValue::List(_)
            | HeldValue::Table(_) => None,
        }
    }
}

impl From<&Id> for HeldValue {
    fn from(id: &Id) -> Self {
        match id {
            Id::Text(text) => Self::Text(text.clone()),
            Id::Integer(number) => Self::Integer(*number),
            Id::Boolean(boolean) => Self::Boolean(*boolean),
        }
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Integer(number) => write!(f, "{number}"),
            Self::Boolean(boolean) => write!(f, "{boolean}"),
        }
    }
}

impl Listed {
    /// What tells the table from the others, as `[name="x"]`.
    #[must_use]
    pub fn selector(&self) -> String {
        syntax::selector(&self.by, &self.id)
    }

    /// Whether a value a file holds in the list is this table.
    #[must_use]
    pub fn names(&self, held: &HeldValue) -> bool {
        let HeldValue::Table(table) = held else {
            return false;
        };
        let id = table.get(&self.by).and_then(Id::held);
        id.is_some_and(|id| id == self.id)
    }

    /// The field telling the table from the others.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.by
    }

    /// What that field holds.
    #[must_use]
    pub fn id(&self) -> HeldValue {
        (&self.id).into()
    }

    /// The table with nothing but that field.
    #[must_use]
    pub fn identity(&self) -> HeldValue {
        HeldValue::Table([(self.by.clone(), self.id())].into())
    }

    /// The table's field `name`, none for the one telling it apart.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<ListedField> {
        (name != self.by).then(|| ListedField {
            table: self.clone(),
            name: name.to_owned(),
        })
    }
}

impl ListedField {
    /// The table.
    #[must_use]
    pub fn table(&self) -> &Listed {
        &self.table
    }

    /// The field's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The field in its list, as `[name="x"].c`.
    #[must_use]
    pub fn selector(&self) -> String {
        format!("{}.{}", self.table.selector(), syntax::key(&self.name))
    }
}

impl UnitSite {
    /// The keys of the value, or of the list holding the table.
    #[must_use]
    pub fn keys(&self) -> &Keys {
        match self {
            Self::Value(keys)
            | Self::Listed(Listed { list: keys, .. })
            | Self::Field(ListedField {
                table: Listed { list: keys, .. },
                ..
            }) => keys,
        }
    }

    /// The table of a keyed list the unit is or lies in.
    #[must_use]
    pub fn table(&self) -> Option<&Listed> {
        match self {
            Self::Value(_) => None,
            Self::Listed(table) | Self::Field(ListedField { table, .. }) => Some(table),
        }
    }

    /// The keys the unit is declared at in Nickel, where a keyed list is a record.
    #[must_use]
    pub fn declared_at(&self) -> Keys {
        match self {
            Self::Value(keys) => keys.clone(),
            Self::Listed(listed) => listed.list.child(&listed.id.to_string()),
            Self::Field(ListedField { table, name }) => {
                table.list.child(&table.id.to_string()).child(name)
            }
        }
    }

    /// What a package declares here to have the file hold `held`: a table of a keyed list goes
    /// without the field telling it apart.
    #[must_use]
    pub fn declares(&self, mut held: HeldValue) -> HeldValue {
        if let (Self::Listed(listed), HeldValue::Table(table)) = (self, &mut held) {
            table.remove(&listed.by);
        }
        held
    }

    /// Whether two outputs cannot declare both: equal, nested, in one table of a keyed list, or
    /// keying one list by two fields.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        match (self.table(), other.table()) {
            (Some(one), Some(other)) if one.list == other.list => {
                one.by != other.by || one.id == other.id
            }
            (Some(_) | None, Some(_) | None) => self.keys().overlaps(other.keys()),
        }
    }
}

impl UnitPath {
    /// The keys of the unit's value or, for an element or a table, of its list.
    #[must_use]
    pub fn keys(&self) -> &Keys {
        match self {
            Self::Declared(site) => site.keys(),
            Self::Element { list, .. } => list,
        }
    }

    /// The unit an output declares, none for an element of a list.
    #[must_use]
    pub fn site(&self) -> Option<&UnitSite> {
        match self {
            Self::Declared(site) => Some(site),
            Self::Element { .. } => None,
        }
    }

    /// Whether `other` is this unit or lies inside it.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        match self {
            Self::Declared(UnitSite::Value(keys)) => keys.covers(other.keys()),
            Self::Declared(UnitSite::Listed(table)) => {
                other.site().and_then(UnitSite::table) == Some(table)
            }
            Self::Declared(UnitSite::Field(_)) | Self::Element { .. } => self == other,
        }
    }

    /// Whether a record of this unit holds all there is of `other`: one of a table holds nothing
    /// of its fields.
    pub(crate) fn replaces(&self, other: &Self) -> bool {
        match self {
            Self::Declared(UnitSite::Value(_)) => self.covers(other),
            Self::Declared(UnitSite::Listed(_) | UnitSite::Field(_)) | Self::Element { .. } => {
                self == other
            }
        }
    }

    fn of(mut steps: Vec<Step>) -> Option<Self> {
        if let [.., Step::Table { .. }, Step::Key(_)] = steps.as_slice()
            && let Some(Step::Key(name)) = steps.pop()
        {
            let table = Self::of(steps)?;
            return Some(UnitSite::from(table.site()?.table()?.field(&name)?).into());
        }
        let picked = steps.pop_if(|step| !matches!(step, Step::Key(_)));
        let keys = steps.into_iter().map(|step| match step {
            Step::Key(key) => Some(key),
            Step::Table { .. } | Step::Element(_) => None,
        });
        let list = Keys(keys.collect::<Option<_>>()?);
        Some(match picked {
            Some(Step::Table { by, id }) => UnitSite::from(Listed { list, by, id }).into(),
            Some(Step::Element(literal)) => Self::Element { list, literal },
            Some(Step::Key(_)) | None => list.into(),
        })
    }
}

impl From<Keys> for UnitSite {
    fn from(keys: Keys) -> Self {
        Self::Value(keys)
    }
}

impl From<Listed> for UnitSite {
    fn from(listed: Listed) -> Self {
        Self::Listed(listed)
    }
}

impl From<ListedField> for UnitSite {
    fn from(field: ListedField) -> Self {
        Self::Field(field)
    }
}

impl From<UnitSite> for UnitPath {
    fn from(site: UnitSite) -> Self {
        Self::Declared(site)
    }
}

impl From<Keys> for UnitPath {
    fn from(keys: Keys) -> Self {
        UnitSite::from(keys).into()
    }
}

impl TryFrom<&UnitKey> for UnitPath {
    type Error = MalformedUnit;

    fn try_from(key: &UnitKey) -> Result<Self, MalformedUnit> {
        Self::of(key.steps().to_vec()).ok_or_else(|| MalformedUnit(key.to_string()))
    }
}

impl From<&UnitPath> for UnitKey {
    fn from(unit: &UnitPath) -> Self {
        let Keys(keys) = unit.keys();
        let table = |table: &Listed| Step::Table {
            by: table.by.clone(),
            id: table.id.clone(),
        };
        let picked = match unit {
            UnitPath::Declared(UnitSite::Value(_)) => vec![],
            UnitPath::Declared(UnitSite::Listed(listed)) => vec![table(listed)],
            UnitPath::Declared(UnitSite::Field(field)) => {
                vec![table(&field.table), Step::Key(field.name.clone())]
            }
            UnitPath::Element { literal, .. } => vec![Step::Element(literal.clone())],
        };
        let keys = keys.iter().cloned().map(Step::Key);
        keys.chain(picked).collect::<Vec<_>>().into()
    }
}

impl FromStr for UnitPath {
    type Err = MalformedUnit;

    /// Reads a unit's address, its keys written in any form TOML allows.
    fn from_str(text: &str) -> Result<Self, MalformedUnit> {
        syntax::steps(text)
            .and_then(Self::of)
            .ok_or_else(|| MalformedUnit(text.to_owned()))
    }
}

impl TryFrom<String> for UnitPath {
    type Error = MalformedUnit;

    fn try_from(text: String) -> Result<Self, MalformedUnit> {
        text.parse()
    }
}

impl TryFrom<String> for Keys {
    type Error = MalformedUnit;

    fn try_from(text: String) -> Result<Self, MalformedUnit> {
        match text.parse()? {
            UnitPath::Declared(UnitSite::Value(keys)) => Ok(keys),
            UnitPath::Declared(UnitSite::Listed(_) | UnitSite::Field(_))
            | UnitPath::Element { .. } => Err(MalformedUnit(text)),
        }
    }
}

impl PartialOrd for Keys {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Keys {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

impl PartialOrd for UnitSite {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for UnitSite {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

impl PartialOrd for UnitPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for UnitPath {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

impl fmt::Display for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&joined(&self.0))
    }
}

impl fmt::Display for UnitSite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(keys) => write!(f, "{keys}"),
            Self::Listed(listed) => write!(f, "{}{}", listed.list, listed.selector()),
            Self::Field(field) => write!(f, "{}{}", field.table.list, field.selector()),
        }
    }
}

impl fmt::Display for UnitPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declared(site) => write!(f, "{site}"),
            Self::Element { list, literal } => write!(f, "{list}[={literal}]"),
        }
    }
}

/// A table declared under one key of a keyed list whose own field holds another.
#[derive(Debug, thiserror::Error)]
#[error(
    "the table is declared as {name:?}, but its own field {by} holds another; leave the field out"
)]
pub struct Misnamed {
    by: String,
    name: String,
}

/// How a declared table or list is owned: each member, or each element, on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Container {
    /// A table, owned member by member.
    Members,
    /// A list, owned element by element.
    Set,
    /// A list of tables, each told from the others by the named field.
    Keyed(String),
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use std::error::Error;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn keys(names: &[&str]) -> Keys {
        Keys(names.iter().map(|&name| name.to_owned()).collect())
    }

    #[test]
    fn an_address_reads_back_as_written_whatever_its_keys_hold() -> TestResult {
        let list = keys(&["lint", "per-file-ignores"]);
        for (key, text) in [
            ("plain", "lint.per-file-ignores.plain"),
            ("test_*.py", r#"lint.per-file-ignores."test_*.py""#),
            ("tests/[ab].py", r#"lint.per-file-ignores."tests/[ab].py""#),
            (r#"[="x"]"#, r#"lint.per-file-ignores.'[="x"]'"#),
            (r"back\slash", r"lint.per-file-ignores.'back\slash'"),
            ("", r#"lint.per-file-ignores."""#),
        ] {
            let value = UnitPath::from(list.child(key));
            let element = list.child(key).element(r#""a.b]""#);
            assert_eq!(value.to_string(), text);
            assert_eq!(text.parse::<UnitPath>()?, value);
            assert_eq!(element.to_string().parse::<UnitPath>()?, element);
            assert_eq!(UnitKey::from(&value).as_str(), text);
            assert_eq!(UnitPath::try_from(&UnitKey::from(&element))?, element);
        }
        Ok(())
    }

    #[test]
    fn an_address_quoted_another_way_is_the_same() -> TestResult {
        let unit = UnitPath::from(keys(&["a", r#"b"c"#]));
        assert_eq!(r#"a."b\"c""#.parse::<UnitPath>()?, unit);
        assert_eq!(r#""a".'b"c'"#.parse::<UnitPath>()?, unit);
        for (text, written) in [
            ("a['id'=0x1F]", "a[id=31]"),
            ("a[id=+1_000]", "a[id=1000]"),
            ("a[id='''it's''']", r#"a[id="it's"]"#),
            (r#"a[id="""say "hi""""]"#, r#"a[id='say "hi"']"#),
        ] {
            assert_eq!(text.parse::<UnitPath>()?.to_string(), written);
        }
        Ok(())
    }

    #[test]
    fn text_addressing_no_unit_is_refused() {
        for text in [
            "",
            "a.",
            "a..b",
            "a b",
            "a[]",
            "a[0]",
            "a[id=x]",
            "a[id=1.5]",
            "a[id=9223372036854775808]",
            r#"a[id="x"].id"#,
            r#"a[id="x"].b.c"#,
            r#"a[id="x"].b[="y"]"#,
            r#"a[id="x"].b[id="y"]"#,
            r#"[="x"]"#,
            r#"a[= "x"]"#,
            r#"'a'[="x"]"#,
            r#""""a""""#,
            r#""\q""#,
            r#""a"#,
        ] {
            assert!(text.parse::<UnitPath>().is_err(), "{text}");
        }
        assert!(Keys::try_from(r#"a[="x"]"#.to_owned()).is_err());
        assert!(Keys::try_from(r#"a[id="x"]"#.to_owned()).is_err());
    }

    fn site(text: &str) -> Result<UnitSite, Box<dyn Error>> {
        match text.parse()? {
            UnitPath::Declared(site) => Ok(site),
            UnitPath::Element { .. } => Err(text.into()),
        }
    }

    #[test]
    fn a_field_of_a_table_reads_back_as_written() -> TestResult {
        for (text, declared_at) in [
            (r#"bans.deny[crate="redb"].reason"#, "bans.deny.redb.reason"),
            (r#"a[id="x"]."b.c""#, r#"a.x."b.c""#),
            ("ports[port=8080].host", "ports.8080.host"),
        ] {
            let field = site(text)?;
            assert!(matches!(field, UnitSite::Field(_)), "{text}");
            assert_eq!(field.to_string(), text);
            assert_eq!(field.declared_at().to_string(), declared_at);
            let field = UnitPath::from(field);
            assert_eq!(UnitKey::from(&field).as_str(), text);
            assert_eq!(UnitPath::try_from(&UnitKey::from(&field))?, field);
        }
        Ok(())
    }

    #[test]
    fn a_table_covers_its_fields_and_replaces_none() -> TestResult {
        let table: UnitPath = r#"deny[crate="redb"]"#.parse()?;
        for (other, covered) in [
            (r#"deny[crate="redb"]"#, true),
            (r#"deny[crate="redb"].reason"#, true),
            (r#"deny[crate="regex"].reason"#, false),
            ("deny", false),
        ] {
            let other: UnitPath = other.parse()?;
            assert_eq!(table.covers(&other), covered, "{other}");
            assert_eq!(table.replaces(&other), table == other, "{other}");
        }
        let list = UnitPath::from(keys(&["deny"]));
        assert!(list.covers(&table) && list.replaces(&table));
        Ok(())
    }

    #[test]
    fn a_table_of_a_keyed_list_reads_back_as_written() -> TestResult {
        for text in [
            r#"bans.deny[crate="redb"]"#,
            r#"a."b.c"["the id"="x]"]"#,
            r#"a[id='say "hi"']"#,
            "ports[port=8080]",
            "flags[on=true]",
        ] {
            let table = site(text)?;
            assert!(matches!(table, UnitSite::Listed(_)), "{text}");
            assert_eq!(table.to_string(), text);
            let table = UnitPath::from(table);
            assert_eq!(UnitKey::from(&table).as_str(), text);
            assert_eq!(UnitPath::try_from(&UnitKey::from(&table))?, table);
        }
        Ok(())
    }

    #[test]
    fn a_table_is_identified_by_its_key_unless_its_own_field_disagrees() -> TestResult {
        let list = keys(&["deny"]);
        let table = UnitSite::from(list.listed("crate", "redb", &BTreeMap::new())?);
        assert_eq!(table.to_string(), r#"deny[crate="redb"]"#);

        let numbered = BTreeMap::from([("port".to_owned(), HeldValue::Integer(8080))]);
        let table = UnitSite::from(list.listed("port", "8080", &numbered)?);
        assert_eq!(table.to_string(), "deny[port=8080]");
        assert_eq!(table.declared_at(), list.child("8080"));

        for held in [
            HeldValue::Text("regex".to_owned()),
            HeldValue::List(Vec::new()),
        ] {
            let other = BTreeMap::from([("crate".to_owned(), held)]);
            assert!(list.listed("crate", "redb", &other).is_err());
        }
        Ok(())
    }

    #[test]
    fn tables_of_one_list_overlap_when_the_same_or_keyed_by_other_fields() -> TestResult {
        let redb = site(r#"bans.deny[crate="redb"]"#)?;
        for (other, overlaps) in [
            (r#"bans.deny[crate="redb"]"#, true),
            (r#"bans.deny[crate="redb"].reason"#, true),
            (r#"bans.deny[crate="regex"]"#, false),
            (r#"bans.deny[crate="regex"].reason"#, false),
            (r#"bans.deny[name="regex"]"#, true),
            (r#"bans.skip[crate="redb"]"#, false),
            ("bans", true),
            ("bans.deny", true),
            ("bans.deny.redb", true),
            ("bans.skip", false),
        ] {
            assert_eq!(redb.overlaps(&site(other)?), overlaps, "{other}");
            assert_eq!(site(other)?.overlaps(&redb), overlaps, "{other}");
        }
        Ok(())
    }

    #[test]
    fn values_overlap_when_equal_or_nested() {
        let lints = keys(&["lints"]);
        assert!(lints.overlaps(&lints));
        assert!(lints.child("workspace").overlaps(&lints));
        assert!(lints.overlaps(&lints.child("workspace")));
        assert!(!lints.overlaps(&keys(&["lints_extra"])));
        assert!(!keys(&["workspace", "lints"]).overlaps(&lints));
    }

    #[test]
    fn a_list_covers_its_elements_and_an_element_only_itself() {
        let members = keys(&["members"]);
        let element = members.element(r#""a""#);
        assert_eq!(element.keys(), &members);
        assert!(UnitPath::from(members.clone()).covers(&element));
        assert!(element.covers(&element));
        assert!(!element.covers(&members.clone().into()));
        assert!(!element.covers(&members.element(r#""b""#)));
    }

    #[test]
    fn a_nickel_path_quotes_only_keys_that_are_not_bare() {
        assert_eq!(
            keys(&["pedantic", "priority", r#"say "hi""#]).nickel(),
            r#"pedantic.priority."say \"hi\"""#
        );
    }

    #[test]
    fn addresses_order_by_their_text() {
        let mut ordered = [keys(&["a", "b"]), keys(&["a-b"]), keys(&["a", "b c"])];
        ordered.sort();
        assert_eq!(
            ordered.map(|keys| keys.to_string()),
            ["a-b", r#"a."b c""#, "a.b"]
        );
    }
}
