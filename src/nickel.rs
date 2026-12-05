//! Nickel evaluation over `nickel-lang-core`: files load as values, records and merges are built
//! as values rather than source text, and field metadata stays readable.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use codespan_reporting::term::termcolor::NoColor;
use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, AstAlloc, Node};
use nickel_lang_core::cache::{CacheHub, InputFormat, SourcePath};
use nickel_lang_core::closurize::Closurize;
use nickel_lang_core::error::{Error as NickelError, IntoDiagnostics, NullReporter};
use nickel_lang_core::eval::cache::CacheImpl;
use nickel_lang_core::eval::value::{Container, NickelValue};
use nickel_lang_core::eval::{Environment, VirtualMachine, VmContext};
use nickel_lang_core::files::FileId;
use nickel_lang_core::identifier::{Ident, LocIdent};
use nickel_lang_core::label::{Label, MergeLabel};
use nickel_lang_core::package::PackageMap;
use nickel_lang_core::position::{PosIdx, RawSpan, TermPos};
use nickel_lang_core::term::record::{Field, RecordData};
use nickel_lang_core::term::{BinaryOp, MergePriority, Term};

use crate::Result;

/// The file `import <package>` loads.
const PACKAGE_INDEX: &str = "main.ncl";

pub(crate) struct Nickel {
    context: VmContext<CacheHub, CacheImpl>,
}

impl Nickel {
    pub(crate) fn new(import_paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut context = VmContext::new(CacheHub::new(), std::io::sink(), NullReporter {});
        context
            .import_resolver
            .sources
            .add_import_paths(import_paths.into_iter());
        Self { context }
    }

    /// Makes `import <name>` load `<dir>/main.ncl`: from the files gens loads, the directory
    /// `top_level` gives the name; from a package's `main.ncl`, the one `packages` gives the
    /// package's directory and the name.
    pub(crate) fn packages(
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
    pub(crate) fn parse<T>(
        &mut self,
        path: &Path,
        read: impl FnOnce(&Ast<'_>) -> Result<T>,
    ) -> Result<T> {
        let file = self.add(path)?;
        let alloc = AstAlloc::new();
        let ast = self
            .context
            .import_resolver
            .sources
            .parse_nickel(&alloc, file)
            .map_err(|errors| self.report(errors.into()))?;
        read(&ast)
    }

    /// Reads the syntax tree of Nickel source text, reported as the file at `path`.
    pub(crate) fn parse_text<T>(
        &mut self,
        path: &Path,
        text: String,
        read: impl FnOnce(&Ast<'_>) -> Result<T>,
    ) -> Result<T> {
        let sources = &mut self.context.import_resolver.sources;
        let file = sources.add_string(SourcePath::Path(path.to_owned(), InputFormat::Nickel), text);
        let alloc = AstAlloc::new();
        let ast = sources
            .parse_nickel(&alloc, file)
            .map_err(|errors| self.report(errors.into()))?;
        read(&ast)
    }

    /// What a field is defined as in its source: `read` gets the field definition's value from the
    /// parsed file that defines it, and the file's text. Nothing for a field written by no file.
    pub(crate) fn definition<T>(
        &mut self,
        name: TermPos,
        read: impl FnOnce(&Ast<'_>, &str) -> T,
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
        Ok(defined(&ast, span).map(|value| read(value, text)))
    }

    /// A file parsed in the format its extension names, Nickel when it names none.
    pub(crate) fn load(&mut self, path: &Path) -> Result<NickelValue> {
        let file = self.add(path)?;
        self.context
            .prepare_eval(file)
            .map_err(|error| self.report(error))
    }

    /// The value at a path of keys in a data file, evaluated as plain data; nothing where a key
    /// is missing.
    pub(crate) fn data_at(
        &mut self,
        path: &Path,
        keys: &[String],
    ) -> Result<Option<serde_json::Value>> {
        let mut value = self.load(path)?;
        for key in keys {
            let record = self.shallow(value)?;
            let Some(inner) = field(&record, key) else {
                return Ok(None);
            };
            value = inner;
        }
        Ok(Some(serde_json::to_value(self.deep(value)?)?))
    }

    /// A package's `main.ncl`, which imports by name the packages the package map gives the
    /// package's directory.
    pub(crate) fn load_package(&mut self, dir: &Path) -> Result<NickelValue> {
        let file = self.add(&dir.join(PACKAGE_INDEX))?;
        self.context
            .import_resolver
            .sources
            .packages
            .insert(file, dir.to_owned());
        self.context
            .prepare_eval(file)
            .map_err(|error| self.report(error))
    }

    /// Stands in Nickel source for a file, read wherever the file is imported or loaded.
    pub(crate) fn source(&mut self, path: &Path, text: String) {
        self.context
            .import_resolver
            .sources
            .add_string(SourcePath::Path(path.to_owned(), InputFormat::Nickel), text);
    }

    /// Registers Nickel source under a virtual name, imported as `import "nickelfs://…"`.
    pub(crate) fn virtual_file(&mut self, name: &str, text: String) {
        self.context
            .import_resolver
            .sources
            .add_virtual_file(name, InputFormat::Nickel, text);
    }

    fn add(&mut self, path: &Path) -> Result<FileId> {
        let format = InputFormat::from_path(path).unwrap_or_default();
        let file = self
            .context
            .import_resolver
            .sources
            .get_or_add_file(path, format)
            .map_err(|error| format!("{}: {error}", path.display()))?;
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

    /// Evaluates completely, leaving out fields marked `not_exported`.
    pub(crate) fn deep(&mut self, value: NickelValue) -> Result<NickelValue> {
        let evaluated = VirtualMachine::new(&mut self.context).eval_full_for_export(value);
        evaluated.map_err(|error| self.report(error.into()))
    }

    fn closurized(&mut self, value: NickelValue) -> NickelValue {
        value.closurize(&mut self.context.cache, Environment::new())
    }

    /// Renders an error with the sources it points into, without the leading `error: ` gens
    /// prints before every error.
    fn report(&self, error: NickelError) -> Box<dyn std::error::Error> {
        let mut files = self.context.import_resolver.sources.files().clone();
        let diagnostics = error.into_diagnostics(&mut files);
        let mut text = NoColor::new(Vec::new());
        let config = codespan_reporting::term::Config::default();
        for diagnostic in &diagnostics {
            if let Err(error) = codespan_reporting::term::emit_to_write_style(
                &mut text, &config, &files, diagnostic,
            ) {
                return error.to_string().into();
            }
        }
        let text = String::from_utf8_lossy(&text.into_inner()).into_owned();
        text.strip_prefix("error: ")
            .map_or_else(|| text.clone(), str::to_owned)
            .into()
    }
}

/// The value a field defines whose name is written at `name`, found through `let` bodies,
/// records, functions and operators.
fn defined<'ast>(ast: &'ast Ast<'ast>, name: RawSpan) -> Option<&'ast Ast<'ast>> {
    match &ast.node {
        Node::Let { bindings, body, .. } => bindings
            .iter()
            .find_map(|binding| defined(&binding.value, name))
            .or_else(|| defined(body, name)),
        Node::Record(record) => record.field_defs.iter().find_map(|def| {
            let names = matches!(def.path.last(), Some(FieldPathElem::Ident(ident)) if ident.pos == TermPos::Original(name));
            let value = def.value.as_ref()?;
            if names { Some(value) } else { defined(value, name) }
        }),
        Node::Fun { body, .. } => defined(body, name),
        Node::PrimOpApp { args, .. } => args.iter().find_map(|arg| defined(arg, name)),
        Node::App { head, args } => std::iter::once(*head)
            .chain(args.iter())
            .find_map(|arg| defined(arg, name)),
        Node::Annotated { inner, .. } => defined(inner, name),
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

/// The fields of a record value, with their metadata; nothing for any other value.
pub(crate) fn fields(value: &NickelValue) -> impl Iterator<Item = (&str, &Field)> {
    value
        .as_record()
        .and_then(Container::into_opt)
        .into_iter()
        .flat_map(|record| record.fields.iter())
        .map(|(name, field)| (name.label(), field))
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
