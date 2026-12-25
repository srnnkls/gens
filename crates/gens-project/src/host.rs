//! `gens.host`: what `gens init` reads of the host for values marked `gens.Init`.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use core::fmt;

/// The package serving `gens.host`.
pub const HOST: &str = "host";

/// What `gens.host` holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    /// Git's user name, if it has one.
    pub user: Option<String>,
    /// Git's user email, if it has one.
    pub email: Option<String>,
    /// The URL of the project's `origin`, if it has one.
    pub remote: Option<String>,
    /// The date.
    pub today: Date,
}

/// A git setting `gens.host` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitSetting {
    /// The user's name.
    User,
    /// The user's email.
    Email,
    /// The URL of `origin`.
    Remote,
}

impl GitSetting {
    /// Its key in git's configuration.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::User => "user.name",
            Self::Email => "user.email",
            Self::Remote => "remote.origin.url",
        }
    }

    /// The command that sets it.
    #[must_use]
    pub const fn remedy(self) -> &'static str {
        match self {
            Self::User => "git config user.name <value>",
            Self::Email => "git config user.email <value>",
            Self::Remote => "git remote add origin <url>",
        }
    }

    /// Its value from what git prints, none where that is empty. A URL loses the user and
    /// password before its host, which may hold a token.
    #[must_use]
    pub fn value(printed: &str) -> Option<String> {
        let value = without_userinfo(printed.trim());
        (!value.is_empty()).then_some(value)
    }
}

fn without_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let slash = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at_checked(slash).unwrap_or((rest, ""));
    match authority.rsplit_once('@') {
        Some((_, host)) => format!("{scheme}://{host}{path}"),
        None => url.to_owned(),
    }
}

/// A day of the proleptic Gregorian calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    /// The year.
    pub year: u64,
    month: u64,
    day: u64,
}

impl Date {
    /// The UTC date of a time in seconds since the Unix epoch.
    #[must_use]
    pub fn at(seconds: u64) -> Self {
        const SECONDS_A_DAY: u64 = 86_400;
        const DAYS_IN_400_YEARS: u64 = 146_097;
        let days = seconds / SECONDS_A_DAY;
        let cycles = days / DAYS_IN_400_YEARS;
        let mut year = cycles.saturating_mul(400).saturating_add(1970);
        let mut left = days % DAYS_IN_400_YEARS;
        while let Some(rest) = left.checked_sub(if is_leap(year) { 366 } else { 365 }) {
            left = rest;
            year = year.saturating_add(1);
        }
        let february = if is_leap(year) { 29 } else { 28 };
        let mut month = 1_u64;
        for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
            let Some(rest) = left.checked_sub(length) else {
                break;
            };
            left = rest;
            month = month.saturating_add(1);
        }
        Self {
            year,
            month,
            day: left.saturating_add(1),
        }
    }
}

fn is_leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { year, month, day } = self;
        write!(f, "{year:04}-{month:02}-{day:02}")
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;

    #[test]
    fn urls_lose_their_credentials() {
        for (printed, value) in [
            (
                "https://bot:ghp_x@github.com/srnnkls/gens.git\n",
                "https://github.com/srnnkls/gens.git",
            ),
            (
                "git@github.com:srnnkls/gens.git\n",
                "git@github.com:srnnkls/gens.git",
            ),
            ("ssh://git@host/a/b\n", "ssh://host/a/b"),
            ("https://bot@host\n", "https://host"),
            ("https://host/@a/b\n", "https://host/@a/b"),
        ] {
            assert_eq!(GitSetting::value(printed).as_deref(), Some(value));
        }
        assert_eq!(GitSetting::value("\n"), None);
    }

    #[test]
    fn dates_turn_at_midnight_utc() {
        for (seconds, date) in [
            (0, "1970-01-01"),
            (1_735_689_599, "2024-12-31"),
            (1_735_689_600, "2025-01-01"),
            (1_709_164_800, "2024-02-29"),
            (4_107_542_400, "2100-03-01"),
            (12_622_780_800, "2370-01-01"),
        ] {
            assert_eq!(Date::at(seconds).to_string(), date);
        }
    }
}
