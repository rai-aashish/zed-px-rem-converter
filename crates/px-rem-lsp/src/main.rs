//! `px-rem-lsp` — a minimal language server that offers **Convert px ↔ rem**
//! code actions on CSS-family files.
//!
//! Zed's extension API cannot edit buffer text directly, but a language server
//! can: it receives the document over LSP and returns `TextEdit`s that the
//! editor applies. This server advertises exactly one capability —
//! `textDocument/codeAction` — so that placing the cursor on (or selecting) a
//! `24px` / `1.5rem` value surfaces a quick-fix that rewrites it in place.
//!
//! All parsing/conversion is delegated to the shared `px-rem-core` crate, the
//! single source of truth for how px/rem tokens are detected and converted.

mod text;

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;

/// Append a diagnostic line to `$PX_REM_LSP_LOG` (or `~/px-rem-lsp.log`), if
/// writable. No-op when neither path resolves. Used to debug what Zed sends.
fn diag(msg: &str) {
    use std::io::Write;
    let path = std::env::var("PX_REM_LSP_LOG").ok().or_else(|| {
        std::env::var("HOME")
            .ok()
            .map(|home| format!("{home}/px-rem-lsp.log"))
    });
    if let Some(path) = path {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{msg}");
        }
    }
}

use lsp_server::{Connection, Message, Response};
use lsp_types::notification::Notification as _;
use lsp_types::request::Request as _;
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOptions, CodeActionOrCommand, CodeActionParams,
    CodeActionProviderCapability, CodeActionResponse, DidChangeConfigurationParams,
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    InitializeParams, Range, ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextEdit, Url, WorkDoneProgressOptions, WorkspaceEdit,
};

use px_rem_core::{
    conversions, find_tokens, parse_base_px, Config, Unit, CONFIG_FILE, DEFAULT_BASE_PX,
};

use crate::text::{offset_to_position, position_to_offset};

/// A single open document: its text plus the language id Zed reported for it
/// (used for the settings-driven language filter).
struct Document {
    text: String,
    language_id: String,
}

/// Server state: open documents, workspace roots (for `.px-rem-converter.json`)
/// and the live config forwarded from Zed's `settings.json`.
struct Server {
    documents: HashMap<Url, Document>,
    roots: Vec<PathBuf>,
    config: Config,
}

impl Server {
    /// Resolve `base_px`, highest priority first:
    /// 1. `lsp.px-rem-lsp.settings.base_px` from `settings.json`;
    /// 2. `base_px` in the project `.px-rem-converter.json` (re-read live);
    /// 3. the built-in default.
    fn base_px(&self) -> f64 {
        if let Some(base) = self.config.base_px {
            return base;
        }
        for root in &self.roots {
            if let Ok(contents) = std::fs::read_to_string(root.join(CONFIG_FILE)) {
                if let Some(base) = parse_base_px(&contents) {
                    return base;
                }
            }
        }
        DEFAULT_BASE_PX
    }

    /// Build the list of code actions for a `textDocument/codeAction` request:
    /// one "Convert …" action per px/rem token touched by the request range.
    fn code_actions(&self, params: CodeActionParams) -> CodeActionResponse {
        let uri = &params.text_document.uri;
        let Some(document) = self.documents.get(uri) else {
            diag(&format!("codeAction: no open document for {uri} (known: {})", self.documents.len()));
            return Vec::new();
        };
        let text = &document.text;

        // Respect the settings-driven language filter.
        let tags = doc_tags(uri, &document.language_id);
        if !self.config.is_active(&tags) {
            diag(&format!("codeAction: filtered out by config; tags={tags:?}"));
            return Vec::new();
        }
        diag(&format!(
            "codeAction: uri={uri} lang={} range={:?} tokens={}",
            document.language_id,
            params.range,
            find_tokens(text).len()
        ));

        // Normalise the request range to a byte span.
        let a = position_to_offset(text, params.range.start);
        let b = position_to_offset(text, params.range.end);
        let (lo, hi) = (a.min(b), a.max(b));
        let base_px = self.base_px();

        let mut actions = Vec::new();

        // Per-token actions for the value(s) under the cursor / selection.
        for token in find_tokens(text) {
            let touched = if lo == hi {
                // Empty selection (a cursor): inside or immediately adjacent.
                lo >= token.start && lo <= token.end
            } else {
                // Non-empty selection: any overlap with the token.
                lo < token.end && hi > token.start
            };
            if !touched {
                continue;
            }

            let original = &text[token.start..token.end];
            let new_text = token.value.convert(base_px).to_css();
            let edit = text_edit(text, token.start, token.end, new_text.clone());
            actions.push(action(uri, format!("Convert {original} → {new_text}"), vec![edit]));
        }

        // File-wide actions: "Convert all px → rem in file" and the reverse.
        // Offered whenever the file contains at least one token of that unit,
        // regardless of cursor position.
        for (from, to) in [(Unit::Px, "rem"), (Unit::Rem, "px")] {
            let convs = conversions(text, base_px, Some(from));
            if convs.is_empty() {
                continue;
            }
            let edits = convs
                .iter()
                .map(|(token, new_text)| text_edit(text, token.start, token.end, new_text.clone()))
                .collect();
            let title = format!("Convert all {} → {to} in file ({})", from.suffix(), convs.len());
            actions.push(action(uri, title, edits));
        }

        diag(&format!("codeAction: returning {} action(s)", actions.len()));
        actions
    }
}

/// Build a `TextEdit` replacing the byte span `[start, end)` with `new_text`.
fn text_edit(text: &str, start: usize, end: usize, new_text: String) -> TextEdit {
    TextEdit {
        range: Range {
            start: offset_to_position(text, start),
            end: offset_to_position(text, end),
        },
        new_text,
    }
}

/// Assemble a single-file code action from a title and a set of edits.
fn action(uri: &Url, title: String, edits: Vec<TextEdit>) -> CodeActionOrCommand {
    let mut changes = HashMap::new();
    changes.insert(uri.clone(), edits);
    CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(WorkspaceEdit {
            changes: Some(changes),
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// Lowercase tags describing a document for the language filter: its language
/// id (as reported by Zed) and its file extension. A document matches a config
/// entry if either tag equals it, so users can write `"markdown"` or `"md"`.
fn doc_tags(uri: &Url, language_id: &str) -> Vec<String> {
    let mut tags = Vec::new();
    if !language_id.is_empty() {
        tags.push(language_id.to_ascii_lowercase());
    }
    let path = uri.path();
    let file = path.rsplit('/').next().unwrap_or(path);
    if let Some((_, ext)) = file.rsplit_once('.') {
        if !ext.is_empty() {
            tags.push(ext.to_ascii_lowercase());
        }
    }
    tags
}

/// Collect file-system workspace roots from the initialize params, preferring
/// `workspace_folders` and falling back to the deprecated `root_uri`.
fn workspace_roots(params: &InitializeParams) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(folders) = &params.workspace_folders {
        roots.extend(folders.iter().filter_map(|f| f.uri.to_file_path().ok()));
    }
    #[allow(deprecated)]
    if let Some(uri) = &params.root_uri {
        if let Ok(path) = uri.to_file_path() {
            roots.push(path);
        }
    }
    roots
}

fn main() -> Result<(), Box<dyn Error + Sync + Send>> {
    eprintln!("px-rem-lsp starting");

    // Communicate with Zed over stdio.
    let (connection, io_threads) = Connection::stdio();

    let capabilities = ServerCapabilities {
        // Full-document sync keeps our in-memory copy trivially correct.
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        code_action_provider: Some(CodeActionProviderCapability::Options(CodeActionOptions {
            code_action_kinds: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
            work_done_progress_options: WorkDoneProgressOptions::default(),
            resolve_provider: Some(false),
        })),
        ..Default::default()
    };

    let init_value = connection.initialize(serde_json::to_value(capabilities)?)?;
    let init_params: InitializeParams = serde_json::from_value(init_value)?;

    // Zed forwards `lsp.px-rem-lsp.settings` as our initialization options.
    let config = init_params
        .initialization_options
        .as_ref()
        .map(Config::from_json_value)
        .unwrap_or_default();

    let server_roots = workspace_roots(&init_params);
    diag(&format!(
        "=== px-rem-lsp initialized; roots={server_roots:?} config={config:?}"
    ));

    let mut server = Server {
        documents: HashMap::new(),
        roots: server_roots,
        config,
    };

    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                // Cleanly handle the shutdown handshake.
                if connection.handle_shutdown(&request)? {
                    break;
                }
                let response = if request.method == lsp_types::request::CodeActionRequest::METHOD {
                    let params: CodeActionParams = serde_json::from_value(request.params)?;
                    let result = server.code_actions(params);
                    Response {
                        id: request.id,
                        result: Some(serde_json::to_value(result)?),
                        error: None,
                    }
                } else {
                    // We advertise nothing else; answer null so Zed never waits.
                    Response {
                        id: request.id,
                        result: Some(serde_json::Value::Null),
                        error: None,
                    }
                };
                connection.sender.send(Message::Response(response))?;
            }
            Message::Notification(note) => match note.method.as_str() {
                m if m == lsp_types::notification::DidOpenTextDocument::METHOD => {
                    let p: DidOpenTextDocumentParams = serde_json::from_value(note.params)?;
                    diag(&format!(
                        "didOpen: uri={} lang={}",
                        p.text_document.uri, p.text_document.language_id
                    ));
                    server.documents.insert(
                        p.text_document.uri,
                        Document {
                            text: p.text_document.text,
                            language_id: p.text_document.language_id,
                        },
                    );
                }
                m if m == lsp_types::notification::DidChangeTextDocument::METHOD => {
                    let p: DidChangeTextDocumentParams = serde_json::from_value(note.params)?;
                    // FULL sync: the last change event carries the whole document.
                    // Preserve the language id captured at didOpen.
                    if let Some(change) = p.content_changes.into_iter().last() {
                        if let Some(doc) = server.documents.get_mut(&p.text_document.uri) {
                            doc.text = change.text;
                        }
                    }
                }
                m if m == lsp_types::notification::DidCloseTextDocument::METHOD => {
                    let p: DidCloseTextDocumentParams = serde_json::from_value(note.params)?;
                    server.documents.remove(&p.text_document.uri);
                }
                m if m == lsp_types::notification::DidChangeConfiguration::METHOD => {
                    // Zed pushes updated `lsp.px-rem-lsp.settings` here, so
                    // settings.json edits apply without restarting the server.
                    let p: DidChangeConfigurationParams = serde_json::from_value(note.params)?;
                    server.config = Config::from_json_value(&p.settings);
                }
                _ => {}
            },
            Message::Response(_) => {}
        }
    }

    // Drop the connection first so its channel senders close; otherwise the
    // writer thread never sees a disconnect and `join()` would deadlock.
    drop(connection);
    io_threads.join()?;
    eprintln!("px-rem-lsp stopped");
    Ok(())
}
