//! Zed integration layer for the **PX ↔ REM Converter** extension.
//!
//! # Editor integration & the API's constraints
//! A Zed extension is a sandboxed WebAssembly module that may only implement the
//! [`zed_extension_api::Extension`] trait. That trait exposes **no API** to read
//! the active editor's selection or cursor, and **no API** to edit buffer text,
//! so an extension cannot rewrite a buffer directly (the VS Code model).
//!
//! What it *can* do is launch a **language server**, which returns edits Zed
//! applies to the buffer. This extension ships the `px-rem-lsp` server, whose
//! `textDocument/codeAction` capability surfaces the in-editor **Convert px ↔
//! rem** actions. This file only tells Zed how to launch that server and
//! forwards the user's `lsp.px-rem-lsp.settings` to it.

use zed_extension_api::{
    self as zed, serde_json, settings::LspSettings, Command, LanguageServerId, Worktree,
};

/// The language-server binary this extension launches for in-editor code
/// actions. Must be installed on `PATH` (see README → "Installation").
const LSP_BINARY: &str = "px-rem-lsp";

struct PxRemConverter {
    /// Cache the resolved binary path so we don't hit the filesystem on every
    /// language-server (re)start.
    cached_lsp_path: Option<String>,
}

impl zed::Extension for PxRemConverter {
    fn new() -> Self {
        PxRemConverter {
            cached_lsp_path: None,
        }
    }

    /// Tell Zed how to launch the `px-rem-lsp` language server. Zed then routes
    /// `textDocument/codeAction` requests to it and applies the `TextEdit`s it
    /// returns — this is the only supported way for an extension to edit buffer
    /// text (the extension API itself cannot).
    fn language_server_command(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> zed::Result<Command> {
        // Reuse a previously located path if we have one.
        if let Some(path) = &self.cached_lsp_path {
            return Ok(Command {
                command: path.clone(),
                args: vec![],
                env: vec![],
            });
        }

        // Locate the binary on the worktree's PATH.
        let path = worktree.which(LSP_BINARY).ok_or_else(|| {
            format!(
                "`{LSP_BINARY}` not found on PATH. Build & install it with \
                 `cargo install --path crates/px-rem-lsp`, then restart Zed."
            )
        })?;

        self.cached_lsp_path = Some(path.clone());
        Ok(Command {
            command: path,
            args: vec![],
            env: vec![],
        })
    }

    /// Forward `lsp.px-rem-lsp.settings` from the user's `settings.json` to the
    /// server as initialization options (read once, at server startup).
    fn language_server_initialization_options(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> zed::Result<Option<serde_json::Value>> {
        Ok(user_lsp_settings(worktree))
    }

    /// Forward the same settings as workspace configuration so that edits to
    /// `settings.json` are pushed to the server live (via
    /// `workspace/didChangeConfiguration`) without a restart.
    fn language_server_workspace_configuration(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> zed::Result<Option<serde_json::Value>> {
        Ok(user_lsp_settings(worktree))
    }
}

/// Read the `settings` object from `lsp.px-rem-lsp` in the user's
/// `settings.json`, if any. Best-effort: absent config yields `None`.
fn user_lsp_settings(worktree: &Worktree) -> Option<serde_json::Value> {
    LspSettings::for_worktree(LSP_BINARY, worktree)
        .ok()
        .and_then(|settings| settings.settings)
}

zed::register_extension!(PxRemConverter);
