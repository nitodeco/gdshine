//! A language server that checks shaders as they're edited, formats them and offers safe fixes as code actions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use gdshine_linter::{Diagnostic, IncludeResolver, Rule};
use gdshine_syntax::{SyntaxError, TextRange, TextSize};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::notification::{
	DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument, Exit, Notification as _,
	PublishDiagnostics,
};
use lsp_types::request::{CodeActionRequest, Formatting, Request as _, Shutdown};
use lsp_types::{
	CodeAction, CodeActionKind, CodeActionOptions, CodeActionOrCommand, CodeActionParams, CodeActionProviderCapability,
	DiagnosticSeverity, DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
	DidSaveTextDocumentParams, DocumentFormattingParams, InitializeParams, InitializeResult, NumberOrString, OneOf,
	Position, PositionEncodingKind, PublishDiagnosticsParams, Range, ServerCapabilities, ServerInfo,
	TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions, TextDocumentSyncSaveOptions, TextEdit,
	Uri, WorkspaceEdit,
};

use crate::check::{check_text, fix_text};
use crate::config::{self, Config};
use crate::includes::{self, FileIncludes};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE};

const SERVER_NAME: &str = "gdshine";
const FIX_ALL_KIND: &str = "source.fixAll.gdshine";

/// Runs the language server over standard input and output until the client shuts it down.
pub fn run() -> ExitCode {
	let (connection, io_threads) = Connection::stdio();
	let outcome = serve(&connection);
	drop(connection);
	let joined = io_threads.join();

	match (outcome, joined) {
		(Ok(true), Ok(())) => ExitCode::SUCCESS,
		// The protocol asks for this exit code when the client exits without shutting the server down first.
		(Ok(false), Ok(())) => ExitCode::from(EXIT_CODE_FAILURE),
		(Err(message), _) => {
			anstream::eprintln!("error: {message}");
			ExitCode::from(EXIT_CODE_ERROR)
		}
		(_, Err(error)) => {
			anstream::eprintln!("error: {error}");
			ExitCode::from(EXIT_CODE_FAILURE)
		}
	}
}

/// Initializes the connection and handles messages until the client exits. Returns whether the client shut the server
/// down first, as the protocol asks it to.
pub fn serve(connection: &Connection) -> Result<bool, String> {
	let (initialize_id, initialize_params) = connection.initialize_start().map_err(|error| error.to_string())?;
	let params: InitializeParams = serde_json::from_value(initialize_params).map_err(|error| error.to_string())?;
	let encoding = Encoding::negotiate(&params);
	let result = InitializeResult {
		capabilities: capabilities(encoding),
		server_info: Some(ServerInfo {
			name: SERVER_NAME.to_owned(),
			version: Some(env!("CARGO_PKG_VERSION").to_owned()),
		}),
	};
	let result = serde_json::to_value(result).map_err(|error| error.to_string())?;
	connection
		.initialize_finish(initialize_id, result)
		.map_err(|error| error.to_string())?;

	let mut server = Server {
		connection,
		encoding,
		documents: HashMap::new(),
	};
	let mut is_shut_down = false;
	for message in &connection.receiver {
		match message {
			Message::Request(request) if request.method == Shutdown::METHOD => {
				is_shut_down = true;
				server.send(Message::Response(Response::new_ok(request.id, serde_json::Value::Null)));
			}
			Message::Request(request) if is_shut_down => {
				server.send(Message::Response(Response::new_err(
					request.id,
					ErrorCode::InvalidRequest as i32,
					"the server is shut down".to_owned(),
				)));
			}
			Message::Request(request) => server.handle_request(request),
			Message::Notification(notification) if notification.method == Exit::METHOD => return Ok(is_shut_down),
			Message::Notification(_) if is_shut_down => {}
			Message::Notification(notification) => server.handle_notification(notification),
			Message::Response(_) => {}
		}
	}

	Ok(true)
}

fn capabilities(encoding: Encoding) -> ServerCapabilities {
	ServerCapabilities {
		position_encoding: Some(encoding.kind()),
		text_document_sync: Some(TextDocumentSyncCapability::Options(TextDocumentSyncOptions {
			open_close: Some(true),
			change: Some(TextDocumentSyncKind::FULL),
			save: Some(TextDocumentSyncSaveOptions::Supported(true)),
			..TextDocumentSyncOptions::default()
		})),
		document_formatting_provider: Some(OneOf::Left(true)),
		code_action_provider: Some(CodeActionProviderCapability::Options(CodeActionOptions {
			code_action_kinds: Some(vec![CodeActionKind::QUICKFIX, CodeActionKind::from(FIX_ALL_KIND)]),
			..CodeActionOptions::default()
		})),
		..ServerCapabilities::default()
	}
}

/// How positions count characters within a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
	Utf8,
	Utf16,
}

impl Encoding {
	/// UTF-8 if the client supports it, since that's how gdshine measures text; otherwise the default, UTF-16.
	fn negotiate(params: &InitializeParams) -> Self {
		let supports_utf8 = params
			.capabilities
			.general
			.as_ref()
			.and_then(|general| general.position_encodings.as_ref())
			.is_some_and(|encodings| encodings.contains(&PositionEncodingKind::UTF8));
		if supports_utf8 { Self::Utf8 } else { Self::Utf16 }
	}

	fn kind(self) -> PositionEncodingKind {
		match self {
			Self::Utf8 => PositionEncodingKind::UTF8,
			Self::Utf16 => PositionEncodingKind::UTF16,
		}
	}

	fn length(self, text: &str) -> usize {
		match self {
			Self::Utf8 => text.len(),
			Self::Utf16 => text.encode_utf16().count(),
		}
	}
}

/// Converts between byte offsets and line and character positions.
pub struct LineIndex<'a> {
	text: &'a str,
	line_starts: Vec<usize>,
	encoding: Encoding,
}

impl<'a> LineIndex<'a> {
	pub fn new(text: &'a str, encoding: Encoding) -> Self {
		let line_starts = std::iter::once(0)
			.chain(text.match_indices('\n').map(|(newline, _)| newline + 1))
			.collect();
		Self {
			text,
			line_starts,
			encoding,
		}
	}

	pub fn position(&self, offset: usize) -> Position {
		let offset = offset.min(self.text.len());
		let line = self.line_starts.partition_point(|&start| start <= offset) - 1;
		let line_start = self.line_starts[line];
		let character = self.encoding.length(&self.text[line_start..offset]);
		Position::new(to_u32(line), to_u32(character))
	}

	pub fn offset(&self, position: Position) -> usize {
		let Some(&line_start) = self.line_starts.get(position.line as usize) else {
			return self.text.len();
		};
		let line_end = self
			.line_starts
			.get(position.line as usize + 1)
			.map_or(self.text.len(), |next_start| next_start - 1);
		let line = &self.text[line_start..line_end];
		let target = position.character as usize;
		let mut counted = 0;
		for (index, character) in line.char_indices() {
			if counted >= target {
				return line_start + index;
			}
			counted += match self.encoding {
				Encoding::Utf8 => character.len_utf8(),
				Encoding::Utf16 => character.len_utf16(),
			};
		}
		line_end
	}

	pub fn range(&self, range: TextRange) -> Range {
		Range::new(
			self.position(usize::from(range.start())),
			self.position(usize::from(range.end())),
		)
	}

	fn text_range(&self, range: Range) -> TextRange {
		TextRange::new(
			TextSize::new(to_u32(self.offset(range.start))),
			TextSize::new(to_u32(self.offset(range.end))),
		)
	}
}

fn to_u32(value: usize) -> u32 {
	u32::try_from(value).unwrap_or(u32::MAX)
}

/// The file path a `file://` URI names, if it names one.
pub fn path_from_uri(uri: &str) -> Option<PathBuf> {
	let encoded = uri.strip_prefix("file://")?;
	let encoded = encoded.strip_prefix("localhost").unwrap_or(encoded);
	let bytes = encoded.as_bytes();
	let mut decoded = Vec::with_capacity(bytes.len());
	let mut index = 0;
	while index < bytes.len() {
		let byte = bytes[index];
		let maybe_escaped = (byte == b'%')
			.then(|| encoded.get(index + 1..index + 3))
			.flatten()
			.and_then(|hex| u8::from_str_radix(hex, 16).ok());
		if let Some(escaped) = maybe_escaped {
			decoded.push(escaped);
			index += 3;
		} else {
			decoded.push(byte);
			index += 1;
		}
	}
	let path = String::from_utf8(decoded).ok()?;

	let is_windows_drive = path.len() >= 3 && path.as_bytes()[2] == b':' && path.starts_with('/');
	if is_windows_drive {
		return Some(PathBuf::from(&path[1..]));
	}

	Some(PathBuf::from(path))
}

struct Document {
	text: String,
	version: i32,
	maybe_path: Option<PathBuf>,
	/// Whether the document is an include file, which untitled documents can be too.
	is_include: bool,
	diagnostics: Vec<Diagnostic>,
	published: Vec<lsp_types::Diagnostic>,
}

/// Resolves includes from disk, but uses the text of files open in the editor.
struct EditorIncludes<'a> {
	documents: &'a HashMap<Uri, Document>,
}

impl IncludeResolver for EditorIncludes<'_> {
	fn resolve(&self, from_file: &str, include: &str) -> Option<(String, String)> {
		let (name, text) = FileIncludes.resolve(from_file, include)?;
		let maybe_open_text = self.documents.values().find_map(|document| {
			let path = document.maybe_path.as_ref()?;
			let is_same_file = path.canonicalize().ok()? == Path::new(&name);
			is_same_file.then(|| document.text.clone())
		});
		Some((name, maybe_open_text.unwrap_or(text)))
	}
}

struct Server<'a> {
	connection: &'a Connection,
	encoding: Encoding,
	documents: HashMap<Uri, Document>,
}

impl Server<'_> {
	fn handle_request(&mut self, request: Request) {
		let response = match request.method.as_str() {
			Formatting::METHOD => self.format(request.id.clone(), request.params),
			CodeActionRequest::METHOD => self.code_actions(request.id.clone(), request.params),
			_ => Err(Response::new_err(
				request.id.clone(),
				ErrorCode::MethodNotFound as i32,
				format!("unsupported request {}", request.method),
			)),
		};
		let response = response.unwrap_or_else(|error_response| error_response);
		self.send(Message::Response(response));
	}

	fn handle_notification(&mut self, notification: Notification) {
		match notification.method.as_str() {
			DidOpenTextDocument::METHOD => {
				let Ok(params) = serde_json::from_value::<DidOpenTextDocumentParams>(notification.params) else {
					return;
				};
				let document = params.text_document;
				let maybe_path = path_from_uri(document.uri.as_str());
				let is_include = includes::is_include(Path::new(document.uri.path().as_str()));
				self.documents.insert(
					document.uri,
					Document {
						text: document.text,
						version: document.version,
						maybe_path,
						is_include,
						diagnostics: Vec::new(),
						published: Vec::new(),
					},
				);
				self.check_all();
			}
			DidChangeTextDocument::METHOD => {
				let Ok(params) = serde_json::from_value::<DidChangeTextDocumentParams>(notification.params) else {
					return;
				};
				let Some(document) = self.documents.get_mut(&params.text_document.uri) else {
					return;
				};
				if let Some(change) = params.content_changes.into_iter().last() {
					document.text = change.text;
					document.version = params.text_document.version;
				}
				self.check_all();
			}
			DidSaveTextDocument::METHOD => {
				if serde_json::from_value::<DidSaveTextDocumentParams>(notification.params).is_ok() {
					self.check_all();
				}
			}
			DidCloseTextDocument::METHOD => {
				let Ok(params) = serde_json::from_value::<DidCloseTextDocumentParams>(notification.params) else {
					return;
				};
				if self.documents.remove(&params.text_document.uri).is_some() {
					self.publish(params.text_document.uri, Vec::new(), None);
				}
				self.check_all();
			}
			_ => {}
		}
	}

	/// Checks every open document, since a change to one can affect those including it, and publishes the diagnostics
	/// that changed.
	fn check_all(&mut self) {
		let uris: Vec<Uri> = self.documents.keys().cloned().collect();
		for uri in uris {
			let Some(document) = self.documents.get(&uri) else {
				continue;
			};
			let (path, config) = document_context(document);
			let resolver = EditorIncludes {
				documents: &self.documents,
			};
			let (syntax_errors, diagnostics) = check_text(
				&includes::shader_name(&path),
				document.is_include,
				&document.text,
				&config.enabled_rules(),
				&resolver,
			);
			let index = LineIndex::new(&document.text, self.encoding);
			let published: Vec<lsp_types::Diagnostic> = syntax_errors
				.iter()
				.map(|syntax_error| syntax_diagnostic(&index, syntax_error))
				.chain(diagnostics.iter().map(|diagnostic| lint_diagnostic(&index, diagnostic)))
				.collect();
			let version = document.version;
			let has_changed = published != document.published;

			if let Some(document) = self.documents.get_mut(&uri) {
				document.diagnostics = diagnostics;
				if has_changed {
					document.published.clone_from(&published);
				}
			}
			if has_changed {
				self.publish(uri, published, Some(version));
			}
		}
	}

	fn format(&self, id: RequestId, params: serde_json::Value) -> Result<Response, Response> {
		let params: DocumentFormattingParams = parse_params(&id, params)?;
		let document = self.document(&id, &params.text_document.uri)?;
		let Ok(formatted) = gdshine_formatter::format(&document.text) else {
			return Ok(Response::new_ok(id, serde_json::Value::Null));
		};

		let edits = whole_document_edit(&document.text, formatted, self.encoding);
		Ok(Response::new_ok(id, edits))
	}

	fn code_actions(&self, id: RequestId, params: serde_json::Value) -> Result<Response, Response> {
		let params: CodeActionParams = parse_params(&id, params)?;
		let uri = params.text_document.uri;
		let document = self.document(&id, &uri)?;
		let index = LineIndex::new(&document.text, self.encoding);
		let requested = index.text_range(params.range);
		let is_wanted = |kind: &CodeActionKind| {
			params.context.only.as_ref().is_none_or(|only| {
				only.iter().any(|wanted| {
					kind.as_str() == wanted.as_str() || kind.as_str().starts_with(&format!("{}.", wanted.as_str()))
				})
			})
		};

		let mut actions = Vec::new();
		if is_wanted(&CodeActionKind::QUICKFIX) {
			for diagnostic in &document.diagnostics {
				let Some(fix) = &diagnostic.maybe_fix else {
					continue;
				};
				let is_in_range = diagnostic.range.intersect(requested).is_some();
				if !is_in_range {
					continue;
				}

				let edit = TextEdit::new(index.range(fix.range), fix.replacement.clone());
				actions.push(CodeActionOrCommand::CodeAction(CodeAction {
					title: fix_title(diagnostic.rule).to_owned(),
					kind: Some(CodeActionKind::QUICKFIX),
					diagnostics: Some(vec![lint_diagnostic(&index, diagnostic)]),
					edit: Some(workspace_edit(&uri, vec![edit])),
					is_preferred: Some(true),
					..CodeAction::default()
				}));
			}
		}

		let fix_all_kind = CodeActionKind::from(FIX_ALL_KIND);
		let has_fixes = document
			.diagnostics
			.iter()
			.any(|diagnostic| diagnostic.maybe_fix.is_some());
		if has_fixes && is_wanted(&fix_all_kind) {
			let (path, config) = document_context(document);
			let resolver = EditorIncludes {
				documents: &self.documents,
			};
			let (fixed, _) = fix_text(
				&includes::shader_name(&path),
				document.is_include,
				&document.text,
				&config.enabled_rules(),
				&resolver,
			);
			let edits = whole_document_edit(&document.text, fixed, self.encoding);
			if !edits.is_empty() {
				actions.push(CodeActionOrCommand::CodeAction(CodeAction {
					title: "Fix all safely fixable problems".to_owned(),
					kind: Some(fix_all_kind),
					edit: Some(workspace_edit(&uri, edits)),
					..CodeAction::default()
				}));
			}
		}

		Ok(Response::new_ok(id, actions))
	}

	fn document(&self, id: &RequestId, uri: &Uri) -> Result<&Document, Response> {
		self.documents.get(uri).ok_or_else(|| {
			Response::new_err(
				id.clone(),
				ErrorCode::InvalidParams as i32,
				format!("{} is not open", uri.as_str()),
			)
		})
	}

	fn publish(&self, uri: Uri, diagnostics: Vec<lsp_types::Diagnostic>, maybe_version: Option<i32>) {
		let params = PublishDiagnosticsParams::new(uri, diagnostics, maybe_version);
		self.send(Message::Notification(Notification::new(
			PublishDiagnostics::METHOD.to_owned(),
			params,
		)));
	}

	fn send(&self, message: Message) {
		let _ = self.connection.sender.send(message);
	}
}

/// The path to check a document as, and the configuration that applies to it.
fn document_context(document: &Document) -> (PathBuf, Config) {
	let path = document.maybe_path.clone().unwrap_or_default();
	let maybe_directory = path
		.parent()
		.filter(|parent| !parent.as_os_str().is_empty())
		.map(Path::to_path_buf)
		.or_else(|| std::env::current_dir().ok());
	let config = maybe_directory
		.and_then(|directory| config::load(&directory).ok())
		.unwrap_or_default();
	(path, config)
}

fn parse_params<P: serde::de::DeserializeOwned>(id: &RequestId, params: serde_json::Value) -> Result<P, Response> {
	serde_json::from_value(params)
		.map_err(|error| Response::new_err(id.clone(), ErrorCode::InvalidParams as i32, error.to_string()))
}

fn syntax_diagnostic(index: &LineIndex<'_>, syntax_error: &SyntaxError) -> lsp_types::Diagnostic {
	lsp_types::Diagnostic {
		range: index.range(syntax_error.range),
		severity: Some(DiagnosticSeverity::ERROR),
		source: Some(SERVER_NAME.to_owned()),
		message: syntax_error.message.clone(),
		..lsp_types::Diagnostic::default()
	}
}

fn lint_diagnostic(index: &LineIndex<'_>, diagnostic: &Diagnostic) -> lsp_types::Diagnostic {
	let severity = if diagnostic.rule.is_error() {
		DiagnosticSeverity::ERROR
	} else {
		DiagnosticSeverity::WARNING
	};
	lsp_types::Diagnostic {
		range: index.range(diagnostic.range),
		severity: Some(severity),
		code: Some(NumberOrString::String(diagnostic.rule.name().to_owned())),
		source: Some(SERVER_NAME.to_owned()),
		message: diagnostic.message.clone(),
		..lsp_types::Diagnostic::default()
	}
}

fn fix_title(rule: Rule) -> &'static str {
	match rule {
		Rule::UnusedVariable => "Remove unused variable",
		Rule::UnreachableCode => "Remove unreachable code",
		Rule::SelfAssignment => "Remove self-assignment",
		_ => "Apply safe fix",
	}
}

/// One edit replacing the whole document, or none if the text is unchanged.
fn whole_document_edit(original: &str, replacement: String, encoding: Encoding) -> Vec<TextEdit> {
	if replacement == original {
		return Vec::new();
	}

	let index = LineIndex::new(original, encoding);
	let range = Range::new(Position::new(0, 0), index.position(original.len()));
	vec![TextEdit::new(range, replacement)]
}

fn workspace_edit(uri: &Uri, edits: Vec<TextEdit>) -> WorkspaceEdit {
	WorkspaceEdit {
		changes: Some(std::iter::once((uri.clone(), edits)).collect()),
		..WorkspaceEdit::default()
	}
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
