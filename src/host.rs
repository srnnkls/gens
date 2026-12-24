//! `gens.host`: what `gens init` reads of the host for values marked `gens.Init`.

use std::env;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use gens_nickel::data;

use crate::Result;

/// The package serving `gens.host`.
pub(crate) const HOST: &str = "host";

/// Whether an evaluation may read the host: only `gens init`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Init,
    Denied,
}

/// The text of `gens.host`.
pub(crate) fn serve(root: &Path, access: Access) -> Result<String> {
    let text = match access {
        Access::Denied => "let unread = std.fail_with \"gens.host is read by gens init only, \
                           through a value marked gens.Init\" in { git = unread, date = unread }"
            .to_owned(),
        Access::Init => {
            let (year, month, day) = civil(now()?);
            format!(
                "{{ git = {{ user = {}, email = {}, remote = {} }}, date = {{ today = \"{year:04}-{month:02}-{day:02}\", year = \"{year:04}\" }} }}",
                git(root, "user.name")?,
                git(root, "user.email")?,
                git(root, "remote.origin.url")?,
            )
        }
    };
    Ok(text)
}

/// A git setting for the project as Nickel: its value, or a failure naming it and how to set it.
fn git(root: &Path, key: &str) -> Result<String> {
    let output = Command::new("git")
        .args(["config", "--get", key])
        .current_dir(root)
        .output()?;
    let value = without_userinfo(String::from_utf8(output.stdout)?.trim());
    if output.status.success() && !value.is_empty() {
        Ok(data::print(&value)?)
    } else {
        let remedy = match key {
            "remote.origin.url" => "git remote add origin <url>".to_owned(),
            _ => format!("git config {key} <value>"),
        };
        let reason = format!("git has no {key}; add it with `{remedy}`");
        Ok(format!("std.fail_with {}", data::print(&reason)?))
    }
}

/// A URL without the user and password before its host, which may hold a token.
fn without_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority = rest.split('/').next().unwrap_or_default();
    match authority.rsplit_once('@') {
        Some((_, host)) => format!("{scheme}://{host}{}", &rest[authority.len()..]),
        None => url.to_owned(),
    }
}

/// Seconds since the Unix epoch: `SOURCE_DATE_EPOCH`, as reproducible builds set it, or now.
fn now() -> Result<u64> {
    match env::var("SOURCE_DATE_EPOCH") {
        Ok(epoch) => Ok(epoch
            .parse()
            .map_err(|_| format!("SOURCE_DATE_EPOCH `{epoch}` is no number of seconds"))?),
        Err(_) => Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()),
    }
}

/// The UTC date of a time in seconds since the Unix epoch, by the proleptic Gregorian calendar.
fn civil(seconds: u64) -> (i64, i64, i64) {
    let days = i64::try_from(seconds / 86_400).unwrap_or(i64::MAX / 2) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::{civil, without_userinfo};

    #[test]
    fn urls_lose_their_credentials() {
        assert_eq!(
            without_userinfo("https://bot:ghp_x@github.com/srnnkls/gens.git"),
            "https://github.com/srnnkls/gens.git"
        );
        assert_eq!(
            without_userinfo("git@github.com:srnnkls/gens.git"),
            "git@github.com:srnnkls/gens.git"
        );
        assert_eq!(without_userinfo("ssh://git@host/a/b"), "ssh://host/a/b");
    }

    #[test]
    fn dates_turn_at_midnight_utc() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(1_735_689_599), (2024, 12, 31));
        assert_eq!(civil(1_735_689_600), (2025, 1, 1));
        assert_eq!(civil(1_709_164_800), (2024, 2, 29));
        assert_eq!(civil(4_107_542_400), (2100, 3, 1));
    }
}
