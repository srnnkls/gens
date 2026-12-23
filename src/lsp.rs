//! The language server: in every file gens writes, a value's trace on hover, where it is set on
//! go to definition and its registries' default on go to declaration; in a Nickel file, what gens
//! writes from the value there; in `gens.ncl`, the errors evaluating the project.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use codespan_reporting::diagnostic::Diagnostic as CodespanDiagnostic;
use gens_registries::Pins;
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    Notification as _, PublishDiagnostics,
};
use lsp_types::request::{GotoDeclaration, GotoDefinition, HoverRequest, Request as _};
use lsp_types::{
    DeclarationCapability, Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity,
    GotoDefinitionParams, GotoDefinitionResponse, Hover, HoverContents, HoverParams,
    HoverProviderCapability, InitializeParams, Location, MarkupContent, MarkupKind, OneOf,
    Position, PositionEncodingKind, PublishDiagnosticsParams, SaveOptions, ServerCapabilities,
    TextDocumentPositionParams, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextDocumentSyncOptions, TextDocumentSyncSaveOptions, Url,
};
use nickel_lang_core::files::{FileId, Files};
use nickel_lang_lsp_diagnostics::diagnostic::{DiagnosticCompat as _, LocationCompat as _};
use serde::de::DeserializeOwned;

use crate::Result;
use crate::declaration::{Declaration, Definition};
use crate::locate::{self, Step};
use crate::nickel::{Nickel, Reported};
use crate::registry;
use crate::state::{self, Written};
use crate::trace::{self, Address, Basis};
use crate::unit::{Keys, ProjectFile, UnitPath, UnitSite};

/// Serves the language server over stdin and stdout until the client shuts it down.
pub(crate) fn serve() -> Result<()> {
    let (connection, threads) = Connection::stdio();
    let (id, params) = connection.initialize_start()?;
    let params: InitializeParams = serde_json::from_value(params)?;
    let encoding = Encoding::negotiate(&params);
    let capabilities = ServerCapabilities {
        position_encoding: Some(encoding.kind()),
        text_document_sync: Some(TextDocumentSyncCapability::Options(
            TextDocumentSyncOptions {
                open_close: Some(true),
                change: Some(TextDocumentSyncKind::FULL),
                save: Some(TextDocumentSyncSaveOptions::SaveOptions(SaveOptions {
                    include_text: Some(false),
                })),
                ..TextDocumentSyncOptions::default()
            },
        )),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        declaration_provider: Some(DeclarationCapability::Simple(true)),
        ..ServerCapabilities::default()
    };
    connection.initialize_finish(
        id,
        serde_json::json!({
            "capabilities": capabilities,
            "serverInfo": { "name": "gens", "version": env!("CARGO_PKG_VERSION") },
        }),
    )?;
    Server {
        connection: &connection,
        encoding,
        documents: HashMap::new(),
        projects: HashMap::new(),
        pending: BTreeSet::new(),
        due: None,
    }
    .run()?;
    drop(connection);
    threads.join()?;
    Ok(())
}

struct Server<'c> {
    connection: &'c Connection,
    encoding: Encoding,
    /// The text of each open document, as the editor holds it.
    documents: HashMap<Url, String>,
    projects: HashMap<PathBuf, Project>,
    /// The projects a change to an open document touched, evaluated once the editor pauses.
    pending: BTreeSet<PathBuf>,
    /// When to evaluate the pending projects: a pause after the last change.
    due: Option<Instant>,
}

/// How long the editor stays quiet before the pending projects are evaluated.
const PAUSE: Duration = Duration::from_millis(400);

/// What the server keeps per project root.
#[derive(Default)]
struct Project {
    /// The project evaluated, or why it does not evaluate; none until asked or after a change.
    evaluated: Option<std::result::Result<Declaration, String>>,
    /// The errors the evaluation reports, by file.
    errors: Placed,
    /// The documents diagnostics were last published for.
    published: BTreeSet<Url>,
}

/// What a location request opens: the definition that won, or the registries' default.
#[derive(Clone, Copy)]
enum Target {
    Winner,
    Default,
}

/// Diagnostics by the file they are published for.
type Placed = BTreeMap<PathBuf, Vec<Diagnostic>>;

/// The `source` of every diagnostic gens publishes, which tells them from Nickel's language
/// server's.
const SOURCE: &str = "gens";

/// A position in a file gens writes: the project, the file, the unit or table or list there, none
/// in a file written whole, and the units it covers; with the bytes naming them.
struct Located {
    root: PathBuf,
    file: ProjectFile,
    unit: Option<UnitPath>,
    units: Vec<UnitPath>,
    span: Option<Range<usize>>,
    text: String,
}

impl Server<'_> {
    fn run(&mut self) -> Result<()> {
        loop {
            let message = match self.due {
                Some(due) => {
                    let wait = due.saturating_duration_since(Instant::now());
                    match self.connection.receiver.recv_timeout(wait) {
                        Ok(message) => message,
                        Err(error) if error.is_timeout() => {
                            self.due = None;
                            for root in std::mem::take(&mut self.pending) {
                                self.diagnose(&root)?;
                            }
                            continue;
                        }
                        Err(_) => break,
                    }
                }
                None => match self.connection.receiver.recv() {
                    Ok(message) => message,
                    Err(_) => break,
                },
            };
            match message {
                Message::Request(request) => {
                    if self.connection.handle_shutdown(&request)? {
                        return Ok(());
                    }
                    let response = self.request(request);
                    self.connection.sender.send(Message::Response(response))?;
                }
                Message::Notification(notification) => self.notification(notification)?,
                Message::Response(_) => {}
            }
        }
        Ok(())
    }

    fn request(&mut self, request: Request) -> Response {
        let id = request.id.clone();
        let result = match request.method.as_str() {
            HoverRequest::METHOD => {
                params::<HoverParams>(request).and_then(|params| to_json(&self.hover(&params)?))
            }
            GotoDefinition::METHOD => params::<GotoDefinitionParams>(request)
                .and_then(|params| to_json(&self.definition(&params, Target::Winner)?)),
            GotoDeclaration::METHOD => params::<GotoDefinitionParams>(request)
                .and_then(|params| to_json(&self.definition(&params, Target::Default)?)),
            method => {
                return Response::new_err(
                    id,
                    ErrorCode::MethodNotFound as i32,
                    format!("{method}: not served"),
                );
            }
        };
        match result {
            Ok(value) => Response::new_ok(id, value),
            Err(error) => Response::new_err(id, ErrorCode::RequestFailed as i32, error.to_string()),
        }
    }

    fn notification(&mut self, notification: Notification) -> Result<()> {
        match notification.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let params: lsp_types::DidOpenTextDocumentParams = notify(notification)?;
                let uri = params.text_document.uri;
                self.documents
                    .insert(uri.clone(), params.text_document.text);
                if let Some(root) = declaration_root(&uri) {
                    self.diagnose(&root)?;
                }
            }
            DidChangeTextDocument::METHOD => {
                let params: lsp_types::DidChangeTextDocumentParams = notify(notification)?;
                let uri = params.text_document.uri;
                if let Some(change) = params.content_changes.into_iter().last() {
                    self.documents.insert(uri.clone(), change.text);
                    self.touched(&uri);
                }
            }
            DidSaveTextDocument::METHOD => {
                let params: lsp_types::DidSaveTextDocumentParams = notify(notification)?;
                let Some(path) = local(&params.text_document.uri) else {
                    return Ok(());
                };
                let saved: Vec<PathBuf> = self
                    .projects
                    .keys()
                    .filter(|root| path.starts_with(root))
                    .cloned()
                    .collect();
                for root in &saved {
                    if let Some(project) = self.projects.get_mut(root) {
                        project.evaluated = None;
                    }
                }
                let open: Vec<PathBuf> = self
                    .documents
                    .keys()
                    .filter_map(declaration_root)
                    .filter(|root| saved.contains(root) || path.starts_with(root))
                    .collect();
                for root in open {
                    self.diagnose(&root)?;
                }
            }
            DidCloseTextDocument::METHOD => {
                let params: lsp_types::DidCloseTextDocumentParams = notify(notification)?;
                let uri = params.text_document.uri;
                if self.documents.remove(&uri).is_some() {
                    self.touched(&uri);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn hover(&mut self, params: &HoverParams) -> Result<Option<Hover>> {
        let Some(located) = self.locate(&params.text_document_position_params)? else {
            return self.written(&params.text_document_position_params);
        };
        let address = Address::new(located.file.clone(), located.unit.clone());
        let Some(traced) = self.traced(&located.root, address, Some(&located.text)) else {
            return Ok(None);
        };
        let lines = Lines::new(&located.text);
        Ok(Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: traced,
            }),
            range: located.span.map(|span| lines.range(span, self.encoding)),
        }))
    }

    /// The trace of an address as markdown, against the project as the editor holds it; `held`
    /// stands in for the file's text.
    fn traced(&mut self, root: &Path, address: Address, held: Option<&str>) -> Option<String> {
        let drafts = self.drafts();
        let unsaved = drafts
            .iter()
            .any(|(path, text)| fs::read_to_string(path).ok().as_deref() != Some(text));
        let basis = match self.evaluated(root) {
            Ok(declaration) => Basis::Evaluated(declaration),
            Err(error) => Basis::Recorded(error),
        };
        let traced = trace::trace(root, &basis, address, held, &drafts).ok()?;
        let mut markdown = trace::markdown(&traced);
        if unsaved && matches!(basis, Basis::Evaluated(_)) {
            markdown.push_str("\n_From the Nickel files as the editor holds them, unsaved._\n");
        }
        Some(markdown)
    }

    /// What gens writes from the value defined at a position in a Nickel file, or from the
    /// registries' default overridden there, as the hover there: each value's trace.
    fn written(&mut self, position: &TextDocumentPositionParams) -> Result<Option<Hover>> {
        let uri = &position.text_document.uri;
        let Some(path) = local(uri).filter(|path| path.extension() == Some("ncl".as_ref())) else {
            return Ok(None);
        };
        let text = match self.documents.get(uri) {
            Some(text) => text.clone(),
            None => fs::read_to_string(&path)?,
        };
        let lines = Lines::new(&text);
        let Some(offset) = lines.offset(position.position, self.encoding) else {
            return Ok(None);
        };
        let line_start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
        let line_end = text[offset..]
            .find('\n')
            .map_or(text.len(), |at| offset + at);
        let mut roots: Vec<PathBuf> = self.projects.keys().cloned().collect();
        roots.extend(declaration_root(uri));
        roots.sort();
        roots.dedup();
        let mut traced = Vec::new();
        for root in roots {
            let Ok(declaration) = self.evaluated(&root) else {
                continue;
            };
            let defined = declaration.defined_at(&path, offset, line_start..line_end);
            for (file, unit) in defined {
                let heading = match &unit {
                    Some(unit) => format!("`{file}#{unit}`"),
                    None => format!("`{file}`"),
                };
                if let Some(markdown) = self.traced(&root, Address::new(file, unit), None) {
                    traced.push(format!("{heading}\n\n{markdown}"));
                }
            }
        }
        if traced.is_empty() {
            return Ok(None);
        }
        Ok(Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: traced.join("\n---\n\n"),
            }),
            range: None,
        }))
    }

    /// Where the value at a position is set, or where the registries' entries alone write it.
    fn definition(
        &mut self,
        params: &GotoDefinitionParams,
        target: Target,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let Some(located) = self.locate(&params.text_document_position_params)? else {
            return Ok(None);
        };
        let declaration = self.evaluated(&located.root)?;
        let find = |unit: Option<&UnitPath>| match target {
            Target::Winner => declaration.definition(&located.file, unit),
            Target::Default => declaration.proposed_definition(&located.file, unit),
        };
        let mut defined: Vec<Definition> = if located.units.is_empty() {
            find(None).into_iter().cloned().collect()
        } else {
            located
                .units
                .iter()
                .filter_map(|unit| find(Some(unit)))
                .cloned()
                .collect()
        };
        defined.dedup();
        let mut locations = Vec::new();
        for defined in defined {
            let uri = Url::from_file_path(&defined.file)
                .map_err(|()| format!("{}: not a file URL", defined.file.display()))?;
            let text = match self.documents.get(&uri) {
                Some(text) => text.clone(),
                None => fs::read_to_string(&defined.file)?,
            };
            let range = Lines::new(&text).range(defined.span, self.encoding);
            locations.push(Location { uri, range });
        }
        Ok(match locations.len() {
            0 => None,
            1 => locations.pop().map(GotoDefinitionResponse::Scalar),
            _ => Some(GotoDefinitionResponse::Array(locations)),
        })
    }

    /// The unit gens wrote at a position, or the units inside the table or list there, by the
    /// record of the last sync.
    fn locate(&self, at: &TextDocumentPositionParams) -> Result<Option<Located>> {
        let uri = &at.text_document.uri;
        let Some(path) = local(uri) else {
            return Ok(None);
        };
        let Some(root) = crate::root_of(&path) else {
            return Ok(None);
        };
        let Ok(file) = ProjectFile::within(&root, &path) else {
            return Ok(None);
        };
        let state = state::load(&root)?;
        let Some(written) = state.get(&file) else {
            return Ok(None);
        };
        let text = match self.documents.get(uri) {
            Some(text) => text.clone(),
            None => fs::read_to_string(&path)?,
        };
        if written.text.is_some() {
            return Ok(Some(Located {
                root,
                file,
                unit: None,
                units: Vec::new(),
                span: None,
                text,
            }));
        }
        let Ok(format) = file.format() else {
            return Ok(None);
        };
        let Some(offset) = Lines::new(&text).offset(at.position, self.encoding) else {
            return Ok(None);
        };
        let keys = locate::keys_at(format, &text, offset);
        let mut units: Vec<(UnitPath, &locate::Key)> = Vec::new();
        for key in &keys {
            let unit = match (units.last().map(|(unit, _)| unit), &key.step) {
                (None, Step::Key(name)) => Keys::top(name).into(),
                (Some(UnitPath::Declared(UnitSite::Value(above))), Step::Key(name)) => {
                    above.child(name).into()
                }
                (Some(UnitPath::Declared(UnitSite::Value(above))), Step::Element(literal)) => {
                    above.element(literal)
                }
                (Some(UnitPath::Declared(UnitSite::Value(list))), Step::Item(index)) => {
                    match table(written, list, *index, &path, &text) {
                        Some(table) => table,
                        None => continue,
                    }
                }
                (None, Step::Element(_) | Step::Item(_)) | (Some(_), _) => break,
            };
            units.push((unit, key));
        }
        let span = |key: &locate::Key| Some(key.span.clone()).filter(|span| !span.is_empty());
        let found = units
            .iter()
            .rev()
            .find(|(unit, _)| written.origins.contains_key(unit));
        let (unit, units, span) = match (found, units.last()) {
            (Some((unit, key)), _) => (unit.clone(), vec![unit.clone()], span(key)),
            (None, Some((container, key))) => {
                let inside = written.origins.keys();
                let inside = inside.filter(|unit| container.covers(unit)).cloned();
                (container.clone(), inside.collect(), span(key))
            }
            (None, None) => return Ok(None),
        };
        Ok((!units.is_empty()).then_some(Located {
            root,
            file,
            unit: Some(unit),
            units,
            span,
            text,
        }))
    }

    /// Marks the projects a changed Nickel document may feed as not evaluated: a `gens.ncl`'s own
    /// project, and for any other Nickel file every project known; those with an open `gens.ncl`
    /// are evaluated again after a pause.
    fn touched(&mut self, uri: &Url) {
        if !local(uri).is_some_and(|path| is_nickel(&path)) {
            return;
        }
        let open: BTreeSet<PathBuf> = self.documents.keys().filter_map(declaration_root).collect();
        let roots: BTreeSet<PathBuf> = match declaration_root(uri) {
            Some(root) => BTreeSet::from([root]),
            None => self.projects.keys().cloned().chain(open.clone()).collect(),
        };
        for root in roots {
            self.projects.entry(root.clone()).or_default().evaluated = None;
            if open.contains(&root) {
                self.pending.insert(root);
            }
        }
        self.due = Some(Instant::now() + PAUSE);
    }

    /// The text of each open Nickel document, by path.
    fn drafts(&self) -> registry::Drafts {
        self.documents
            .iter()
            .filter_map(|(uri, text)| {
                Some((local(uri).filter(|path| is_nickel(path))?, text.clone()))
            })
            .collect()
    }

    /// The project evaluated as a check evaluates it, with its open Nickel documents as the
    /// editor holds them; once until a change.
    fn evaluated(&mut self, root: &Path) -> std::result::Result<&Declaration, String> {
        let drafts = self.drafts();
        let encoding = self.encoding;
        let project = self.projects.entry(root.to_owned()).or_default();
        if project.evaluated.is_none() {
            let evaluated = registry::declaration(root, &BTreeMap::new(), Pins::Offline, &drafts);
            let errors = Errors {
                declaration: root.join(registry::DECLARATION),
                drafts: &drafts,
                encoding,
            };
            project.errors = match &evaluated {
                Ok(declaration) => errors.refusals(root, declaration),
                Err(error) => errors.failure(error.as_ref()),
            };
            project.evaluated = Some(evaluated.map_err(|error| error.to_string()));
        }
        match &project.evaluated {
            Some(Ok(declaration)) => Ok(declaration),
            Some(Err(message)) => Err(message.clone()),
            None => Err("the project is not evaluated".to_owned()),
        }
    }

    /// Publishes the errors evaluating a project, and clears what was published before.
    fn diagnose(&mut self, root: &Path) -> Result<()> {
        let _ = self.evaluated(root);
        let project = self.projects.entry(root.to_owned()).or_default();
        let mut errors = project.errors.clone();
        errors.entry(root.join(registry::DECLARATION)).or_default();
        let diagnostics: BTreeMap<Url, Vec<Diagnostic>> = errors
            .into_iter()
            .filter_map(|(path, diagnostics)| Some((Url::from_file_path(path).ok()?, diagnostics)))
            .collect();
        let cleared: Vec<Url> = project
            .published
            .iter()
            .filter(|uri| !diagnostics.contains_key(uri))
            .cloned()
            .collect();
        project.published = diagnostics.keys().cloned().collect();
        let published = cleared
            .into_iter()
            .map(|uri| (uri, Vec::new()))
            .chain(diagnostics);
        for (uri, diagnostics) in published {
            let params = PublishDiagnosticsParams::new(uri, diagnostics, None);
            self.connection
                .sender
                .send(Message::Notification(Notification::new(
                    PublishDiagnostics::METHOD.to_owned(),
                    params,
                )))?;
        }
        Ok(())
    }
}

/// Places the errors of one evaluation of a project. Nickel's language server reports the parse
/// and type errors of `gens.ncl` itself and of every open file; gens reports the rest, at the
/// places they point at, and atop `gens.ncl` when none of those is `gens.ncl` or open.
struct Errors<'d> {
    declaration: PathBuf,
    drafts: &'d registry::Drafts,
    encoding: Encoding,
}

impl Errors<'_> {
    fn failure(&self, error: &(dyn std::error::Error + 'static)) -> Placed {
        let mut placed = Placed::new();
        match error.downcast_ref::<Reported>() {
            Some(reported) => self.reported(reported, &mut placed),
            None => self.atop(&mut placed, error.to_string(), Vec::new()),
        }
        placed
    }

    fn reported(&self, reported: &Reported, placed: &mut Placed) {
        if reported.static_ && reported.declaration {
            return;
        }
        let files = &reported.files;
        for diagnostic in &reported.diagnostics {
            let mut targets: Vec<FileId> = Vec::new();
            if !reported.static_ {
                for label in &diagnostic.labels {
                    if Path::new(files.name(label.file_id)).is_absolute()
                        && !targets.contains(&label.file_id)
                    {
                        targets.push(label.file_id);
                    }
                }
            }
            for &file in &targets {
                let text = files.source(file);
                for mut converted in Diagnostic::from_codespan(file, diagnostic.clone(), files) {
                    converted.range = self.reencode(converted.range, text);
                    for related in converted.related_information.iter_mut().flatten() {
                        self.reencode_location(&mut related.location, diagnostic, files);
                    }
                    converted.source = Some(SOURCE.to_owned());
                    placed
                        .entry(PathBuf::from(files.name(file)))
                        .or_default()
                        .push(converted);
                }
            }
            let shown = targets
                .iter()
                .any(|&file| self.shown(Path::new(files.name(file))));
            if !shown {
                let related = diagnostic
                    .labels
                    .iter()
                    .filter_map(|label| {
                        let mut location =
                            Location::from_codespan(&label.file_id, &label.range, files)?;
                        self.reencode_location(&mut location, diagnostic, files);
                        Some(DiagnosticRelatedInformation {
                            location,
                            message: label.message.clone(),
                        })
                    })
                    .collect();
                let message = if diagnostic.message.is_empty() {
                    reported.text.clone()
                } else {
                    std::iter::once(diagnostic.message.as_str())
                        .chain(diagnostic.notes.iter().map(String::as_str))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                self.atop(placed, message, related);
            }
        }
    }

    /// The layout refusals a sync would report, at the values refused.
    fn refusals(&self, root: &Path, declaration: &Declaration) -> Placed {
        let mut placed = Placed::new();
        let Ok(state) = state::load(root) else {
            return placed;
        };
        let Ok(refused) = crate::sync::refused(root, declaration, &state) else {
            return placed;
        };
        for (file, unit, reason) in refused {
            let message = format!("{file}#{unit}: {reason}");
            let at = declaration
                .definition(file, Some(&unit.clone().into()))
                .and_then(|defined| {
                    let text = self.text(&defined.file)?;
                    let range = Lines::new(&text).range(defined.span.clone(), self.encoding);
                    Some((defined.file.clone(), range))
                });
            match at {
                Some((path, range)) => {
                    if !self.shown(&path) {
                        let location = Url::from_file_path(&path).ok().map(|uri| {
                            DiagnosticRelatedInformation {
                                location: Location { uri, range },
                                message: reason.to_owned(),
                            }
                        });
                        self.atop(&mut placed, message.clone(), location.into_iter().collect());
                    }
                    placed.entry(path).or_default().push(error(range, message));
                }
                None => self.atop(&mut placed, message, Vec::new()),
            }
        }
        placed
    }

    /// Whether a diagnostic published for a file is in sight: the file is `gens.ncl` or open.
    fn shown(&self, path: &Path) -> bool {
        path == self.declaration || self.drafts.contains_key(path)
    }

    fn atop(
        &self,
        placed: &mut Placed,
        message: String,
        related: Vec<DiagnosticRelatedInformation>,
    ) {
        let mut diagnostic = error(lsp_types::Range::default(), message);
        diagnostic.related_information = (!related.is_empty()).then_some(related);
        placed
            .entry(self.declaration.clone())
            .or_default()
            .push(diagnostic);
    }

    fn text(&self, path: &Path) -> Option<String> {
        self.drafts
            .get(path)
            .cloned()
            .or_else(|| fs::read_to_string(path).ok())
    }

    /// A range Nickel's conversion counts in UTF-16, counted in the negotiated encoding.
    fn reencode(&self, range: lsp_types::Range, text: &str) -> lsp_types::Range {
        if self.encoding == Encoding::Utf16 {
            return range;
        }
        let lines = Lines::new(text);
        let position = |at: Position| {
            lines
                .offset(at, Encoding::Utf16)
                .map_or(at, |offset| lines.position(offset, self.encoding))
        };
        lsp_types::Range::new(position(range.start), position(range.end))
    }

    /// Reencodes a location in a file one of a diagnostic's labels lies in.
    fn reencode_location(
        &self,
        location: &mut Location,
        diagnostic: &CodespanDiagnostic<FileId>,
        files: &Files,
    ) {
        let Ok(path) = location.uri.to_file_path() else {
            return;
        };
        let file = diagnostic
            .labels
            .iter()
            .map(|label| label.file_id)
            .find(|&file| Path::new(files.name(file)) == path);
        if let Some(file) = file {
            location.range = self.reencode(location.range, files.source(file));
        }
    }
}

fn error(range: lsp_types::Range, message: String) -> Diagnostic {
    Diagnostic {
        range,
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some(SOURCE.to_owned()),
        message,
        ..Diagnostic::default()
    }
}

fn is_nickel(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "ncl")
}

/// The table gens recorded of a keyed list that a file's `text` holds there at `index`.
fn table(
    written: &Written,
    list: &Keys,
    index: usize,
    path: &Path,
    text: &str,
) -> Option<UnitPath> {
    let mut recorded = written
        .origins
        .keys()
        .filter_map(|unit| match unit {
            UnitPath::Declared(UnitSite::Listed(listed)) if unit.keys() == list => {
                Some((unit, listed))
            }
            _ => None,
        })
        .peekable();
    recorded.peek()?;
    let mut nickel = Nickel::new([]);
    nickel.source(path, text.to_owned());
    let held = nickel.data_at(path, list.as_slice()).ok()??;
    let held = held.get(index)?;
    recorded
        .find(|(_, listed)| listed.names(held))
        .map(|(unit, _)| unit.clone())
}

/// The root of the project whose `gens.ncl` a document is.
fn declaration_root(uri: &Url) -> Option<PathBuf> {
    let path = local(uri)?;
    (path.file_name()? == registry::DECLARATION).then(|| path.parent().map(Path::to_owned))?
}

/// The file a document is, canonical as project roots are.
fn local(uri: &Url) -> Option<PathBuf> {
    let path = uri.to_file_path().ok()?;
    fs::canonicalize(&path).ok().or(Some(path))
}

fn params<P: DeserializeOwned>(request: Request) -> Result<P> {
    Ok(serde_json::from_value(request.params)?)
}

fn notify<P: DeserializeOwned>(notification: Notification) -> Result<P> {
    Ok(serde_json::from_value(notification.params)?)
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<serde_json::Value> {
    Ok(serde_json::to_value(value)?)
}

/// How positions count characters within a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Utf16,
}

impl Encoding {
    /// UTF-8 when the client offers it; UTF-16, which every client supports, otherwise.
    fn negotiate(params: &InitializeParams) -> Self {
        let offered = params
            .capabilities
            .general
            .as_ref()
            .and_then(|general| general.position_encodings.as_ref());
        if offered.is_some_and(|offered| offered.contains(&PositionEncodingKind::UTF8)) {
            Self::Utf8
        } else {
            Self::Utf16
        }
    }

    fn kind(self) -> PositionEncodingKind {
        match self {
            Self::Utf8 => PositionEncodingKind::UTF8,
            Self::Utf16 => PositionEncodingKind::UTF16,
        }
    }

    fn width(self, char: char) -> usize {
        match self {
            Self::Utf8 => char.len_utf8(),
            Self::Utf16 => char.len_utf16(),
        }
    }
}

/// A text by its lines, translating byte offsets and positions.
struct Lines<'t> {
    text: &'t str,
    starts: Vec<usize>,
}

impl<'t> Lines<'t> {
    fn new(text: &'t str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self { text, starts }
    }

    fn line(&self, line: usize) -> Option<&'t str> {
        let start = *self.starts.get(line)?;
        let end = self
            .starts
            .get(line + 1)
            .map_or(self.text.len(), |end| end - 1);
        self.text.get(start..end)
    }

    /// The byte offset of a position; past a line's end, its end.
    fn offset(&self, position: Position, encoding: Encoding) -> Option<usize> {
        let line = usize::try_from(position.line).ok()?;
        let character = usize::try_from(position.character).ok()?;
        let text = self.line(line)?;
        let mut units = 0;
        let within = text
            .char_indices()
            .find(|(_, char)| {
                units += encoding.width(*char);
                units > character
            })
            .map_or(text.len(), |(at, _)| at);
        Some(self.starts[line] + within)
    }

    fn position(&self, offset: usize, encoding: Encoding) -> Position {
        let line = self.starts.partition_point(|start| *start <= offset) - 1;
        let start = self.starts[line];
        let before = self
            .text
            .get(start..offset.min(self.text.len()))
            .unwrap_or("");
        let character: usize = before.chars().map(|char| encoding.width(char)).sum();
        Position::new(saturate(line), saturate(character))
    }

    fn range(&self, span: Range<usize>, encoding: Encoding) -> lsp_types::Range {
        lsp_types::Range::new(
            self.position(span.start, encoding),
            self.position(span.end, encoding),
        )
    }
}

fn saturate(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nickel;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// The error evaluating `main` completely, with `files` written into `dir`.
    fn evaluating(dir: &Path, files: &[(&str, &str)], main: &str) -> Box<dyn std::error::Error> {
        for (name, text) in files {
            if let Err(error) = fs::write(dir.join(name), text) {
                return error.into();
            }
        }
        let mut nickel = Nickel::new([]);
        match nickel.load(&dir.join(main)) {
            Ok(value) => match nickel.deep(value) {
                Ok(_) => "evaluates".into(),
                Err(error) => error,
            },
            Err(error) => error,
        }
    }

    fn errors(dir: &Path, encoding: Encoding) -> Errors<'static> {
        static NONE: std::sync::LazyLock<registry::Drafts> =
            std::sync::LazyLock::new(registry::Drafts::new);
        Errors {
            declaration: dir.join(registry::DECLARATION),
            drafts: &NONE,
            encoding,
        }
    }

    #[test]
    fn an_evaluation_error_lands_where_it_points() -> TestResult {
        let dir = tempfile::tempdir()?;
        let error = evaluating(dir.path(), &[("gens.ncl", "{ a = 1 + \"x\" }")], "gens.ncl");
        let placed = errors(dir.path(), Encoding::Utf16).failure(error.as_ref());
        let declaration = dir.path().join("gens.ncl");
        assert_eq!(placed.keys().collect::<Vec<_>>(), [&declaration]);
        let main = &placed[&declaration][0];
        assert_eq!(main.severity, Some(DiagnosticSeverity::ERROR));
        assert_eq!(main.source.as_deref(), Some(SOURCE));
        assert_ne!(main.range, lsp_types::Range::default());
        Ok(())
    }

    #[test]
    fn a_constant_in_a_package_outputs_lands_at_the_literal() -> TestResult {
        let dir = tempfile::tempdir()?;
        let text = "{ p = { outputs = { \"p.toml\" = { size = 42 } } } }";
        let main = dir.path().join("main.ncl");
        fs::write(&main, text)?;
        let mut nickel = Nickel::new([]);
        let record = nickel.load(&main)?;
        let record = nickel.shallow(record)?;
        let package = nickel::field(&record, "p").ok_or("no package p")?;
        let Err(error) = crate::defaults::require(&mut nickel, "r", "p", package) else {
            return Err("a constant passed".into());
        };
        let placed = errors(dir.path(), Encoding::Utf16).failure(error.as_ref());
        let at = &placed[&main][0];
        let size = text.find("42").ok_or("no literal")?;
        let start = Position::new(0, u32::try_from(size)?);
        let end = Position::new(0, u32::try_from(size + 2)?);
        assert_eq!(at.range, lsp_types::Range::new(start, end));
        assert!(
            at.message
                .contains("p.outputs.\"p.toml\".size is a constant")
        );
        Ok(())
    }

    #[test]
    fn a_setting_nothing_reads_lands_at_its_path() -> TestResult {
        let dir = tempfile::tempdir()?;
        let text = "{ rust.lints.todo = \"warn\", go.x = 1 }";
        let main = dir.path().join("gens.ncl");
        fs::write(&main, text)?;
        let mut nickel = Nickel::new([]);
        let project = nickel.load(&main)?;
        let refused =
            crate::unread::refuse(&mut nickel, dir.path(), &project, &BTreeSet::default());
        let Err(error) = refused else {
            return Err("a setting nothing reads passed".into());
        };
        let placed = errors(dir.path(), Encoding::Utf16).failure(error.as_ref());
        let ranges: Vec<_> = placed[&main].iter().map(|at| at.range).collect();
        let at = |start, end| lsp_types::Range::new(Position::new(0, start), Position::new(0, end));
        assert_eq!(ranges, [at(2, 17), at(28, 32)]);
        Ok(())
    }

    #[test]
    fn an_error_in_a_closed_file_also_lands_atop_gens_ncl() -> TestResult {
        let dir = tempfile::tempdir()?;
        let files = [
            ("other.ncl", "{ a = 1 + \"x\" }"),
            ("gens.ncl", "import \"other.ncl\""),
        ];
        let error = evaluating(dir.path(), &files, "gens.ncl");
        let placed = errors(dir.path(), Encoding::Utf16).failure(error.as_ref());
        let other = dir.path().join("other.ncl");
        assert_ne!(placed[&other], []);
        let atop = &placed[&dir.path().join("gens.ncl")][0];
        assert_eq!(atop.range, lsp_types::Range::default());
        let related = atop.related_information.as_deref().unwrap_or_default();
        assert!(
            related
                .iter()
                .any(|related| related.location.uri.path().ends_with("other.ncl"))
        );
        Ok(())
    }

    #[test]
    fn a_static_error_loading_gens_ncl_is_left_to_nls() -> TestResult {
        let dir = tempfile::tempdir()?;
        let error = evaluating(dir.path(), &[("gens.ncl", "{ a = ")], "gens.ncl");
        let error = nickel::of_declaration(error);
        assert!(
            errors(dir.path(), Encoding::Utf16)
                .failure(error.as_ref())
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn a_static_error_elsewhere_lands_atop_gens_ncl() -> TestResult {
        let dir = tempfile::tempdir()?;
        let error = evaluating(dir.path(), &[("broken.ncl", "{ a = ")], "broken.ncl");
        let placed = errors(dir.path(), Encoding::Utf16).failure(error.as_ref());
        let declaration = dir.path().join("gens.ncl");
        assert_eq!(placed.keys().collect::<Vec<_>>(), [&declaration]);
        let related = placed[&declaration][0]
            .related_information
            .as_deref()
            .unwrap_or_default();
        assert!(
            related
                .iter()
                .any(|related| related.location.uri.path().ends_with("broken.ncl"))
        );
        Ok(())
    }

    /// The unit located at the first character of `marker` in a project's `deny.toml`.
    fn located(root: &Path, text: &str, marker: &str) -> Result<Option<String>> {
        let (connection, _client) = Connection::memory();
        let uri = Url::from_file_path(root.join("deny.toml")).map_err(|()| "no file URL")?;
        let server = Server {
            connection: &connection,
            encoding: Encoding::Utf16,
            documents: HashMap::from([(uri.clone(), text.to_owned())]),
            projects: HashMap::new(),
            pending: BTreeSet::new(),
            due: None,
        };
        let offset = text.find(marker).ok_or("no marker")?;
        let position = Lines::new(text).position(offset, server.encoding);
        let document = lsp_types::TextDocumentIdentifier { uri };
        let located = server.locate(&TextDocumentPositionParams::new(document, position))?;
        Ok(located.and_then(|located| Some(located.unit?.to_string())))
    }

    #[test]
    fn a_position_in_a_list_of_tables_is_in_the_table_recorded_or_the_list_owned_whole()
    -> TestResult {
        let dir = tempfile::tempdir()?;
        let root = fs::canonicalize(dir.path())?;
        fs::create_dir(root.join(".gens"))?;
        fs::write(root.join("gens.ncl"), "{}")?;
        fs::write(
            root.join(".gens/state.ncl"),
            r#"{ "deny.toml".origins = {
                "deny[crate=\"redb\"]" = "deny/deny.redb",
                skip = "deny/deny.skip",
            } }"#,
        )?;
        let text = "[[deny]]\ncrate = \"regex\"\n\n[[deny]] # ours\ncrate = \"redb\"\nwrappers = [\"store\"]\n\n[[skip]]\nname = \"syn\"\n";
        fs::write(root.join("deny.toml"), text)?;
        for (marker, unit) in [
            ("\"regex\"", None),
            ("[[deny]] # ours", Some(r#"deny[crate="redb"]"#)),
            ("\"store\"", Some(r#"deny[crate="redb"]"#)),
            ("[[skip]]", Some("skip")),
            ("\"syn\"", Some("skip")),
        ] {
            let found = located(&root, text, marker)?;
            assert_eq!(found.as_deref(), unit, "{marker}");
        }
        Ok(())
    }

    #[test]
    fn ranges_count_the_negotiated_encoding() {
        let text = "a = 1\nname = \"😀x\"\n";
        let range = lsp_types::Range::new(Position::new(1, 10), Position::new(1, 11));
        let dir = Path::new("/project");
        assert_eq!(errors(dir, Encoding::Utf16).reencode(range, text), range);
        assert_eq!(
            errors(dir, Encoding::Utf8).reencode(range, text),
            lsp_types::Range::new(Position::new(1, 12), Position::new(1, 13))
        );
    }

    #[test]
    fn positions_count_utf16_units_and_offsets_bytes() {
        let lines = Lines::new("a = 1\nname = \"😀x\"\n");
        let x = "a = 1\nname = \"😀".len();
        assert_eq!(lines.position(x, Encoding::Utf16), Position::new(1, 10));
        assert_eq!(lines.position(x, Encoding::Utf8), Position::new(1, 12));
        assert_eq!(lines.offset(Position::new(1, 10), Encoding::Utf16), Some(x));
        assert_eq!(lines.offset(Position::new(1, 12), Encoding::Utf8), Some(x));
        assert_eq!(lines.offset(Position::new(0, 99), Encoding::Utf16), Some(5));
    }
}
