//! What a project's `gens.ncl` holds, what gens writes into it, and what `gens init` asks.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

extern crate alloc;
#[cfg(test)]
extern crate std;

/// The file a project declares its registries, its packages and its values in.
pub const DECLARATION: &str = "gens.ncl";

mod captured;
mod declaration;
mod ending;
mod entry;
#[cfg(test)]
mod fixture;
mod host;
mod kept;
mod lookups;
mod nickel;
mod path;
mod question;
mod setting;
mod term;

pub use captured::{Captured, Failure, Filled, FromHost, Giver, LeftOut, Unfillable, settable};
pub use declaration::{
    Cleared, Draft, ImportName, InitError, Misplaced, Named, NotImportable, SetTwice, TopLevel,
    merged,
};
pub use ending::{Ending, Recorded};
pub use entry::{Entry, NoRegistry, Requested};
pub use host::{Date, GitSetting, HOST, Host};
pub use kept::{Held, Kept, keep};
pub use lookups::{FILES, Found, GLOB, LeadsOut, LookupNames, PATHS, Pattern, file_inside};
pub use nickel::{field_name, string, tag_name};
pub use path::{FieldPath, MalformedPath};
pub use question::{
    Asking, Checking, Choosing, Confirming, Data, Form, Opening, Prompt, Question, Step, Typing,
    Variant, Variants, Wanted,
};
pub use setting::{Given, Setting};
pub use term::{Overlaps, Settings, Term};
