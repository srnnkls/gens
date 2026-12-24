//! How `.gens/state.ncl` holds the record of a file's values, in the scheme `meros-1`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use gens_outputs::{NotAKey, Policy, Record, UnitKey, ValueHash};
use serde::de::{self, DeserializeOwned, Deserializer, Visitor};
use serde::{Deserialize, Serialize};

/// The record of a file's values, empty where it is stored in another scheme.
#[derive(Default, Serialize)]
pub(crate) struct Stored {
    scheme: Scheme,
    entries: BTreeMap<Key, Entry>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    containers: BTreeSet<Key>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    comments: BTreeMap<Key, Vec<Comment>>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
enum Scheme {
    #[default]
    #[serde(rename = "meros-1")]
    Meros1,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
struct Key(UnitKey);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Entry {
    Owned(Hash),
    Seeded(Hash),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
struct Hash(ValueHash);

#[derive(Serialize, Deserialize)]
struct Comment {
    within: Vec<Within>,
    slot: Slot,
    text: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Within {
    Key(String),
    Index(usize),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(into = "&str", try_from = "String")]
enum Slot {
    Above,
    Trailing,
}

impl Scheme {
    fn missing() -> Self {
        Self::Unknown
    }
}

impl Stored {
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<'de> Deserialize<'de> for Stored {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Stored {
            #[serde(default = "Scheme::missing")]
            scheme: Scheme,
            entries: Option<serde_json::Value>,
            containers: Option<serde_json::Value>,
            comments: Option<serde_json::Value>,
        }

        fn parsed<T: DeserializeOwned, E: de::Error>(value: serde_json::Value) -> Result<T, E> {
            serde_json::from_value(value).map_err(E::custom)
        }

        let stored = Stored::deserialize(deserializer)?;
        match stored.scheme {
            Scheme::Meros1 => {
                let entries = stored.entries;
                let entries = entries.ok_or_else(|| de::Error::missing_field("entries"))?;
                let (containers, comments) = (stored.containers, stored.comments);
                Ok(Self {
                    scheme: Scheme::Meros1,
                    entries: parsed(entries)?,
                    containers: containers.map(parsed).transpose()?.unwrap_or_default(),
                    comments: comments.map(parsed).transpose()?.unwrap_or_default(),
                })
            }
            Scheme::Unknown => Ok(Self::default()),
        }
    }
}

impl From<Stored> for Record {
    fn from(stored: Stored) -> Self {
        let keyed = |(Key(key), entry): (Key, Entry)| (key, entry.into());
        let comments = stored.comments.into_iter().map(|(Key(key), comments)| {
            let comments = comments.into_iter().map(Into::into);
            (key, comments.collect())
        });
        Self {
            entries: stored.entries.into_iter().map(keyed).collect(),
            made: stored.containers.into_iter().map(|Key(key)| key).collect(),
            comments: comments.collect(),
        }
    }
}

impl From<Record> for Stored {
    fn from(record: Record) -> Self {
        let keyed = |(key, entry): (UnitKey, gens_outputs::Entry)| (Key(key), entry.into());
        let comments = record.comments.into_iter().map(|(key, comments)| {
            let comments = comments.into_iter().map(Into::into);
            (Key(key), comments.collect())
        });
        Self {
            scheme: Scheme::Meros1,
            entries: record.entries.into_iter().map(keyed).collect(),
            containers: record.made.into_iter().map(Key).collect(),
            comments: comments.collect(),
        }
    }
}

impl From<Key> for String {
    fn from(Key(key): Key) -> Self {
        key.to_string()
    }
}

impl TryFrom<String> for Key {
    type Error = NotAKey;

    fn try_from(text: String) -> Result<Self, NotAKey> {
        text.parse().map(Self)
    }
}

impl From<Hash> for String {
    fn from(Hash(hash): Hash) -> Self {
        hash.to_string()
    }
}

impl TryFrom<String> for Hash {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, &'static str> {
        text.parse()
            .map(Self)
            .map_err(|_| "hash is not 64 hex digits")
    }
}

impl From<Entry> for gens_outputs::Entry {
    fn from(entry: Entry) -> Self {
        let (Hash(hash), policy) = match entry {
            Entry::Owned(hash) => (hash, Policy::Enforce),
            Entry::Seeded(hash) => (hash, Policy::Seed),
        };
        Self { hash, policy }
    }
}

impl From<gens_outputs::Entry> for Entry {
    fn from(entry: gens_outputs::Entry) -> Self {
        let hash = Hash(entry.hash);
        match entry.policy {
            Policy::Enforce => Self::Owned(hash),
            Policy::Seed => Self::Seeded(hash),
        }
    }
}

impl From<Comment> for gens_outputs::Comment {
    fn from(comment: Comment) -> Self {
        let within = comment.within.into_iter().map(|step| match step {
            Within::Key(name) => gens_outputs::Within::Key(name),
            Within::Index(index) => gens_outputs::Within::Index(index),
        });
        Self {
            within: within.collect(),
            slot: match comment.slot {
                Slot::Above => gens_outputs::Slot::Above,
                Slot::Trailing => gens_outputs::Slot::Trailing,
            },
            text: comment.text,
        }
    }
}

impl From<gens_outputs::Comment> for Comment {
    fn from(comment: gens_outputs::Comment) -> Self {
        let within = comment.within.into_iter().map(|step| match step {
            gens_outputs::Within::Key(name) => Within::Key(name),
            gens_outputs::Within::Index(index) => Within::Index(index),
        });
        Self {
            within: within.collect(),
            slot: match comment.slot {
                gens_outputs::Slot::Above => Slot::Above,
                gens_outputs::Slot::Trailing => Slot::Trailing,
            },
            text: comment.text,
        }
    }
}

impl From<Slot> for &'static str {
    fn from(slot: Slot) -> Self {
        match slot {
            Slot::Above => "above",
            Slot::Trailing => "trailing",
        }
    }
}

impl TryFrom<String> for Slot {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        match name.as_str() {
            "above" => Ok(Self::Above),
            "trailing" => Ok(Self::Trailing),
            _ => Err(format!(
                "no comment slot `{name}`; one of `above`, `trailing`"
            )),
        }
    }
}

impl<'de> Deserialize<'de> for Within {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Step;

        impl Visitor<'_> for Step {
            type Value = Within;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a member name or an element index")
            }

            fn visit_str<E: de::Error>(self, name: &str) -> Result<Within, E> {
                Ok(Within::Key(name.to_owned()))
            }

            fn visit_u64<E: de::Error>(self, index: u64) -> Result<Within, E> {
                usize::try_from(index).map(Within::Index).map_err(E::custom)
            }

            /// Nickel hands every number over as a float.
            fn visit_f64<E: de::Error>(self, index: f64) -> Result<Within, E> {
                index
                    .to_string()
                    .parse()
                    .map(Within::Index)
                    .map_err(|_| E::custom(format!("no element index: {index}")))
            }
        }

        deserializer.deserialize_any(Step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn read(stored: &str) -> serde_json::Result<Record> {
        let stored: Stored = serde_json::from_str(&stored.replace("HASH", HASH))?;
        Ok(stored.into())
    }

    #[test]
    fn a_record_is_written_as_it_was_read() -> serde_json::Result<()> {
        let bare =
            r#"{"scheme":"meros-1","entries":{"a":{"owned":"HASH"},"b.c":{"seeded":"HASH"}}"#;
        let more = concat!(
            r#","containers":["b","l"],"comments":{"a":[{"within":[],"slot":"above","text":"x"}],"#,
            r#""b.c":[{"within":["d",2],"slot":"trailing","text":"y"}]}"#
        );
        for stored in [format!("{bare}}}"), format!("{bare}{more}}}")] {
            let record = read(&stored)?;
            assert_eq!(record.entries.len(), 2);
            let written = serde_json::to_string(&Stored::from(record))?;
            assert_eq!(written, stored.replace("HASH", HASH));
        }
        Ok(())
    }

    #[test]
    fn a_record_in_another_scheme_is_empty() -> serde_json::Result<()> {
        for stored in [
            r#"{"entries":{"a":{"owned":"HASH"}}}"#,
            r#"{"scheme":"meros-2","entries":{"a":{"owned":"HASH"}},"containers":["b"]}"#,
            r#"{"scheme":"meros-2","entries":1,"comments":"x"}"#,
        ] {
            assert_eq!(read(stored)?, Record::default(), "{stored}");
        }
        Ok(())
    }

    #[test]
    fn a_damaged_record_is_refused() {
        let entries = r#"{"scheme":"meros-1","entries":{}"#;
        let comment = |within: &str, slot: &str| {
            let comment = format!(r#"{{"within":[{within}],"slot":"{slot}","text":"x"}}"#);
            format!(r#"{entries},"comments":{{"a":[{comment}]}}}}"#)
        };
        for (stored, why) in [
            (
                r#"{"scheme":null,"entries":{}}"#.to_owned(),
                "expected value",
            ),
            (
                r#"{"scheme":"meros-1"}"#.to_owned(),
                "missing field `entries`",
            ),
            (
                r#"{"scheme":"meros-1","entries":{"a":{"owned":"ba78"}}}"#.to_owned(),
                "hash is not 64 hex digits",
            ),
            (
                r#"{"scheme":"meros-1","entries":{"a . b":{"owned":"HASH"}}}"#.to_owned(),
                "`a . b` is not a canonical unit key",
            ),
            (
                format!(r#"{entries},"containers":["a..b"]}}"#),
                "`a..b` is not a canonical unit key",
            ),
            (
                comment("", "below"),
                "no comment slot `below`; one of `above`, `trailing`",
            ),
            (comment("1.5", "above"), "no element index: 1.5"),
            (
                comment("true", "above"),
                "invalid type: boolean `true`, expected a member name or an element index",
            ),
        ] {
            let refused = read(&stored).unwrap_err().to_string();
            assert!(refused.starts_with(why), "{stored}: {refused}");
        }
    }

    #[test]
    fn an_index_may_be_stored_as_a_float() -> serde_json::Result<()> {
        let stored = |index: &str| {
            read(&format!(
                r#"{{"scheme":"meros-1","entries":{{}},"comments":{{"a":[{{"within":[{index}],"slot":"above","text":"x"}}]}}}}"#
            ))
        };
        assert_eq!(stored("2.0")?, stored("2")?);
        assert_ne!(stored("2.0")?, stored("3")?);
        Ok(())
    }
}
