//! Reads the values TOML, JSON and YAML files hold, plans what a sync writes into them, and
//! writes it.

#![forbid(unsafe_code)]
#![deny(clippy::wildcard_enum_match_arm)]
#![expect(
    clippy::disallowed_methods,
    reason = "adapter: reads and writes the files values are written into"
)]

mod convert;
mod error;
mod memory;
mod project;

pub use error::Error;
pub use memory::{InMemory, held};
pub use project::{Plan, Read};
