//! Nickel evaluation over `nickel-lang-core`: files load as values, records and merges are built
//! as values rather than source text, and field metadata stays readable.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use codespan_reporting::diagnostic::{self, Diagnostic, LabelStyle};
use codespan_reporting::term::termcolor::NoColor;
use gens_editor::{Finding, Label as Labelled, Raised, Report, Role, Severity, SourceFile};
use gens_outputs::{Definition, HeldValue, Keys};
use gens_project::FieldPath;
use gens_registries::FilePath;
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::{FieldDef, FieldPathElem, Record};
use nickel_lang_core::ast::{Ast, AstAlloc, Node};
use nickel_lang_core::cache::{CacheHub, InputFormat, SourcePath};
use nickel_lang_core::closurize::Closurize;
use nickel_lang_core::error::{Error as NickelError, IntoDiagnostics, NullReporter};
use nickel_lang_core::eval::cache::CacheImpl;
use nickel_lang_core::eval::value::{Container, NickelValue};
use nickel_lang_core::eval::{Environment, VirtualMachine, VmContext};
use nickel_lang_core::files::{FileId, Files};
use nickel_lang_core::identifier::{Ident, LocIdent};
use nickel_lang_core::label::{Label, MergeLabel};
use nickel_lang_core::package::PackageMap;
use nickel_lang_core::position::{PosIdx, PosTable, RawSpan, TermPos};
use nickel_lang_core::term::record::{Field, FieldMetadata, RecordData};
use nickel_lang_core::term::{BinaryOp, MergePriority, Term};

use crate::error::{Error, Result};
use crate::units;

/// The file `import <package>` loads.
pub const INDEX: &str = "main.ncl";

/// The tag `gens.Keyed` puts on a record.
const KEYED: &str = "Keyed";

/// Nickel, with the files it read and the packages it knows.
pub struct Nickel {
    context: VmContext<CacheHub, CacheImpl>,
}

impl Default for Nickel {
    fn default() -> Self {
        Self {
            context: VmContext::new(CacheHub::new(), std::io::sink(), NullReporter {}),
        }
    }
}

impl Nickel {
    /// Makes `import <name>` load `<dir>/main.ncl`: from the files gens loads, the directory
    /// `top_level` gives the name; from a package's `main.ncl`, the one `packages` gives the
    /// package's directory and the name.
    pub fn packages(
        &mut self,
        top_level: BTreeMap<String, PathBuf>,
        packages: BTreeMap<(PathBuf, String), PathBuf>,
    ) {
        self.context
            .import_resolver
            .sources
            .set_package_map(PackageMap {
                top_level: top_level
                    .into_iter()
                    .map(|(name, dir)| (Ident::new(name), dir))
                    .collect(),
                packages: packages
                    .into_iter()
                    .map(|((parent, name), dir)| ((parent, Ident::new(name)), dir))
                    .collect(),
            });
    }

    /// Reads a Nickel file's syntax tree without resolving its imports.
    pub(crate) fn parse<T>(&mut self, path: &Path, read: impl FnOnce(&Ast<'_>) -> T) -> Result<T> {
        let file = self.add(path)?;
        let alloc = AstAlloc::new();
        let ast = self
            .context
            .import_resolver
            .sources
            .parse_nickel(&alloc, file)
            .map_err(|errors| self.report(errors.into()))?;
        Ok(read(&ast))
    }

    /// Reads the syntax tree of Nickel source text, reported as the file at `path`.
    pub(crate) fn parse_text<T>(
        &mut self,
        path: &Path,
        text: String,
        read: impl FnOnce(&Ast<'_>) -> T,
    ) -> Result<T> {
        let sources = &mut self.context.import_resolver.sources;
        let file = sources.add_string(SourcePath::Path(path.to_owned(), InputFormat::Nickel), text);
        let alloc = AstAlloc::new();
        let ast = sources
            .parse_nickel(&alloc, file)
            .map_err(|errors| self.report(errors.into()))?;
        Ok(read(&ast))
    }

    /// Reads the syntax tree of the file at `path`, from its unsaved text where an editor holds it.
    pub(crate) fn parse_held<T>(
        &mut self,
        path: &Path,
        unsaved: Option<&String>,
        read: impl FnOnce(&Ast<'_>) -> T,
    ) -> Result<T> {
        match unsaved {
            Some(text) => self.parse_text(path, text.clone(), read),
            None => self.parse(path, read),
        }
    }

    /// What a field is defined as in its source: `read` gets the field definition's value from the
    /// parsed file that defines it, and the file's text. Nothing for a field written by no file.
    pub(crate) fn definition<T>(
        &mut self,
        name: TermPos,
        read: impl FnOnce(&Ast<'_>, &str) -> T,
    ) -> Result<Option<T>> {
        self.source_of(name, |ast, name, text| {
            defined(ast, name).map(|value| read(value, text))
        })
    }

    /// What a field and the values below it are defined as in the record writing the field at
    /// `name`, `outputs = {}` and `outputs."a.toml" = {}` both.
    pub(crate) fn parts<T>(
        &mut self,
        name: TermPos,
        read: impl FnOnce(&[Part<'_>], &str) -> T,
    ) -> Result<Option<T>> {
        self.source_of(name, |ast, name, text| {
            parts(ast, name).map(|parts| read(&parts, text))
        })
    }

    /// Reads the parsed file a position lies in, with the file's text.
    fn source_of<T>(
        &mut self,
        name: TermPos,
        read: impl FnOnce(&Ast<'_>, RawSpan, &str) -> Option<T>,
    ) -> Result<Option<T>> {
        let (TermPos::Original(span) | TermPos::Inherited(span)) = name else {
            return Ok(None);
        };
        let alloc = AstAlloc::new();
        let sources = &self.context.import_resolver.sources;
        let ast = sources
            .parse_nickel(&alloc, span.src_id)
            .map_err(|errors| self.report(errors.into()))?;
        let text = sources.files().source(span.src_id);
        Ok(read(&ast, span, text))
    }

    /// A file parsed in the format its extension names, Nickel when it names none.
    pub(crate) fn load(&mut self, path: &Path) -> Result<NickelValue> {
        let file = self.add(path)?;
        self.context
            .prepare_eval(file)
            .map_err(|error| self.report(error))
    }

    /// The value of Nickel source text, unevaluated, reported as the file at `path`.
    pub(crate) fn load_text(&mut self, path: &Path, text: String) -> Result<NickelValue> {
        let sources = &mut self.context.import_resolver.sources;
        let file = sources.add_string(SourcePath::Path(path.to_owned(), InputFormat::Nickel), text);
        self.context
            .prepare_eval(file)
            .map_err(|error| self.report(error))
    }

    /// A package's `main.ncl`, which imports by name the packages the package map gives the
    /// package's directory.
    pub(crate) fn load_package(&mut self, dir: &Path) -> Result<NickelValue> {
        let file = self.add(&dir.join(INDEX))?;
        self.context
            .import_resolver
            .sources
            .packages
            .insert(file, dir.to_owned());
        self.context
            .prepare_eval(file)
            .map_err(|error| self.report(error))
    }

    /// Stands in source for a file, in the format its extension names, Nickel when it names none;
    /// read wherever the file is imported or loaded.
    pub fn source(&mut self, path: &Path, text: String) {
        let format = InputFormat::from_path(path).unwrap_or_default();
        self.context
            .import_resolver
            .sources
            .add_string(SourcePath::Path(path.to_owned(), format), text);
    }

    fn add(&mut self, path: &Path) -> Result<FileId> {
        let format = InputFormat::from_path(path).unwrap_or_default();
        let file = self
            .context
            .import_resolver
            .sources
            .get_or_add_file(path, format)
            .map_err(|why| Error::Unread {
                file: path.to_owned(),
                why,
            })?;
        Ok(file.inner())
    }

    /// A record of the given fields.
    pub(crate) fn record<'a>(
        &mut self,
        fields: impl IntoIterator<Item = (&'a str, NickelValue)>,
    ) -> NickelValue {
        let fields: Vec<_> = fields
            .into_iter()
            .map(|(name, value)| (LocIdent::from(Ident::new(name)), self.closurized(value)))
            .collect();
        NickelValue::record_posless(RecordData::with_field_values(fields))
    }

    /// A record that, merged with another, leaves the named fields of that one out of exports.
    pub(crate) fn hiding<'a>(names: impl IntoIterator<Item = &'a str>) -> NickelValue {
        let hidden = |name| {
            let metadata = FieldMetadata {
                not_exported: true,
                ..FieldMetadata::default()
            };
            (LocIdent::from(Ident::new(name)), Field::from(metadata))
        };
        NickelValue::record_posless(RecordData {
            fields: names.into_iter().map(hidden).collect(),
            ..RecordData::default()
        })
    }

    /// A function applied to its arguments.
    pub(crate) fn apply(
        &mut self,
        function: NickelValue,
        arguments: impl IntoIterator<Item = NickelValue>,
    ) -> NickelValue {
        arguments.into_iter().fold(function, |applied, argument| {
            let applied = self.closurized(applied);
            let argument = self.closurized(argument);
            NickelValue::term(Term::app(applied, argument), PosIdx::NONE)
        })
    }

    /// `left & right`.
    pub(crate) fn merge(&mut self, left: NickelValue, right: NickelValue) -> NickelValue {
        let label = MergeLabel::from(Label::default());
        let left = self.closurized(left);
        let right = self.closurized(right);
        NickelValue::term(Term::op2(BinaryOp::Merge(label), left, right), PosIdx::NONE)
    }

    /// Evaluates to the outermost constructor; a record's fields stay unevaluated.
    pub(crate) fn shallow(&mut self, value: NickelValue) -> Result<NickelValue> {
        let evaluated = VirtualMachine::new(&mut self.context).eval(value);
        evaluated.map_err(|error| self.report(error.into()))
    }

    /// Evaluates as `shallow` does, a keyed list to its record of tables, given with its field.
    pub(crate) fn opened(&mut self, value: NickelValue) -> Result<(Option<String>, NickelValue)> {
        let value = self.shallow(value)?;
        let list = value
            .as_enum_variant()
            .filter(|list| list.tag.label() == KEYED);
        let Some(list) = list.and_then(|list| list.arg.clone()) else {
            return Ok((None, value));
        };
        let list = self.shallow(list)?;
        let (Some(by), Some(tables)) = (field(&list, "by"), field(&list, "tables")) else {
            return Ok((None, value));
        };
        let by = self.shallow(by)?;
        let by = by.as_string().map(|by| by.as_str().to_owned());
        Ok((by, self.shallow(tables)?))
    }

    /// The keyed list of a record of tables, as `gens.Keyed` marks it.
    pub(crate) fn list(&mut self, by: &str, tables: NickelValue) -> NickelValue {
        let list = self.record([("by", NickelValue::string_posless(by)), ("tables", tables)]);
        NickelValue::enum_variant_posless(Ident::new(KEYED), Some(list))
    }

    /// Evaluates completely, leaving out fields marked `not_exported`.
    pub(crate) fn deep(&mut self, value: NickelValue) -> Result<NickelValue> {
        let evaluated = VirtualMachine::new(&mut self.context).eval_full_for_export(value);
        evaluated.map_err(|error| self.report(error.into()))
    }

    /// Refuses a value nested deeper than any file, as one that holds itself is; `at` is its path.
    /// `deep` never returns from one.
    pub(crate) fn bounded(&mut self, value: NickelValue, at: &FieldPath) -> Result<()> {
        within_depth(at)?;
        let Ok(value) = self.shallow(value) else {
            return Ok(());
        };
        let below: Vec<(String, NickelValue)> = if let Some(array) = value.as_array() {
            array
                .into_opt()
                .into_iter()
                .flat_map(|array| array.iter_with_pending_contracts(PosIdx::NONE))
                .enumerate()
                .map(|(index, element)| (index.to_string(), element))
                .collect()
        } else if let Some(variant) = value.as_enum_variant() {
            let argument = variant.arg.clone();
            argument
                .map(|argument| (variant.tag.label().to_owned(), argument))
                .into_iter()
                .collect()
        } else {
            fields(&value)
                .filter(|(_, field)| !is_hidden(field))
                .filter_map(|(name, field)| {
                    Some((name.to_owned(), field.value_with_pending_contracts()?))
                })
                .collect()
        };
        below
            .into_iter()
            .try_for_each(|(name, value)| self.bounded(value, &at.child(&name)))
    }

    /// Where the evaluated values came from, for the comments beside them in data files.
    pub(crate) fn sources(&self) -> Sources<'_> {
        Sources {
            files: self.context.import_resolver.sources.files(),
            table: &self.context.pos_table,
        }
    }

    fn closurized(&mut self, value: NickelValue) -> NickelValue {
        value.closurize(&mut self.context.cache, Environment::new())
    }

    pub(crate) fn text(&self, file: FileId) -> &str {
        self.context.import_resolver.sources.files().source(file)
    }

    /// The file a span lies in.
    pub(crate) fn file(&self, at: RawSpan) -> &Path {
        let files = self.context.import_resolver.sources.files();
        Path::new(files.name(at.src_id))
    }

    /// The number of the line a span starts on.
    pub(crate) fn line(&self, at: RawSpan) -> usize {
        self.text(at.src_id)[..at.start.to_usize()]
            .matches('\n')
            .count()
            + 1
    }

    /// Whether a file Nickel loaded imports the one at `path`, in any format.
    pub(crate) fn imports(&self, path: &Path) -> bool {
        let hub = &self.context.import_resolver;
        let same = |name: &Path| {
            name == path
                || fs::canonicalize(name)
                    .is_ok_and(|name| fs::canonicalize(path).is_ok_and(|path| name == path))
        };
        hub.import_data
            .rev_imports
            .keys()
            .any(|&imported| same(Path::new(hub.sources.files().name(imported))))
    }

    /// An error gens raises about a value Nickel read, at where the value is written.
    pub(crate) fn refusal(&self, message: String, at: RawSpan) -> Report {
        self.refusals(message.clone(), [(message, at)])
    }

    /// One error about several values, `text` as a whole, with a message at each.
    pub(crate) fn refusals(
        &self,
        text: String,
        refused: impl IntoIterator<Item = (String, RawSpan)>,
    ) -> Report {
        let files = self.context.import_resolver.sources.files();
        let findings = refused
            .into_iter()
            .map(|(message, at)| {
                let label =
                    diagnostic::Label::primary(at.src_id, at.start.to_usize()..at.end.to_usize());
                Finding {
                    severity: Severity::Error,
                    message,
                    notes: Vec::new(),
                    labels: labelled(files, label).into_iter().collect(),
                }
            })
            .collect();
        Report {
            text,
            raised: Raised::Evaluating,
            findings,
        }
    }

    /// Renders an error with the sources it points into, without the leading `error: ` gens
    /// prints before every error.
    fn report(&self, error: NickelError) -> Error {
        let raised = match error {
            NickelError::ParseErrors(_)
            | NickelError::TypecheckError(_)
            | NickelError::ImportError(_) => Raised::Loading,
            _ => Raised::Evaluating,
        };
        let mut files = self.context.import_resolver.sources.files().clone();
        let diagnostics = error.into_diagnostics(&mut files);
        let mut text = NoColor::new(Vec::new());
        let config = codespan_reporting::term::Config::default();
        for diagnostic in &diagnostics {
            if let Err(error) = codespan_reporting::term::emit_to_write_style(
                &mut text, &config, &files, diagnostic,
            ) {
                return error.into();
            }
        }
        let text = String::from_utf8_lossy(&text.into_inner()).into_owned();
        let text = text
            .strip_prefix("error: ")
            .map_or_else(|| text.clone(), str::to_owned);
        let findings = diagnostics
            .into_iter()
            .map(|diagnostic| finding(&files, diagnostic))
            .collect();
        Report {
            text,
            raised,
            findings,
        }
        .into()
    }
}

/// The value at a path of keys in a data file whose text is `text`, evaluated as plain data;
/// nothing where a key is missing.
///
/// # Errors
///
/// The text is no data in the format the file's name gives it.
pub fn data_at(path: &Path, text: String, keys: &Keys) -> Result<Option<HeldValue>> {
    let mut nickel = Nickel::default();
    nickel.source(path, text);
    let mut value = nickel.load(path)?;
    for key in keys.as_slice() {
        let record = nickel.shallow(value)?;
        let Some(inner) = field(&record, key) else {
            return Ok(None);
        };
        value = inner;
    }
    Ok(Some(units::value(keys, &nickel.deep(value)?)?))
}

fn finding(files: &Files, diagnostic: Diagnostic<FileId>) -> Finding {
    Finding {
        severity: match diagnostic.severity {
            diagnostic::Severity::Error => Severity::Error,
            diagnostic::Severity::Bug | diagnostic::Severity::Warning => Severity::Warning,
            diagnostic::Severity::Note => Severity::Information,
            diagnostic::Severity::Help => Severity::Hint,
        },
        message: diagnostic.message,
        notes: diagnostic.notes,
        labels: diagnostic
            .labels
            .into_iter()
            .filter_map(|label| labelled(files, label))
            .collect(),
    }
}

/// The path of a file Nickel read; none for a text it read from elsewhere.
fn source_path(files: &Files, id: FileId) -> Option<FilePath> {
    files.name(id).as_encoded_bytes().try_into().ok()
}

/// A label at its place; none for one in a text Nickel generated, or that points into no
/// character of its file.
fn labelled(files: &Files, label: diagnostic::Label<FileId>) -> Option<Labelled> {
    let path = source_path(files, label.file_id)?;
    let text = files.clone_source(label.file_id);
    let span = label.range.start.min(text.len())..label.range.end.min(text.len());
    let points = text.is_char_boundary(span.start) && text.is_char_boundary(span.end);
    points.then_some(Labelled {
        role: match label.style {
            LabelStyle::Primary => Role::Primary,
            LabelStyle::Secondary => Role::Secondary,
        },
        file: SourceFile { path, text },
        span,
        message: label.message,
    })
}

/// The files Nickel read, for the comments written beside values in YAML and TOML data files.
pub(crate) struct Sources<'a> {
    files: &'a Files,
    table: &'a PosTable,
}

/// A line of a data file, by the file and the offset the line starts at.
pub(crate) type Line = (FileId, usize);

impl Sources<'_> {
    /// The text of the YAML or TOML file a position lies in, and the position's byte range.
    fn data(&self, pos: TermPos) -> Option<(&str, RawSpan)> {
        let span = pos.into_opt()?;
        let extension = Path::new(self.files.name(span.src_id)).extension()?;
        matches!(extension.to_str()?, "yml" | "yaml" | "toml")
            .then(|| (self.files.source(span.src_id), span))
    }

    /// Where a value was written.
    pub(crate) fn position(&self, value: &NickelValue) -> TermPos {
        value.pos(self.table)
    }

    pub(crate) fn written_at(&self, value: &NickelValue) -> Option<Definition> {
        self.definition(self.position(value))
    }

    /// The file and byte range a position lies in, when Nickel read it from a file.
    pub(crate) fn definition(&self, pos: TermPos) -> Option<Definition> {
        let span = pos.into_opt()?;
        Some(Definition {
            file: source_path(self.files, span.src_id)?,
            span: span.start.to_usize()..span.end.to_usize(),
        })
    }

    /// The comment ending the line a scalar ends on, when one follows it there.
    pub(crate) fn trailing(&self, scalar: &NickelValue) -> Option<String> {
        let (text, span) = self.data(self.position(scalar))?;
        let start = span.start.to_usize();
        let end = quoted_end(&text[start..]).map_or(span.end.to_usize(), |end| start + end);
        let rest = text[end..].lines().next()?.trim_start();
        rest.strip_prefix('#')
            .map(|comment| body(comment).to_owned())
    }

    /// The line `pos` starts on, and the comment lines directly above it.
    pub(crate) fn above(&self, pos: TermPos) -> Option<(Line, Vec<String>)> {
        let (text, span) = self.data(pos)?;
        let start = text[..span.start.to_usize()]
            .rfind('\n')
            .map_or(0, |newline| newline + 1);
        let mut comments: Vec<String> = text[..start]
            .lines()
            .rev()
            .map_while(|line| {
                line.trim()
                    .strip_prefix('#')
                    .map(|comment| body(comment).to_owned())
            })
            .collect();
        comments.reverse();
        Some(((span.src_id, start), comments))
    }
}

/// Where a quoted scalar at the start of `text` ends, after its closing quote; YAML's spans
/// for quoted scalars run on to the end of the line.
fn quoted_end(text: &str) -> Option<usize> {
    let quote = text
        .chars()
        .next()
        .filter(|first| matches!(first, '"' | '\''))?;
    let mut chars = text.char_indices().skip(1);
    while let Some((at, char)) = chars.next() {
        let escaped = match quote {
            '"' => char == '\\',
            _ => char == quote && text[at + 1..].starts_with(quote),
        };
        if escaped {
            chars.next();
        } else if char == quote {
            return Some(at + 1);
        }
    }
    None
}

/// A comment's text after its marker: without one leading space and trailing whitespace.
fn body(comment: &str) -> &str {
    comment.strip_prefix(' ').unwrap_or(comment).trim_end()
}

/// The value a field defines whose name is written at `name`.
fn defined<'ast>(ast: &'ast Ast<'ast>, name: RawSpan) -> Option<&'ast Ast<'ast>> {
    searched(ast, &|record| {
        let named = |def: &&FieldDef<'_>| def.path.last().is_some_and(|last| written(last, name));
        record.field_defs.iter().find(named)?.value.as_ref()
    })
}

/// A definition of a field or of a value below it, under the names `below` the field.
pub(crate) struct Part<'ast> {
    pub(crate) record: &'ast Record<'ast>,
    pub(crate) below: &'ast [FieldPathElem<'ast>],
    pub(crate) def: &'ast FieldDef<'ast>,
}

/// The parts of the field whose name is written at `name`, in the record writing it.
fn parts<'ast>(ast: &'ast Ast<'ast>, name: RawSpan) -> Option<Vec<Part<'ast>>> {
    searched(ast, &|record| {
        let field = record.field_defs.iter().find_map(|def| {
            let last = def.path.iter().position(|part| written(part, name))?;
            def.path.get(..=last)
        })?;
        let below = |def: &'ast FieldDef<'ast>| {
            let (above, below) = def.path.split_at_checked(field.len())?;
            let same = above.iter().zip(field).all(|(part, name)| {
                part.try_as_ident()
                    .is_some_and(|part| Some(part) == name.try_as_ident())
            });
            same.then_some(Part { record, below, def })
        };
        Some(record.field_defs.iter().filter_map(below).collect())
    })
}

/// Whether a name in a field's path is the one written at `name`.
fn written(part: &FieldPathElem<'_>, name: RawSpan) -> bool {
    matches!(part, FieldPathElem::Ident(ident) if ident.pos == TermPos::Original(name))
}

/// The first of the records of an expression, found through `let` bodies, records, functions and
/// operators, that `find` finds something in.
fn searched<'ast, T>(
    ast: &'ast Ast<'ast>,
    find: &impl Fn(&'ast Record<'ast>) -> Option<T>,
) -> Option<T> {
    match &ast.node {
        Node::Let { bindings, body, .. } => bindings
            .iter()
            .find_map(|binding| searched(&binding.value, find))
            .or_else(|| searched(body, find)),
        Node::Record(record) => find(record).or_else(|| {
            let mut values = record
                .field_defs
                .iter()
                .filter_map(|def| def.value.as_ref());
            values.find_map(|value| searched(value, find))
        }),
        Node::Fun { body, .. } => searched(body, find),
        Node::PrimOpApp { args, .. } => args.iter().find_map(|arg| searched(arg, find)),
        Node::App { head, args } => std::iter::once(*head)
            .chain(args.iter())
            .find_map(|arg| searched(arg, find)),
        Node::Annotated { inner, .. } => searched(inner, find),
        _ => None,
    }
}

/// Where a record's field name is written.
pub(crate) fn name_position(value: &NickelValue, name: &str) -> TermPos {
    value
        .as_record()
        .and_then(Container::into_opt)
        .and_then(|record| record.fields.keys().find(|key| key.label() == name))
        .map_or(TermPos::None, |key| key.pos)
}

/// The fields of a record value with where each name is written; nothing for any other value.
pub(crate) fn named_fields(value: &NickelValue) -> impl Iterator<Item = (&str, TermPos, &Field)> {
    value
        .as_record()
        .and_then(Container::into_opt)
        .into_iter()
        .flat_map(|record| record.fields.iter())
        .map(|(name, field)| (name.label(), name.pos, field))
}

/// The fields of a record value, with their metadata; nothing for any other value.
pub(crate) fn fields(value: &NickelValue) -> impl Iterator<Item = (&str, &Field)> {
    value
        .as_record()
        .and_then(Container::into_opt)
        .into_iter()
        .flat_map(|record| record.fields.iter())
        .map(|(name, field)| (name.label(), field))
}

/// Refuses a path into values longer than any file nests.
pub(crate) fn within_depth(at: &FieldPath) -> Result<()> {
    const DEEPEST: usize = 128;
    if at.names().count() > DEEPEST {
        return Err(Error::Endless(at.clone()));
    }
    Ok(())
}

/// A record's field, unevaluated, with its pending contracts applied.
pub(crate) fn field(value: &NickelValue, name: &str) -> Option<NickelValue> {
    fields(value)
        .find(|(key, _)| *key == name)
        .and_then(|(_, field)| field.value_with_pending_contracts())
}

/// Whether a field carries the contract a name refers to, however the contract is reached:
/// `gens.Seed` and `Seed` both match `Seed`.
pub(crate) fn has_contract(field: &Field, name: &str) -> bool {
    field.metadata.0.iter().any(|metadata| {
        metadata
            .annotation
            .contracts
            .iter()
            .any(|contract| contract.typ.to_string().rsplit('.').next() == Some(name))
    })
}

/// The field telling a keyed list's tables apart, and the record of them, once evaluated.
pub(crate) fn keyed(value: &NickelValue) -> Option<(&str, &NickelValue)> {
    let list = value.as_enum_variant()?;
    let of = |name| {
        fields(list.arg.as_ref()?)
            .find(|(key, _)| *key == name)
            .and_then(|(_, field)| field.value.as_ref())
    };
    let by = of("by")?.as_string()?;
    (list.tag.label() == KEYED).then_some((by.as_str(), of("tables")?))
}

/// Whether a field is declared `| default`, which any other value overrides.
pub(crate) fn is_default(field: &Field) -> bool {
    field
        .metadata
        .0
        .as_ref()
        .is_some_and(|metadata| metadata.priority == MergePriority::Bottom)
}

/// Whether a field may be left out, `| optional`.
pub(crate) fn is_optional(field: &Field) -> bool {
    field
        .metadata
        .0
        .as_ref()
        .is_some_and(|metadata| metadata.opt)
}

/// An evaluation error's message, without the source it points to.
pub(crate) fn headline(error: &str) -> &str {
    error
        .lines()
        .take_while(|line| !line.trim_start().starts_with('┌'))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .last()
        .unwrap_or(error)
}

/// A field's documentation, `| doc "…"`.
pub(crate) fn doc(field: &Field) -> Option<&str> {
    field.metadata.0.as_ref()?.doc.as_deref()
}

/// Whether a field is left out of exports.
pub(crate) fn is_hidden(field: &Field) -> bool {
    field
        .metadata
        .0
        .as_ref()
        .is_some_and(|metadata| metadata.not_exported)
}

/// An expression as written, on one line.
pub(crate) fn source_text(ast: &Ast<'_>, text: &str) -> Option<String> {
    let (TermPos::Original(span) | TermPos::Inherited(span)) = ast.pos else {
        return None;
    };
    let written = text.get(span.start.to_usize()..span.end.to_usize())?;
    Some(written.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The path a variable or a field of one reads, as `loqui.rust`.
pub(crate) fn accessed(ast: &Ast<'_>) -> Option<FieldPath> {
    match &ast.node {
        Node::Var(name) => Some(FieldPath::top(name.label())),
        Node::PrimOpApp {
            op: PrimOp::RecordStatAccess(field),
            args: [record],
        } => Some(accessed(record)?.child(field.label())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use gens_registries::NoFile;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    fn source(dir: &tempfile::TempDir, name: &str) -> Result<FilePath, NoFile> {
        dir.path()
            .join(name)
            .as_os_str()
            .as_encoded_bytes()
            .try_into()
    }

    /// The report of evaluating `main` completely, with `files` written into `dir`.
    fn evaluating(dir: &Path, files: &[(&str, &str)], main: &str) -> Option<Report> {
        for (name, text) in files {
            fs::write(dir.join(name), text).ok()?;
        }
        let mut nickel = Nickel::default();
        let value = nickel.load(&dir.join(main));
        match value.and_then(|value| nickel.deep(value)) {
            Err(Error::Reported(report)) => Some(*report),
            _ => None,
        }
    }

    #[test]
    fn an_evaluation_error_points_into_the_file_raising_it() -> TestResult {
        let dir = tempfile::tempdir()?;
        let files = [
            ("other.ncl", "{ a = 1 + \"x\" }"),
            ("main.ncl", "import \"other.ncl\""),
        ];
        let report = evaluating(dir.path(), &files, "main.ncl").ok_or("evaluates")?;
        assert_eq!(report.raised, Raised::Evaluating);
        let labels = report.findings.iter().flat_map(|finding| &finding.labels);
        let at: Vec<(&FilePath, &str)> = labels
            .filter(|label| label.role == Role::Primary)
            .map(|label| (&label.file.path, &label.file.text[label.span.clone()]))
            .collect();
        assert_eq!(at, [(&source(&dir, "other.ncl")?, "\"x\"")]);
        Ok(())
    }

    #[test]
    fn a_report_points_into_files_and_not_into_nickels_own_library() -> TestResult {
        let dir = tempfile::tempdir()?;
        let files = [("main.ncl", "std.string.length 1")];
        let report = evaluating(dir.path(), &files, "main.ncl").ok_or("evaluates")?;
        let labels = report.findings.iter().flat_map(|finding| &finding.labels);
        let files: BTreeSet<&FilePath> = labels.map(|label| &label.file.path).collect();
        assert_eq!(files, BTreeSet::from([&source(&dir, "main.ncl")?]));
        Ok(())
    }

    #[test]
    fn an_error_loading_a_file_is_told_from_one_evaluating_it() -> TestResult {
        let dir = tempfile::tempdir()?;
        for (text, raised) in [
            ("{ a = ", Raised::Loading),
            ("import \"gone.ncl\"", Raised::Loading),
            ("1 + \"x\" : Number", Raised::Loading),
            ("1 + \"x\"", Raised::Evaluating),
        ] {
            let report = evaluating(dir.path(), &[("main.ncl", text)], "main.ncl");
            assert_eq!(report.ok_or("evaluates")?.raised, raised, "{text}");
        }
        Ok(())
    }
}
