//! The hashes that tell whether a file still holds what gens wrote.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use sha2::{Digest, Sha256};

/// The SHA-256 of a file's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextHash([u8; 32]);

/// The SHA-256 of a value in its canonical form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueHash([u8; 32]);

/// A text that is no SHA-256 in hex.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a SHA-256 hash, 64 hex digits")]
pub struct NotAHash(String);

impl TextHash {
    /// The hash of a text.
    #[must_use]
    pub fn of(text: &[u8]) -> Self {
        Self(Sha256::digest(text).into())
    }
}

impl From<[u8; 32]> for ValueHash {
    fn from(hash: [u8; 32]) -> Self {
        Self(hash)
    }
}

impl From<ValueHash> for [u8; 32] {
    fn from(hash: ValueHash) -> Self {
        hash.0
    }
}

impl FromStr for TextHash {
    type Err = NotAHash;

    fn from_str(text: &str) -> Result<Self, NotAHash> {
        read(text).map(Self)
    }
}

impl FromStr for ValueHash {
    type Err = NotAHash;

    fn from_str(text: &str) -> Result<Self, NotAHash> {
        read(text).map(Self)
    }
}

impl fmt::Display for TextHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write(self.0, f)
    }
}

impl fmt::Display for ValueHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write(self.0, f)
    }
}

fn read(text: &str) -> Result<[u8; 32], NotAHash> {
    let digit = |byte| u8::try_from(char::from(byte).to_digit(16)?).ok();
    let (pairs, odd) = text.as_bytes().as_chunks::<2>();
    let bytes = pairs
        .iter()
        .map(|&[high, low]| Some(digit(high)? << 4 | digit(low)?))
        .collect::<Option<Vec<u8>>>()
        .filter(|_| odd.is_empty());
    bytes
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| NotAHash(text.to_owned()))
}

fn write(hash: [u8; 32], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    hash.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::ToString as _;

    use super::*;

    #[test]
    fn a_hash_reads_back_from_its_hex_digits() {
        let hash = TextHash::of(b"abc");
        let hex = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(hash.to_string(), hex);
        assert_eq!(hex.parse(), Ok(hash));
        assert_eq!(hex.to_uppercase().parse(), Ok(hash));
        for text in [
            "",
            "ba78",
            &format!("{hex}0"),
            &format!("{hex}00"),
            &hex.replace('b', "g"),
        ] {
            assert!(text.parse::<TextHash>().is_err(), "{text}");
        }
        assert!("é".repeat(32).parse::<TextHash>().is_err());
    }
}
