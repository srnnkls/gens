//! The files gens writes for itself, `gens.lock` and `.gens/state.ncl`: Nickel records of plain
//! data, written by a serde serializer and read back through Nickel's deserializer. A unit variant
//! is written as an enum tag, a variant with data as a record of one field.

use std::fmt::{self, Write as _};
use std::fs;
use std::path::Path;

use nickel_lang_core::identifier::Ident;
use nickel_lang_core::pretty::{enum_tag_quoted, ident_quoted};
use serde::de::DeserializeOwned;
use serde::ser::{
    Impossible, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant,
    SerializeTuple, SerializeTupleStruct, SerializeTupleVariant,
};
use serde::{Serialize, Serializer};

use crate::Result;

/// A data file's contents, or nothing when the file does not exist.
pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    nickel_lang_core::deserialize::from_path(path)
        .map(Some)
        .map_err(|error| format!("{}: {error:?}", path.display()).into())
}

/// Writes a data file under a comment header, leaving a file that already holds the same text
/// untouched.
pub(crate) fn write<T: Serialize>(path: &Path, header: &str, data: &T) -> Result<()> {
    let mut text = String::new();
    for line in header.lines() {
        writeln!(text, "# {line}")?;
    }
    text.push_str(&print(data)?);
    text.push('\n');
    if fs::read_to_string(path).ok().as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, text)?;
    Ok(())
}

/// Data as Nickel source.
pub(crate) fn print<T: Serialize>(data: &T) -> Printed<String> {
    let mut printer = Printer::default();
    data.serialize(&mut printer)?;
    Ok(printer.out)
}

/// What printing a value gives.
type Printed<T = ()> = std::result::Result<T, Unprintable>;

/// A value with no Nickel form, such as bytes or a record key that is not a string.
#[derive(Debug)]
pub(crate) struct Unprintable(String);

impl fmt::Display for Unprintable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unprintable {}

impl serde::ser::Error for Unprintable {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

/// Nickel source, one field or element per line.
#[derive(Default)]
struct Printer {
    out: String,
    depth: usize,
}

impl Printer {
    fn text(&mut self, text: &str) {
        self.out.push('"');
        for character in text.chars() {
            match character {
                '\\' => self.out.push_str("\\\\"),
                '"' => self.out.push_str("\\\""),
                '\n' => self.out.push_str("\\n"),
                '\r' => self.out.push_str("\\r"),
                '\t' => self.out.push_str("\\t"),
                '%' => self.out.push_str("\\%"),
                character => self.out.push(character),
            }
        }
        self.out.push('"');
    }

    fn line(&mut self) {
        self.out.push('\n');
        self.out.push_str(&"  ".repeat(self.depth));
    }

    fn open(&mut self, open: char, close: char, variant: Option<&str>) -> Compound<'_> {
        if let Some(variant) = variant {
            self.out.push('{');
            self.depth += 1;
            self.line();
            write!(self.out, "{} = ", ident_quoted(Ident::new(variant))).ok();
        }
        self.out.push(open);
        self.depth += 1;
        Compound {
            printer: self,
            close,
            variant: variant.is_some(),
            empty: true,
        }
    }
}

/// A record or array being printed, inside a record of one field for a variant with data.
struct Compound<'a> {
    printer: &'a mut Printer,
    close: char,
    variant: bool,
    empty: bool,
}

impl Compound<'_> {
    fn element<T: Serialize + ?Sized>(&mut self, value: &T) -> Printed {
        self.empty = false;
        self.printer.line();
        value.serialize(&mut *self.printer)?;
        self.printer.out.push(',');
        Ok(())
    }

    fn field<T: Serialize + ?Sized>(&mut self, name: &str, value: &T) -> Printed {
        self.empty = false;
        self.printer.line();
        write!(self.printer.out, "{} = ", ident_quoted(Ident::new(name))).ok();
        value.serialize(&mut *self.printer)?;
        self.printer.out.push(',');
        Ok(())
    }

    fn close(self) {
        let printer = self.printer;
        printer.depth -= 1;
        if !self.empty {
            printer.line();
        }
        printer.out.push(self.close);
        if self.variant {
            printer.out.push(',');
            printer.depth -= 1;
            printer.line();
            printer.out.push('}');
        }
    }
}

impl<'a> Serializer for &'a mut Printer {
    type Ok = ();
    type Error = Unprintable;
    type SerializeSeq = Compound<'a>;
    type SerializeTuple = Compound<'a>;
    type SerializeTupleStruct = Compound<'a>;
    type SerializeTupleVariant = Compound<'a>;
    type SerializeMap = Compound<'a>;
    type SerializeStruct = Compound<'a>;
    type SerializeStructVariant = Compound<'a>;

    fn serialize_bool(self, value: bool) -> Printed {
        write!(self.out, "{value}").ok();
        Ok(())
    }

    fn serialize_i64(self, value: i64) -> Printed {
        write!(self.out, "{value}").ok();
        Ok(())
    }

    fn serialize_u64(self, value: u64) -> Printed {
        write!(self.out, "{value}").ok();
        Ok(())
    }

    fn serialize_f64(self, value: f64) -> Printed {
        if !value.is_finite() {
            return Err(Unprintable(format!("{value} has no Nickel form")));
        }
        write!(self.out, "{value}").ok();
        Ok(())
    }

    fn serialize_i8(self, value: i8) -> Printed {
        self.serialize_i64(value.into())
    }

    fn serialize_i16(self, value: i16) -> Printed {
        self.serialize_i64(value.into())
    }

    fn serialize_i32(self, value: i32) -> Printed {
        self.serialize_i64(value.into())
    }

    fn serialize_u8(self, value: u8) -> Printed {
        self.serialize_u64(value.into())
    }

    fn serialize_u16(self, value: u16) -> Printed {
        self.serialize_u64(value.into())
    }

    fn serialize_u32(self, value: u32) -> Printed {
        self.serialize_u64(value.into())
    }

    fn serialize_f32(self, value: f32) -> Printed {
        self.serialize_f64(value.into())
    }

    fn serialize_char(self, value: char) -> Printed {
        self.text(value.encode_utf8(&mut [0; 4]));
        Ok(())
    }

    fn serialize_str(self, value: &str) -> Printed {
        self.text(value);
        Ok(())
    }

    fn serialize_bytes(self, _: &[u8]) -> Printed {
        Err(Unprintable("bytes have no Nickel form".to_owned()))
    }

    fn serialize_none(self) -> Printed {
        self.serialize_unit()
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Printed {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Printed {
        self.out.push_str("null");
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Printed {
        self.serialize_unit()
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, variant: &'static str) -> Printed {
        write!(self.out, "'{}", enum_tag_quoted(Ident::new(variant))).ok();
        Ok(())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Printed {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Printed {
        write!(self.out, "{{ {} = ", ident_quoted(Ident::new(variant))).ok();
        value.serialize(&mut *self)?;
        self.out.push_str(" }");
        Ok(())
    }

    fn serialize_seq(self, _: Option<usize>) -> Printed<Compound<'a>> {
        Ok(self.open('[', ']', None))
    }

    fn serialize_tuple(self, _: usize) -> Printed<Compound<'a>> {
        Ok(self.open('[', ']', None))
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Printed<Compound<'a>> {
        Ok(self.open('[', ']', None))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Printed<Compound<'a>> {
        Ok(self.open('[', ']', Some(variant)))
    }

    fn serialize_map(self, _: Option<usize>) -> Printed<Compound<'a>> {
        Ok(self.open('{', '}', None))
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Printed<Compound<'a>> {
        Ok(self.open('{', '}', None))
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Printed<Compound<'a>> {
        Ok(self.open('{', '}', Some(variant)))
    }
}

impl SerializeSeq for Compound<'_> {
    type Ok = ();
    type Error = Unprintable;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Printed {
        self.element(value)
    }

    fn end(self) -> Printed {
        self.close();
        Ok(())
    }
}

impl SerializeTuple for Compound<'_> {
    type Ok = ();
    type Error = Unprintable;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Printed {
        self.element(value)
    }

    fn end(self) -> Printed {
        self.close();
        Ok(())
    }
}

impl SerializeTupleStruct for Compound<'_> {
    type Ok = ();
    type Error = Unprintable;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Printed {
        self.element(value)
    }

    fn end(self) -> Printed {
        self.close();
        Ok(())
    }
}

impl SerializeTupleVariant for Compound<'_> {
    type Ok = ();
    type Error = Unprintable;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Printed {
        self.element(value)
    }

    fn end(self) -> Printed {
        self.close();
        Ok(())
    }
}

impl SerializeMap for Compound<'_> {
    type Ok = ();
    type Error = Unprintable;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Printed {
        let name = key.serialize(KeyName)?;
        self.empty = false;
        self.printer.line();
        write!(self.printer.out, "{} = ", ident_quoted(Ident::new(&name))).ok();
        Ok(())
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Printed {
        value.serialize(&mut *self.printer)?;
        self.printer.out.push(',');
        Ok(())
    }

    fn end(self) -> Printed {
        self.close();
        Ok(())
    }
}

impl SerializeStruct for Compound<'_> {
    type Ok = ();
    type Error = Unprintable;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, name: &'static str, value: &T) -> Printed {
        self.field(name, value)
    }

    fn end(self) -> Printed {
        self.close();
        Ok(())
    }
}

impl SerializeStructVariant for Compound<'_> {
    type Ok = ();
    type Error = Unprintable;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, name: &'static str, value: &T) -> Printed {
        self.field(name, value)
    }

    fn end(self) -> Printed {
        self.close();
        Ok(())
    }
}

/// A record key: only a string has a Nickel field name.
struct KeyName;

macro_rules! no_key {
    ($($method:ident($($arg:ty),*)),* $(,)?) => {
        $(fn $method(self, $(_: $arg),*) -> Printed<String> {
            Err(Unprintable("a record key is a string".to_owned()))
        })*
    };
}

impl Serializer for KeyName {
    type Ok = String;
    type Error = Unprintable;
    type SerializeSeq = Impossible<String, Unprintable>;
    type SerializeTuple = Impossible<String, Unprintable>;
    type SerializeTupleStruct = Impossible<String, Unprintable>;
    type SerializeTupleVariant = Impossible<String, Unprintable>;
    type SerializeMap = Impossible<String, Unprintable>;
    type SerializeStruct = Impossible<String, Unprintable>;
    type SerializeStructVariant = Impossible<String, Unprintable>;

    fn serialize_str(self, value: &str) -> Printed<String> {
        Ok(value.to_owned())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Printed<String> {
        value.serialize(self)
    }

    no_key!(
        serialize_bool(bool),
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_f32(f32),
        serialize_f64(f64),
        serialize_char(char),
        serialize_bytes(&[u8]),
        serialize_none(),
        serialize_unit(),
        serialize_unit_struct(&'static str),
        serialize_unit_variant(&'static str, u32, &'static str),
    );

    fn serialize_some<T: Serialize + ?Sized>(self, _: &T) -> Printed<String> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Printed<String> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_seq(self, _: Option<usize>) -> Printed<Self::SerializeSeq> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_tuple(self, _: usize) -> Printed<Self::SerializeTuple> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Printed<Self::SerializeTupleStruct> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Printed<Self::SerializeTupleVariant> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_map(self, _: Option<usize>) -> Printed<Self::SerializeMap> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Printed<Self::SerializeStruct> {
        Err(Unprintable("a record key is a string".to_owned()))
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Printed<Self::SerializeStructVariant> {
        Err(Unprintable("a record key is a string".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::error::Error;

    use serde::Deserialize;

    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Kind {
        Members,
        Owned(String),
        Pair(u8, u8),
        Span { from: u32, to: u32 },
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Data {
        version: u32,
        ratio: f64,
        text: String,
        none: Option<String>,
        kinds: Vec<Kind>,
        files: BTreeMap<String, BTreeMap<String, String>>,
        empty: Vec<u8>,
    }

    #[test]
    fn data_reads_back_as_written() -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("data.ncl");
        let data = Data {
            version: 1,
            ratio: 1.5,
            text: "a \"quoted\" %{x} \\ line\nbreak\ttab".to_owned(),
            none: None,
            kinds: vec![
                Kind::Members,
                Kind::Owned("ab12".to_owned()),
                Kind::Pair(1, 2),
                Kind::Span { from: 3, to: 4 },
            ],
            files: BTreeMap::from([(
                "Cargo.toml".to_owned(),
                BTreeMap::from([("lints.clippy.todo".to_owned(), "rust/lints".to_owned())]),
            )]),
            empty: Vec::new(),
        };
        write(&path, "Written by gens.", &data)?;
        assert_eq!(read::<Data>(&path)?, Some(data));
        Ok(())
    }

    #[test]
    fn a_missing_file_reads_as_nothing() -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        assert_eq!(read::<Data>(&dir.path().join("data.ncl"))?, None);
        Ok(())
    }
}
