//! The language server: in every file gens writes, a value's trace on hover, where it is set on
//! go to definition and its registries' default on go to declaration; in a Nickel file, what gens
//! writes from the value there; in `gens.ncl`, the errors evaluating the project.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gens_editor::{
    Answer, Diagnostic, Encoding, Evaluating, Evaluation, Failure, Listing, Place, Position,
    Question, Range, Record, Refused, Related, Session, Severity, Step, Tracing,
};
use gens_nickel::{data_at, state};
use gens_outputs::{Declaration, HeldValue};
use gens_registries::{FilePath, Pins};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    Notification as _, PublishDiagnostics,
};
use lsp_types::request::{GotoDeclaration, GotoDefinition, HoverRequest, Request as _};
use lsp_types::{
    DeclarationCapability, DiagnosticRelatedInformation, DiagnosticSeverity, GotoDefinitionParams,
    GotoDefinitionResponse, Hover, HoverContents, HoverParams, HoverProviderCapability,
    InitializeParams, Location, MarkupContent, MarkupKind, OneOf, PositionEncodingKind,
    PublishDiagnosticsParams, SaveOptions, ServerCapabilities, TextDocumentPositionParams,
    TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions,
    TextDocumentSyncSaveOptions, Url,
};
use serde::de::DeserializeOwned;

use crate::Result;
use crate::evaluation;
use crate::paths;
use crate::sync;
use crate::trace;

/// The `source` of every diagnostic gens publishes, which tells them from Nickel's language
/// server's.
const SOURCE: &str = "gens";

/// Serves the language server over stdin and stdout until the client shuts it down.
pub(crate) fn serve() -> Result<()> {
    let (connection, threads) = Connection::stdio();
    let (id, params) = connection.initialize_start()?;
    let params: InitializeParams = serde_json::from_value(params)?;
    let encoding = negotiated(&params);
    let capabilities = ServerCapabilities {
        position_encoding: Some(match encoding {
            Encoding::Utf8 => PositionEncodingKind::UTF8,
            Encoding::Utf16 => PositionEncodingKind::UTF16,
        }),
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
        started: Instant::now(),
        open: Documents::default(),
    }
    .run(Session::new(encoding))?;
    drop(connection);
    threads.join()?;
    Ok(())
}

/// UTF-8 when the client offers it; UTF-16, which every client supports, otherwise.
fn negotiated(params: &InitializeParams) -> Encoding {
    let general = params.capabilities.general.as_ref();
    let offered = general.and_then(|general| general.position_encodings.as_ref());
    if offered.is_some_and(|offered| offered.contains(&PositionEncodingKind::UTF8)) {
        Encoding::Utf8
    } else {
        Encoding::Utf16
    }
}

/// What the client does next.
enum Heard {
    Message(Message),
    /// It says nothing until the session's time comes.
    Nothing,
    Gone,
}

struct Server<'c> {
    connection: &'c Connection,
    started: Instant,
    open: Documents,
}

/// The file each open document is, canonical as project roots are.
#[derive(Default)]
struct Documents(BTreeMap<Url, FilePath>);

impl Documents {
    fn file(&self, uri: &Url) -> Option<FilePath> {
        let open = self.0.get(uri).cloned();
        open.or_else(|| paths::file(&canonical(uri.to_file_path().ok()?)).ok())
    }

    fn opened(&mut self, uri: Url) -> Option<FilePath> {
        let file = self.file(&uri)?;
        self.0.insert(uri, file.clone());
        Some(file)
    }

    /// The file a closed document was, unless another open document is that file too.
    fn closed(&mut self, uri: &Url) -> Option<FilePath> {
        let file = self.0.remove(uri)?;
        (!self.0.values().any(|open| *open == file)).then_some(file)
    }
}

fn url(file: &FilePath) -> Option<Url> {
    Url::from_file_path(paths::of_file(file)).ok()
}

fn canonical(path: PathBuf) -> PathBuf {
    let unsaved = || {
        let dir = fs::canonicalize(path.parent()?).ok()?;
        Some(dir.join(path.file_name()?))
    };
    let saved = fs::canonicalize(&path).ok();
    saved.or_else(unsaved).unwrap_or(path)
}

impl Server<'_> {
    fn run(mut self, mut session: Session) -> Result<()> {
        loop {
            session = match self.hear(session.due()) {
                Heard::Message(Message::Request(request)) => {
                    if self.connection.handle_shutdown(&request)? {
                        return Ok(());
                    }
                    self.request(session, request)?
                }
                Heard::Message(Message::Notification(notification)) => {
                    self.notification(session, notification)?
                }
                Heard::Message(Message::Response(_)) => session,
                Heard::Nothing => self.carry_out(session.paused())?.0,
                Heard::Gone => return Ok(()),
            }
        }
    }

    fn hear(&self, due: Option<Duration>) -> Heard {
        let Some(due) = due else {
            let message = self.connection.receiver.recv();
            return message.map_or(Heard::Gone, Heard::Message);
        };
        let wait = due.saturating_sub(self.started.elapsed());
        match self.connection.receiver.recv_timeout(wait) {
            Ok(message) => Heard::Message(message),
            Err(error) if error.is_timeout() => Heard::Nothing,
            Err(_) => Heard::Gone,
        }
    }

    fn request(&self, session: Session, request: Request) -> Result<Session> {
        let id = request.id.clone();
        let asked = match request.method.as_str() {
            HoverRequest::METHOD => params::<HoverParams>(request)
                .map(|asked| (Question::Trace, asked.text_document_position_params)),
            GotoDefinition::METHOD => params::<GotoDefinitionParams>(request)
                .map(|asked| (Question::Definition, asked.text_document_position_params)),
            GotoDeclaration::METHOD => params::<GotoDefinitionParams>(request)
                .map(|asked| (Question::Default, asked.text_document_position_params)),
            method => {
                let why = format!("{method}: not served");
                self.send(Response::new_err(id, ErrorCode::MethodNotFound as i32, why))?;
                return Ok(session);
            }
        };
        let (session, answer) = match asked {
            Ok((question, at)) => self.ask(session, question, &at)?,
            Err(why) => (session, Answer::Failed(why.to_string())),
        };
        self.send(match response(answer) {
            Ok(answer) => Response::new_ok(id, answer),
            Err(why) => Response::new_err(id, ErrorCode::RequestFailed as i32, why.to_string()),
        })?;
        Ok(session)
    }

    fn ask(
        &self,
        session: Session,
        question: Question,
        at: &TextDocumentPositionParams,
    ) -> Result<(Session, Answer)> {
        let Some(file) = self.open.file(&at.text_document.uri) else {
            return Ok((session, Answer::Nothing));
        };
        let position = Position {
            line: at.position.line,
            character: at.position.character,
        };
        self.carry_out(session.asked(question, file, position))
    }

    fn notification(&mut self, session: Session, notification: Notification) -> Result<Session> {
        let step = match notification.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let params: lsp_types::DidOpenTextDocumentParams = notify(notification)?;
                let document = params.text_document;
                match self.open.opened(document.uri) {
                    Some(file) => session.opened(file, document.text),
                    None => return Ok(session),
                }
            }
            DidChangeTextDocument::METHOD => {
                let params: lsp_types::DidChangeTextDocumentParams = notify(notification)?;
                let change = params.content_changes.into_iter().next_back();
                return Ok(match (self.open.opened(params.text_document.uri), change) {
                    (Some(file), Some(change)) => {
                        session.changed(&file, change.text, self.started.elapsed())
                    }
                    (None, _) | (_, None) => session,
                });
            }
            DidSaveTextDocument::METHOD => {
                let params: lsp_types::DidSaveTextDocumentParams = notify(notification)?;
                match self.open.file(&params.text_document.uri) {
                    Some(file) => session.saved(&file),
                    None => return Ok(session),
                }
            }
            DidCloseTextDocument::METHOD => {
                let params: lsp_types::DidCloseTextDocumentParams = notify(notification)?;
                return Ok(match self.open.closed(&params.text_document.uri) {
                    Some(file) => session.closed(&file, self.started.elapsed()),
                    None => session,
                });
            }
            _ => return Ok(session),
        };
        Ok(self.carry_out(step)?.0)
    }

    /// Carries out what a session does next, until it waits for the client or answers it.
    fn carry_out(&self, mut step: Step) -> Result<(Session, Answer)> {
        loop {
            step = match step {
                Step::Wait(session) => return Ok((session, Answer::Nothing)),
                Step::Answer(session, answer) => return Ok((session, answer)),
                Step::Evaluate(evaluating) => {
                    let evaluation = evaluated(&evaluating);
                    evaluating.evaluated(evaluation)
                }
                Step::Read(reading) => {
                    let text = fs::read_to_string(paths::of_file(reading.file()));
                    reading.read(text.map_err(|why| why.to_string()))
                }
                Step::Publish(publishing) => {
                    self.publish(publishing.diagnostics())?;
                    publishing.published()
                }
                Step::LookUp(looking_up) => {
                    let record = recorded(paths::of_file(looking_up.file()));
                    looking_up.looked_up(record.map_err(|why| why.to_string()))
                }
                Step::Locate {
                    format,
                    text,
                    offset,
                    next,
                } => next.located(gens_formats::keys_at(format, &text, offset)),
                Step::List(listing) => {
                    let held = held(&listing);
                    listing.held(held.as_ref())
                }
                Step::Trace(tracing) => {
                    let markdown = traced(&tracing);
                    let unsaved = tracing.drafts().iter().any(|(path, text)| {
                        fs::read_to_string(paths::of_file(path)).ok().as_deref()
                            != Some(text.as_str())
                    });
                    tracing.traced(markdown, unsaved)
                }
            }
        }
    }

    fn publish(&self, diagnostics: &[(FilePath, Vec<Diagnostic>)]) -> Result<()> {
        for (file, diagnostics) in diagnostics {
            let Some(uri) = url(file) else {
                continue;
            };
            let diagnostics = diagnostics.iter().map(diagnostic).collect();
            self.send(Notification::new(
                PublishDiagnostics::METHOD.to_owned(),
                PublishDiagnosticsParams::new(uri, diagnostics, None),
            ))?;
        }
        Ok(())
    }

    fn send(&self, message: impl Into<Message>) -> Result<()> {
        Ok(self.connection.sender.send(message.into())?)
    }
}

/// A project evaluated as a check evaluates it, with the Nickel files the editor holds.
fn evaluated(evaluating: &Evaluating) -> Evaluation {
    let (root, drafts) = (paths::of_dir(evaluating.root()), evaluating.drafts());
    match evaluation::declaration(root, &BTreeMap::new(), Pins::Offline, drafts) {
        Ok(declaration) => Evaluation::Declared {
            refused: refused(root, &declaration).unwrap_or_default(),
            declaration,
        },
        Err(why) => Evaluation::Failed(match why.report() {
            Some(report) => Failure::Reported(report.clone()),
            None => Failure::Said(why.to_string()),
        }),
    }
}

/// The layout refusals a sync would report.
fn refused(root: &Path, declaration: &Declaration) -> Result<Vec<Refused>> {
    sync::refusals(root, declaration, &state::load(root)?)
}

/// What the last sync wrote into a file.
fn recorded(path: &Path) -> Result<Option<Record>> {
    let Some(root) = crate::root_of(path) else {
        return Ok(None);
    };
    let state = state::load(&root)?;
    let Some(file) = paths::within(&root, path) else {
        return Ok(None);
    };
    let written = state.get(&file).cloned();
    let root = paths::dir(&root)?;
    Ok(written.map(|written| Record {
        root,
        file,
        written,
    }))
}

fn held(listing: &Listing) -> Option<HeldValue> {
    let text = listing.text().to_owned();
    data_at(paths::of_file(listing.file()), text, listing.list()).ok()?
}

/// A trace as markdown, against the project as the editor holds it.
fn traced(tracing: &Tracing) -> Option<String> {
    let trace = trace::trace(
        paths::of_dir(tracing.root()),
        &tracing.basis(),
        tracing.address(),
        tracing.held(),
        tracing.drafts(),
    );
    let url = |file: &FilePath| url(file).map(String::from);
    Some(gens_outputs::markdown(&trace.ok()?, url))
}

fn params<P: DeserializeOwned>(request: Request) -> Result<P> {
    Ok(serde_json::from_value(request.params)?)
}

fn notify<P: DeserializeOwned>(notification: Notification) -> Result<P> {
    Ok(serde_json::from_value(notification.params)?)
}

/// An answer as the protocol writes it, or why there is none.
fn response(answer: Answer) -> Result<serde_json::Value> {
    let written = match answer {
        Answer::Nothing => Ok(serde_json::Value::Null),
        Answer::Failed(why) => return Err(why.into()),
        Answer::Trace {
            markdown,
            range: named,
        } => serde_json::to_value(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: markdown,
            }),
            range: named.map(range),
        }),
        Answer::Places(places) => {
            let mut locations: Vec<Location> = places.iter().filter_map(location).collect();
            serde_json::to_value(match locations.len() {
                0 => None,
                1 => locations.pop().map(GotoDefinitionResponse::Scalar),
                _ => Some(GotoDefinitionResponse::Array(locations)),
            })
        }
    };
    Ok(written?)
}

fn diagnostic(diagnostic: &Diagnostic) -> lsp_types::Diagnostic {
    let related: Vec<_> = diagnostic.related.iter().filter_map(related).collect();
    lsp_types::Diagnostic {
        range: range(diagnostic.range),
        severity: Some(match diagnostic.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
            Severity::Information => DiagnosticSeverity::INFORMATION,
            Severity::Hint => DiagnosticSeverity::HINT,
        }),
        source: Some(SOURCE.to_owned()),
        message: diagnostic.message.clone(),
        related_information: (!related.is_empty()).then_some(related),
        ..lsp_types::Diagnostic::default()
    }
}

fn related(related: &Related) -> Option<DiagnosticRelatedInformation> {
    Some(DiagnosticRelatedInformation {
        location: location(&related.place)?,
        message: related.message.clone(),
    })
}

fn location(place: &Place) -> Option<Location> {
    Some(Location {
        uri: url(&place.file)?,
        range: range(place.range),
    })
}

fn range(range: Range) -> lsp_types::Range {
    let position = |position: Position| lsp_types::Position {
        line: position.line,
        character: position.character,
    };
    lsp_types::Range::new(position(range.start), position(range.end))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_document_is_the_file_its_link_leads_to_until_every_name_of_it_closes()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = fs::canonicalize(dir.path())?;
        fs::create_dir(root.join("project"))?;
        symlink(root.join("project"), root.join("link"))?;
        let uri = |name: &str| Url::from_file_path(root.join(name)).map_err(|()| "no file URL");
        let (named, linked) = (uri("project/gens.ncl")?, uri("link/gens.ncl")?);
        let file = Some(paths::file(&root.join("project/gens.ncl"))?);
        let mut open = Documents::default();
        assert_eq!(open.opened(linked.clone()), file);
        fs::write(root.join("project/gens.ncl"), "{}")?;
        assert_eq!(open.opened(named.clone()), file);
        assert_eq!(open.closed(&linked), None);
        assert_eq!(open.closed(&named), file);
        assert_eq!(open.closed(&named), None);
        symlink(root.join("project/gens.ncl"), root.join("other.ncl"))?;
        assert_eq!(open.file(&uri("other.ncl")?), file);
        Ok(())
    }
}
