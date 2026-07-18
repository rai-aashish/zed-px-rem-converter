//! Token detection.
//!
//! A single regex locates `<number><unit>` tokens; boundary checks (done in
//! plain code, since the `regex` crate has no look-around) reject tokens that
//! are glued to identifiers or larger numbers so we never touch unrelated text.
//!
//! [`find_tokens`] is the single source of truth for locating tokens: it reports
//! each token's byte span, which the language server turns into an in-place edit
//! that leaves surrounding characters byte-for-byte unchanged — this is what
//! preserves formatting like `padding:16px;` → `padding:1rem;`.

use std::sync::OnceLock;

use regex::Regex;

use crate::convert::{Unit, Value};

/// Matches a decimal number (`16`, `16.5`, `0`, `.875`) immediately followed by
/// a `px` or `rem` unit. Case-insensitive. Boundary validation is applied
/// separately by [`is_token_char`].
fn token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(\d*\.?\d+)(px|rem)").expect("valid regex"))
}

/// Characters that, if adjacent to a match, mean the match is part of a larger
/// token (e.g. an identifier like `pxTotal`, or a number like `1.5.2px`) and
/// must therefore be ignored.
fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.'
}

/// A px/rem token located within some text, with its byte span (`start..end`)
/// and parsed [`Value`]. Byte offsets index into the original string.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub value: Value,
}

/// Parse a single, standalone token such as `24px` or `1.5rem` into a [`Value`].
///
/// Surrounding whitespace is tolerated, but any other extra text yields `None`
/// (this is the "strict" entry point; use [`find_tokens`] for tokens embedded
/// in arbitrary text).
pub fn parse_value(token: &str) -> Option<Value> {
    let token = token.trim();
    let caps = token_re().captures(token)?;
    // Reject if the regex matched only part of the (trimmed) token.
    if caps.get(0)?.as_str().len() != token.len() {
        return None;
    }
    let number: f64 = caps.get(1)?.as_str().parse().ok()?;
    let unit = Unit::parse(caps.get(2)?.as_str())?;
    Some(Value::new(number, unit))
}

/// Locate every valid px/rem token in `input`, in order, with byte spans.
///
/// This is the single source of truth for token detection — both
/// [`conversions`] and the language server's code-action logic build on it,
/// so boundary rules never drift between them. Tokens fused to identifiers or
/// larger numbers (`box16px`, `1.5.2px`) are excluded.
pub fn find_tokens(input: &str) -> Vec<Token> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();

    for caps in token_re().captures_iter(input) {
        let whole = caps.get(0).expect("group 0 always present");
        let (start, end) = (whole.start(), whole.end());

        // Boundary guard: skip tokens fused to an identifier or larger number.
        let prev_ok = start == 0 || !is_token_char(bytes[start - 1]);
        let next_ok = end == bytes.len() || !is_token_char(bytes[end]);
        if !prev_ok || !next_ok {
            continue;
        }

        let (Ok(number), Some(unit)) = (
            caps.get(1).unwrap().as_str().parse::<f64>(),
            Unit::parse(caps.get(2).unwrap().as_str()),
        ) else {
            continue;
        };

        tokens.push(Token {
            start,
            end,
            value: Value::new(number, unit),
        });
    }

    tokens
}

/// Return every convertible token paired with its converted CSS string,
/// optionally restricted to a single source unit (`only`).
///
/// Used for the "convert all in file" code actions: pass `Some(Unit::Px)` to
/// get just the px→rem conversions, `None` for everything. Byte spans come
/// straight from [`find_tokens`], so callers can turn them into editor edits.
pub fn conversions(input: &str, base_px: f64, only: Option<Unit>) -> Vec<(Token, String)> {
    find_tokens(input)
        .into_iter()
        .filter(|token| only.is_none_or(|unit| token.value.unit == unit))
        .map(|token| {
            let converted = token.value.convert(base_px).to_css();
            (token, converted)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apply every conversion to `input`, mirroring how the language server
    /// builds and applies its `TextEdit`s: each token's byte span is replaced
    /// in place, leaving all other bytes untouched. Returns the rewritten text
    /// and the number of tokens converted (`0` means nothing matched).
    fn apply(input: &str, base_px: f64) -> (String, usize) {
        let convs = conversions(input, base_px, None);
        let mut out = String::with_capacity(input.len());
        let mut last = 0usize;
        for (token, new_text) in &convs {
            out.push_str(&input[last..token.start]);
            out.push_str(new_text);
            last = token.end;
        }
        out.push_str(&input[last..]);
        (out, convs.len())
    }

    #[test]
    fn parses_standalone_tokens() {
        assert_eq!(parse_value("16px"), Some(Value::new(16.0, Unit::Px)));
        assert_eq!(parse_value("16.5px"), Some(Value::new(16.5, Unit::Px)));
        assert_eq!(parse_value("0px"), Some(Value::new(0.0, Unit::Px)));
        assert_eq!(parse_value("1rem"), Some(Value::new(1.0, Unit::Rem)));
        assert_eq!(parse_value("0.875rem"), Some(Value::new(0.875, Unit::Rem)));
        assert_eq!(parse_value("  24px  "), Some(Value::new(24.0, Unit::Px)));
        assert_eq!(parse_value("24PX"), Some(Value::new(24.0, Unit::Px)));
    }

    #[test]
    fn rejects_non_values() {
        assert_eq!(parse_value(""), None);
        assert_eq!(parse_value("px"), None);
        assert_eq!(parse_value("16"), None);
        assert_eq!(parse_value("16em"), None);
        assert_eq!(parse_value("16px solid"), None);
        assert_eq!(parse_value("abc"), None);
    }

    #[test]
    fn converts_bare_value() {
        assert_eq!(apply("24px", 16.0), ("1.5rem".to_string(), 1));
        assert_eq!(apply("1.5rem", 16.0), ("24px".to_string(), 1));
    }

    #[test]
    fn preserves_surrounding_formatting() {
        assert_eq!(apply("padding:16px;", 16.0), ("padding:1rem;".to_string(), 1));
        assert_eq!(apply("font-size: 24px;", 16.0), ("font-size: 1.5rem;".to_string(), 1));
        assert_eq!(apply("margin: 1.5rem;", 16.0), ("margin: 24px;".to_string(), 1));
    }

    #[test]
    fn converts_multiple_tokens_each_by_its_own_unit() {
        assert_eq!(
            apply("margin: 16px 1rem 24px;", 16.0),
            ("margin: 1rem 16px 1.5rem;".to_string(), 3)
        );
    }

    #[test]
    fn honours_custom_base() {
        assert_eq!(apply("20px", 10.0), ("2rem".to_string(), 1));
        assert_eq!(apply("2rem", 10.0), ("20px".to_string(), 1));
    }

    #[test]
    fn ignores_unrelated_text() {
        // No px/rem token at all.
        assert_eq!(apply("color: red;", 16.0), ("color: red;".to_string(), 0));
        // Fused to identifiers / larger numbers — must be left untouched.
        assert_eq!(apply("box16px", 16.0), ("box16px".to_string(), 0));
        assert_eq!(apply("16pxl", 16.0), ("16pxl".to_string(), 0));
        assert_eq!(apply("1.5.2px", 16.0), ("1.5.2px".to_string(), 0));
        assert_eq!(apply("premium", 16.0), ("premium".to_string(), 0));
    }

    #[test]
    fn keeps_negative_sign_outside_token() {
        assert_eq!(apply("margin:-16px;", 16.0), ("margin:-1rem;".to_string(), 1));
    }

    #[test]
    fn conversions_filters_by_source_unit() {
        let text = "margin: 16px 1rem 24px;";
        // Everything.
        assert_eq!(conversions(text, 16.0, None).len(), 3);
        // Only px → rem.
        let px = conversions(text, 16.0, Some(Unit::Px));
        assert_eq!(px.len(), 2);
        assert_eq!(px[0].1, "1rem");
        assert_eq!(px[1].1, "1.5rem");
        assert_eq!(&text[px[0].0.start..px[0].0.end], "16px");
        // Only rem → px.
        let rem = conversions(text, 16.0, Some(Unit::Rem));
        assert_eq!(rem.len(), 1);
        assert_eq!(rem[0].1, "16px");
    }

    #[test]
    fn converts_in_non_css_contexts() {
        // Tailwind arbitrary values (bracketed) — the value is not fused to a
        // token character, so it converts cleanly.
        assert_eq!(apply("p-[16px]", 16.0), ("p-[1rem]".to_string(), 1));
        assert_eq!(
            apply("class=\"text-[14px] mt-[24px]\"", 16.0),
            ("class=\"text-[0.875rem] mt-[1.5rem]\"".to_string(), 2)
        );
        // HTML inline style attribute.
        assert_eq!(
            apply("<div style=\"margin:16px\">", 16.0),
            ("<div style=\"margin:1rem\">".to_string(), 1)
        );
        // JS/TS style object string values.
        assert_eq!(
            apply("{ fontSize: \"24px\" }", 16.0),
            ("{ fontSize: \"1.5rem\" }".to_string(), 1)
        );
        // Inside a comment.
        assert_eq!(
            apply("/* base gap is 8px */", 16.0),
            ("/* base gap is 0.5rem */".to_string(), 1)
        );
    }

    #[test]
    fn find_tokens_reports_spans() {
        let text = "font-size: 24px;";
        let tokens = find_tokens(text);
        assert_eq!(tokens.len(), 1);
        assert_eq!(&text[tokens[0].start..tokens[0].end], "24px");
        assert_eq!(tokens[0].value, Value::new(24.0, Unit::Px));

        // Multiple tokens keep left-to-right order and correct spans.
        let text = "margin: 16px 1rem;";
        let tokens = find_tokens(text);
        assert_eq!(tokens.len(), 2);
        assert_eq!(&text[tokens[0].start..tokens[0].end], "16px");
        assert_eq!(&text[tokens[1].start..tokens[1].end], "1rem");

        // Fused tokens are excluded.
        assert!(find_tokens("box16px").is_empty());
    }
}
