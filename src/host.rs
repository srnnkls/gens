//! Reads what `gens.host` holds: git's configuration and the clock.

use std::env;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use gens_nickel::generated;
use gens_project::{Date, GitSetting, Host};

use crate::Result;

/// Whether an evaluation may read the host: only `gens init`'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Init,
    Denied,
}

/// The text of `gens.host`.
pub(crate) fn serve(root: &Path, access: Access) -> Result<String> {
    let host = match access {
        Access::Denied => None,
        Access::Init => Some(read(root)?),
    };
    Ok(generated::host(host.as_ref())?)
}

fn read(root: &Path) -> Result<Host> {
    let today = Date::at(now()?);
    let setting = |setting: GitSetting| -> Result<Option<String>> {
        let printed = gens_git::setting(root, setting.key())?;
        Ok(printed.as_deref().and_then(GitSetting::value))
    };
    Ok(Host {
        user: setting(GitSetting::User)?,
        email: setting(GitSetting::Email)?,
        remote: setting(GitSetting::Remote)?,
        today,
    })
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
