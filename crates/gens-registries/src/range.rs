//! The versions a registry may be taken at.

use alloc::borrow::ToOwned as _;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use semver::{Version, VersionReq};

/// A range of versions, read as Cargo reads one: a bare `0.3` allows every `0.3.x`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRange {
    text: String,
    allowed: VersionReq,
}

/// A text that names no range of versions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{text}` is not a version range, as in \"0.3\" or \">=0.2, <0.4\": {why}")]
pub struct NotARange {
    text: String,
    why: String,
}

impl VersionRange {
    /// The range as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether a tag is a version in the range, as `0.3.1` or `v0.3.1`.
    #[must_use]
    pub fn allows(&self, tag: &str) -> bool {
        tagged(tag).is_some_and(|version| self.allowed.matches(&version))
    }

    /// The versions that are in every one of several ranges.
    pub(crate) fn shared<'a>(ranges: impl IntoIterator<Item = &'a Self>) -> Self {
        let mut comparators = Vec::new();
        for comparator in ranges
            .into_iter()
            .flat_map(|range| &range.allowed.comparators)
        {
            if !comparators.contains(comparator) {
                comparators.push(comparator.clone());
            }
        }
        let allowed = VersionReq { comparators };
        Self {
            text: allowed.to_string(),
            allowed,
        }
    }
}

/// The version a tag names, as `0.3.1` or `v0.3.1`.
pub(crate) fn tagged(tag: &str) -> Option<Version> {
    tag.strip_prefix('v').unwrap_or(tag).parse().ok()
}

impl FromStr for VersionRange {
    type Err = NotARange;

    fn from_str(text: &str) -> Result<Self, NotARange> {
        match VersionReq::parse(text) {
            Ok(allowed) => Ok(Self {
                text: text.to_owned(),
                allowed,
            }),
            Err(why) => Err(NotARange {
                text: text.to_owned(),
                why: why.to_string(),
            }),
        }
    }
}

impl fmt::Display for VersionRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    #[test]
    fn a_range_allows_the_versions_cargo_allows() {
        let cases: [(&str, &[&str], &[&str]); 6] = [
            (
                "0.3",
                &["v0.3.0", "0.3.0", "v0.3.12"],
                &["v0.2.9", "v0.4.0", "v0.3.1-rc.1"],
            ),
            ("0", &["v0.9.0"], &["v1.0.0"]),
            ("1.2", &["v1.2.0", "v1.9.0"], &["v1.1.9", "v2.0.0"]),
            ("=0.3.1", &["v0.3.1"], &["v0.3.0", "v0.3.2"]),
            (">=0.2, <0.4", &["v0.2.0", "v0.3.9"], &["v0.1.9", "v0.4.0"]),
            (
                "0.3.0-rc.1",
                &["v0.3.0-rc.1", "v0.3.0", "v0.3.1"],
                &["v0.3.0-beta.1", "v0.3.1-rc.1"],
            ),
        ];
        for (text, allowed, refused) in cases {
            let range: VersionRange = text.parse().unwrap();
            for tag in allowed {
                assert!(range.allows(tag), "`{text}` allows {tag}");
            }
            for tag in refused {
                assert!(!range.allows(tag), "`{text}` refuses {tag}");
            }
        }
    }

    #[test]
    fn a_shared_range_allows_what_every_range_allows() {
        let shared = |texts: &[&str]| {
            let ranges: Vec<VersionRange> =
                texts.iter().map(|text| text.parse().unwrap()).collect();
            VersionRange::shared(&ranges)
        };
        let both = shared(&[">=0.2, <0.4", "0.3"]);
        assert_eq!(both.as_str(), ">=0.2, <0.4, ^0.3");
        assert!(both.allows("v0.3.9"));
        assert!(!both.allows("v0.2.9"));
        assert!(!both.allows("v0.4.0"));

        assert!(!shared(&["0.2", "0.3"]).allows("v0.3.0"));
        assert_eq!(shared(&["0.3", "*", "0.3"]).as_str(), "^0.3");
        assert_eq!(shared(&["*", "*"]).as_str(), "*");
        assert!(
            shared(&[">=0.3.0-rc.1", "0.3"])
                .as_str()
                .parse::<VersionRange>()
                .is_ok()
        );
    }

    #[test]
    fn only_a_whole_version_is_in_a_range() {
        let any: VersionRange = "*".parse().unwrap();
        assert!(any.allows("v0.3.0"));
        for tag in [
            "v0",
            "v0.3",
            "loqui-v0.3.0",
            "vv0.3.0",
            "V0.3.0",
            "main",
            "",
        ] {
            assert!(!any.allows(tag), "{tag}");
        }
    }

    #[test]
    fn a_text_that_is_no_range_is_refused_with_the_reason() {
        let refused = |text: &str| format!("{}", text.parse::<VersionRange>().unwrap_err());
        assert_eq!(
            refused(">=0.2 <0.4"),
            "`>=0.2 <0.4` is not a version range, as in \"0.3\" or \">=0.2, <0.4\": \
             expected comma after minor version number, found '<'"
        );
        for text in ["", "v0.3", "newest", "^0.1 || ^0.3"] {
            assert!(refused(text).starts_with(&format!("`{text}` is not a version range")));
        }
    }
}
