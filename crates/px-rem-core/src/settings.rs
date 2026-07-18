//! Resolution of the configurable `base_px` value.
//!
//! Only the pure JSON-parsing half lives here (host-testable). Reading the
//! project config file is done by the language server, which then calls
//! [`parse_base_px`].
//!
//! The base is resolved, in order of precedence, from:
//!   1. `lsp.px-rem-lsp.settings.base_px`, forwarded from Zed's `settings.json`
//!      and parsed into [`Config`]; then
//!   2. a project config file, [`CONFIG_FILE`], parsed here; then
//!   3. [`DEFAULT_BASE_PX`].

use serde_json::Value;

/// Default pixels-per-rem when nothing overrides it (matches browser defaults).
pub const DEFAULT_BASE_PX: f64 = 16.0;

/// Project-local config file read from the worktree root, e.g.
/// `{ "base_px": 10 }`.
pub const CONFIG_FILE: &str = ".px-rem-converter.json";

/// Parse `base_px` out of a JSON document. Returns `None` if the JSON is
/// invalid, the key is missing/non-numeric, or the value is not positive —
/// callers fall back to [`DEFAULT_BASE_PX`].
pub fn parse_base_px(json: &str) -> Option<f64> {
    let value: Value = serde_json::from_str(json).ok()?;
    parse_base_px_value(&value)
}

/// Extract a valid positive, finite `base_px` from an already-parsed value.
fn parse_base_px_value(value: &Value) -> Option<f64> {
    value
        .get("base_px")
        .and_then(Value::as_f64)
        .filter(|b| *b > 0.0 && b.is_finite())
}

/// Runtime configuration for the language server, sourced from
/// `lsp.px-rem-lsp.settings` in Zed's `settings.json` (forwarded by the
/// extension). Every field is optional; absent/malformed values fall back to
/// defaults so bad config can never break the server.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Config {
    /// Overrides `base_px` from every other source when set.
    pub base_px: Option<f64>,
    /// Allowlist: when set (and non-empty), code actions are offered *only* for
    /// documents whose language id or file extension matches one of these.
    pub enabled_languages: Option<Vec<String>>,
    /// Denylist: code actions are suppressed for documents matching any of
    /// these (by language id or file extension).
    pub disabled_languages: Vec<String>,
}

impl Config {
    /// Parse from the `settings` JSON object (the content of
    /// `lsp.px-rem-lsp.settings`). Unrecognised shapes yield defaults.
    pub fn from_json_value(value: &Value) -> Config {
        Config {
            base_px: parse_base_px_value(value),
            // An empty allowlist is treated as "no allowlist" to avoid
            // silently disabling the server everywhere.
            enabled_languages: string_list(value.get("enabled_languages"))
                .filter(|list| !list.is_empty()),
            disabled_languages: string_list(value.get("disabled_languages")).unwrap_or_default(),
        }
    }

    /// Decide whether a document — identified by `tags` (its lowercase language
    /// id and/or file extension) — should receive code actions.
    pub fn is_active(&self, tags: &[String]) -> bool {
        let matches = |list: &[String]| {
            tags.iter()
                .any(|tag| list.iter().any(|entry| entry.eq_ignore_ascii_case(tag)))
        };
        if let Some(enabled) = &self.enabled_languages {
            return matches(enabled);
        }
        !matches(&self.disabled_languages)
    }
}

/// Read a JSON array of strings into a lowercased, trimmed, de-blanked list.
fn string_list(value: Option<&Value>) -> Option<Vec<String>> {
    Some(
        value?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_valid_base() {
        assert_eq!(parse_base_px(r#"{ "base_px": 10 }"#), Some(10.0));
        assert_eq!(parse_base_px(r#"{ "base_px": 16 }"#), Some(16.0));
        assert_eq!(parse_base_px(r#"{ "base_px": 12.5 }"#), Some(12.5));
    }

    #[test]
    fn falls_back_on_bad_input() {
        assert_eq!(parse_base_px(""), None);
        assert_eq!(parse_base_px("not json"), None);
        assert_eq!(parse_base_px(r#"{ "other": 10 }"#), None);
        assert_eq!(parse_base_px(r#"{ "base_px": 0 }"#), None);
        assert_eq!(parse_base_px(r#"{ "base_px": -5 }"#), None);
        assert_eq!(parse_base_px(r#"{ "base_px": "16" }"#), None);
    }

    fn config(json: &str) -> Config {
        Config::from_json_value(&serde_json::from_str(json).unwrap())
    }

    #[test]
    fn config_reads_base_and_lists() {
        let c = config(r#"{ "base_px": 10, "disabled_languages": ["Markdown", "YAML"] }"#);
        assert_eq!(c.base_px, Some(10.0));
        assert_eq!(c.disabled_languages, vec!["markdown", "yaml"]);
        assert_eq!(c.enabled_languages, None);
    }

    #[test]
    fn config_defaults_are_empty() {
        let c = Config::default();
        assert_eq!(c.base_px, None);
        assert!(c.is_active(&["css".to_string()]));
    }

    #[test]
    fn config_disabled_list_suppresses_matches() {
        let c = config(r#"{ "disabled_languages": ["markdown"] }"#);
        assert!(!c.is_active(&["markdown".to_string()]));
        assert!(!c.is_active(&["md".to_string(), "markdown".to_string()]));
        assert!(c.is_active(&["css".to_string()]));
    }

    #[test]
    fn config_enabled_list_is_an_allowlist() {
        let c = config(r#"{ "enabled_languages": ["CSS", "SCSS"] }"#);
        assert!(c.is_active(&["css".to_string()]));
        assert!(!c.is_active(&["html".to_string()]));
        // Matching by file extension tag works too.
        assert!(c.is_active(&["typescript".to_string(), "scss".to_string()]));
    }

    #[test]
    fn config_empty_enabled_list_is_ignored() {
        // An empty allowlist must not disable everything.
        let c = config(r#"{ "enabled_languages": [] }"#);
        assert_eq!(c.enabled_languages, None);
        assert!(c.is_active(&["css".to_string()]));
    }

    #[test]
    fn config_tolerates_garbage() {
        let c = config(r#"{ "base_px": "nope", "disabled_languages": "notarray" }"#);
        assert_eq!(c.base_px, None);
        assert!(c.disabled_languages.is_empty());
    }
}
