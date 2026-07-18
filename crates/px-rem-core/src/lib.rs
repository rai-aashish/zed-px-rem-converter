//! Pure, editor-agnostic core for the **PX ↔ REM Converter** Zed extension.
//!
//! This crate has **no dependency on `zed_extension_api`** on purpose: it keeps
//! parsing, conversion and settings logic testable on the host (`cargo test -p
//! px-rem-core`) and reusable outside the extension. The editor-integration
//! layer (the `Extension` trait impl and the `px-rem-lsp` language server) lives
//! in the parent `px-rem-converter` crate and the `px-rem-lsp` crate.
//!
//! The three concerns are intentionally separated per module:
//! - [`convert`] — the numeric model ([`Unit`], [`Value`]) and formatting.
//! - [`parse`]   — token detection inside arbitrary text (the only regex).
//! - [`settings`] — resolving the configurable `base_px`.

pub mod convert;
pub mod parse;
pub mod settings;

pub use convert::{format_number, Unit, Value};
pub use parse::{conversions, find_tokens, parse_value, Token};
pub use settings::{parse_base_px, Config, CONFIG_FILE, DEFAULT_BASE_PX};
