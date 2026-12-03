//! Nickel evaluation over `nickel-lang-core`: files load as values, records and merges are built
//! as values rather than source text, and field metadata stays readable.

use std::path::{Path, PathBuf};

use codespan_reporting::term::termcolor::NoColor;
use nickel_lang_core::cache::{CacheHub, InputFormat};
use nickel_lang_core::closurize::Closurize;
use nickel_lang_core::error::{Error as NickelError, IntoDiagnostics, NullReporter};
use nickel_lang_core::eval::cache::CacheImpl;
use nickel_lang_core::eval::value::{Container, NickelValue};
use nickel_lang_core::eval::{Environment, VirtualMachine, VmContext};
use nickel_lang_core::identifier::{Ident, LocIdent};
use nickel_lang_core::label::{Label, MergeLabel};
use nickel_lang_core::position::PosIdx;
use nickel_lang_core::term::record::{Field, FieldMetadata, RecordData};
use nickel_lang_core::term::{BinaryOp, Term};

use crate::Result;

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

    /// A file parsed in the format its extension names, Nickel when it names none.
    pub(crate) fn load(&mut self, path: &Path) -> Result<NickelValue> {
        let format = InputFormat::from_path(path).unwrap_or_default();
        let file = self
            .context
            .import_resolver
            .sources
            .add_file(path, format)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        self.context
            .prepare_eval(file)
            .map_err(|error| self.report(error))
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

    /// A record of one field that exports leave out.
    pub(crate) fn hidden(&mut self, name: &str, value: NickelValue) -> NickelValue {
        let field = Field {
            value: Some(self.closurized(value)),
            metadata: FieldMetadata {
                not_exported: true,
                ..FieldMetadata::default()
            }
            .into(),
            pending_contracts: Vec::new(),
        };
        let mut record = RecordData::empty();
        record
            .fields
            .insert(LocIdent::from(Ident::new(name)), field);
        NickelValue::record_posless(record)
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

    /// Renders an error with the sources it points into.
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
        String::from_utf8_lossy(&text.into_inner()).into()
    }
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
/// `core.Seed` and `Seed` both match `Seed`.
pub(crate) fn has_contract(field: &Field, name: &str) -> bool {
    field.metadata.0.iter().any(|metadata| {
        metadata
            .annotation
            .contracts
            .iter()
            .any(|contract| contract.typ.to_string().rsplit('.').next() == Some(name))
    })
}

/// Whether a field is left out of exports.
pub(crate) fn is_hidden(field: &Field) -> bool {
    field
        .metadata
        .0
        .as_ref()
        .is_some_and(|metadata| metadata.not_exported)
}
