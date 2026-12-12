//! The language server: in every file gens writes, where a value comes from on hover and where
//! it is defined on go to definition; in `gens.ncl`, the errors evaluating the project.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    Notification as _, PublishDiagnostics,
};
use lsp_types::request::{GotoDefinition, HoverRequest, Request as _};
use lsp_types::{
    Diagnostic, DiagnosticSeverity, GotoDefinitionParams, GotoDefinitionResponse, Hover,
    HoverContents, HoverParams, HoverProviderCapability, InitializeParams, Location, MarkupContent,
    MarkupKind, OneOf, Position, PositionEncodingKind, PublishDiagnosticsParams, SaveOptions,
    ServerCapabilities, TextDocumentPositionParams, TextDocumentSyncCapability,
    TextDocumentSyncKind, TextDocumentSyncOptions, TextDocumentSyncSaveOptions, Url,
};
use serde::de::DeserializeOwned;

use crate::Result;
use crate::declaration::{Declaration, Definition};
use crate::explain::{self, Address};
use crate::fetch::Pins;
use crate::locate::{self, Step};
use crate::nickel::Reported;
use crate::registry;
use crate::state;
use crate::unit::{ProjectFile, UnitPath};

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
        drafts: HashMap::new(),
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
    /// The unsaved text of each project's `gens.ncl` an editor changed, by project root.
    drafts: HashMap<PathBuf, String>,
    /// When to evaluate the drafts: a pause after the last change.
    due: Option<Instant>,
}

/// How long the editor stays quiet before the drafts are evaluated.
const PAUSE: Duration = Duration::from_millis(400);

/// What the server keeps per project root.
#[derive(Default)]
struct Project {
    /// The project evaluated, or why it does not evaluate; none until asked or after a change.
    evaluated: Option<std::result::Result<Declaration, Failure>>,
    /// The documents diagnostics were last published for.
    published: BTreeSet<Url>,
}

/// Why a project does not evaluate. A static failure is one Nickel's language server reports.
#[derive(Clone)]
struct Failure {
    message: String,
    static_: bool,
}

/// A position in a file gens writes: the project, the file, and the unit there, or the units
/// inside the table or list there, none in a file written whole; with the bytes naming them.
struct Located {
    root: PathBuf,
    file: ProjectFile,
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
                            let roots: Vec<PathBuf> = self.drafts.keys().cloned().collect();
                            for root in roots {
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
                .and_then(|params| to_json(&self.definition(&params)?)),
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
                    if let Some(root) = declaration_root(&uri) {
                        self.drafts.insert(root.clone(), change.text.clone());
                        self.projects.entry(root).or_default().evaluated = None;
                        self.due = Some(Instant::now() + PAUSE);
                    }
                    self.documents.insert(uri, change.text);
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
                if let Some(root) = declaration_root(&params.text_document.uri) {
                    self.drafts.remove(&root);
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
                self.documents.remove(&params.text_document.uri);
            }
            _ => {}
        }
        Ok(())
    }

    fn hover(&mut self, params: &HoverParams) -> Result<Option<Hover>> {
        let Some(located) = self.locate(&params.text_document_position_params)? else {
            return self.written(&params.text_document_position_params);
        };
        let units = located.units.iter().map(Some);
        let units: Vec<Option<&UnitPath>> = if located.units.is_empty() {
            vec![None]
        } else {
            units.collect()
        };
        let explained: Vec<String> = units
            .into_iter()
            .filter_map(|unit| {
                let address = Address::new(located.file.clone(), unit.cloned());
                explain::explain(&located.root, address)
                    .ok()
                    .map(|explanation| explanation.to_string())
            })
            .collect();
        if explained.is_empty() {
            return Ok(None);
        }
        let lines = Lines::new(&located.text);
        Ok(Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::PlainText,
                value: explained.join("\n"),
            }),
            range: located.span.map(|span| lines.range(span, self.encoding)),
        }))
    }

    /// What gens writes from the value defined at a position in a Nickel file, as the hover
    /// there: each unit, or file written whole, with where it stands.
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
        let mut explained = Vec::new();
        for root in roots {
            let Ok(declaration) = self.evaluated(&root) else {
                continue;
            };
            let defined = declaration.defined_at(&path, offset, line_start..line_end);
            for (file, unit) in defined {
                if let Ok(explanation) = explain::explain(&root, Address::new(file, unit)) {
                    explained.push(explanation.to_string());
                }
            }
        }
        if explained.is_empty() {
            return Ok(None);
        }
        Ok(Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::PlainText,
                value: explained.join("\n"),
            }),
            range: None,
        }))
    }

    fn definition(
        &mut self,
        params: &GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let Some(located) = self.locate(&params.text_document_position_params)? else {
            return Ok(None);
        };
        let declaration = self.evaluated(&located.root)?;
        let mut defined: Vec<Definition> = if located.units.is_empty() {
            declaration
                .definition(&located.file, None)
                .into_iter()
                .cloned()
                .collect()
        } else {
            located
                .units
                .iter()
                .filter_map(|unit| declaration.definition(&located.file, Some(unit)))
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
        let mut units: Vec<UnitPath> = Vec::new();
        for key in &keys {
            let unit = match (units.last(), &key.step) {
                (None, Step::Key(name)) => UnitPath::top(name),
                (Some(above), Step::Key(name)) => above.child(name),
                (Some(above), Step::Element(literal)) => above.element(literal),
                (None, Step::Element(_)) => break,
            };
            units.push(unit);
        }
        let span = |key: &locate::Key| Some(key.span.clone()).filter(|span| !span.is_empty());
        let found = units
            .iter()
            .zip(&keys)
            .rev()
            .find(|(unit, _)| written.lineage(unit).is_some());
        let (units, span) = match (found, units.last().zip(keys.last())) {
            (Some((unit, key)), _) => (vec![unit.clone()], span(key)),
            (None, Some((container, key))) => {
                let inside = written.origins.keys();
                let inside = inside.filter(|unit| container.covers(unit)).cloned();
                (inside.collect(), span(key))
            }
            (None, None) => return Ok(None),
        };
        Ok((!units.is_empty()).then_some(Located {
            root,
            file,
            units,
            span,
            text,
        }))
    }

    /// The project evaluated as a check evaluates it, with its `gens.ncl` as the editor holds
    /// it; once until a change.
    fn evaluated(&mut self, root: &Path) -> std::result::Result<&Declaration, String> {
        let draft = self.drafts.get(root).map(String::as_str);
        let project = self.projects.entry(root.to_owned()).or_default();
        project
            .evaluated
            .get_or_insert_with(|| {
                registry::outputs_of(root, &BTreeMap::new(), &Pins::Offline, draft)
                    .and_then(|outputs| Ok(Declaration::combine(outputs)?))
                    .map_err(|error| Failure {
                        static_: error
                            .downcast_ref::<Reported>()
                            .is_some_and(|reported| reported.static_),
                        message: error.to_string(),
                    })
            })
            .as_ref()
            .map_err(|failure| failure.message.clone())
    }

    /// Publishes the error evaluating a project at each place it points at, and atop its
    /// `gens.ncl` when it points at no place there; clears what was published before.
    fn diagnose(&mut self, root: &Path) -> Result<()> {
        let _ = self.evaluated(root);
        let error = self
            .projects
            .get(root)
            .and_then(|project| project.evaluated.as_ref())
            .and_then(|evaluated| evaluated.as_ref().err())
            .filter(|failure| !failure.static_)
            .map(|failure| failure.message.clone());
        let declaration = root.join(registry::DECLARATION);
        let mut diagnostics: BTreeMap<Url, Vec<Diagnostic>> = BTreeMap::new();
        if let Some(error) = error {
            for (file, line, column) in places(&error) {
                let Ok(uri) = Url::from_file_path(&file) else {
                    continue;
                };
                if diagnostics.contains_key(&uri) {
                    continue;
                }
                let text = match self.documents.get(&uri) {
                    Some(text) => text.clone(),
                    None => match fs::read_to_string(&file) {
                        Ok(text) => text,
                        Err(_) => continue,
                    },
                };
                if let Some(position) = Lines::new(&text).line_column(line, column, self.encoding) {
                    diagnostics.insert(uri, vec![diagnostic(position, &error)]);
                }
            }
            if let Ok(uri) = Url::from_file_path(&declaration) {
                diagnostics
                    .entry(uri)
                    .or_insert_with(|| vec![diagnostic(Position::new(0, 0), &error)]);
            }
        }
        let project = self.projects.entry(root.to_owned()).or_default();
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

fn diagnostic(at: Position, message: &str) -> Diagnostic {
    Diagnostic {
        range: lsp_types::Range::new(at, at),
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("gens".to_owned()),
        message: message.to_owned(),
        ..Diagnostic::default()
    }
}

/// The places a rendered Nickel error points at, as `┌─ FILE:LINE:COLUMN`, with the line and
/// the column in characters counted from one.
fn places(error: &str) -> impl Iterator<Item = (PathBuf, usize, usize)> + '_ {
    error.lines().filter_map(|line| {
        let place = line.trim_start().strip_prefix("┌─ ")?;
        let mut parts = place.trim_end().rsplitn(3, ':');
        let column = parts.next()?.parse().ok()?;
        let line = parts.next()?.parse().ok()?;
        let file = PathBuf::from(parts.next()?);
        file.is_absolute().then_some((file, line, column))
    })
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

    /// The position of a line and a column in characters, both counted from one.
    fn line_column(&self, line: usize, column: usize, encoding: Encoding) -> Option<Position> {
        let line = line.checked_sub(1)?;
        let text = self.line(line)?;
        let character: usize = text
            .chars()
            .take(column.saturating_sub(1))
            .map(|char| encoding.width(char))
            .sum();
        Some(Position::new(saturate(line), saturate(character)))
    }
}

fn saturate(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn rendered_errors_point_at_their_places() {
        let error =
            "contract broken\n  ┌─ /store/a.ncl:94:9\n  │\n3 │ x\n  ┌─ /work/gens.ncl:15:12";
        assert_eq!(
            places(error).collect::<Vec<_>>(),
            [
                (PathBuf::from("/store/a.ncl"), 94, 9),
                (PathBuf::from("/work/gens.ncl"), 15, 12)
            ]
        );
        assert_eq!(places("gens.ncl leaves values to set").count(), 0);
    }
}
