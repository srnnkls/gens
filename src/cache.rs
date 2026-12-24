//! gens's directory in the user's cache.

use std::path::PathBuf;

use crate::Result;

/// gens's directory in the user's cache.
pub(crate) fn dir() -> Result<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(dirs::cache_dir)
        .ok_or("no cache directory")?;
    Ok(cache.join("gens"))
}

/// The store every project shares: a read-only directory per commit of a registry, and one per
/// core library.
pub(crate) fn store() -> Result<PathBuf> {
    Ok(dir()?.join("sources"))
}
