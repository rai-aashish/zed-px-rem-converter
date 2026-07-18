//! Mapping between LSP [`Position`]s and byte offsets.
//!
//! LSP positions are `(line, character)` where `character` counts **UTF-16 code
//! units** within the line (the default `PositionEncodingKind::UTF16`). CSS is
//! usually ASCII, but we handle multi-byte characters correctly so a stray `→`
//! or emoji in a comment can't desync the offsets and corrupt an edit.

use lsp_types::Position;

/// Byte offsets at which each line starts (index 0 = line 0). Always has at
/// least one entry (`0`).
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

/// Convert an LSP [`Position`] to a byte offset into `text`. Positions past the
/// end of a line (or the document) clamp to the corresponding end offset, which
/// keeps malformed ranges from panicking.
pub fn position_to_offset(text: &str, pos: Position) -> usize {
    let starts = line_starts(text);
    let line = pos.line as usize;
    if line >= starts.len() {
        return text.len();
    }
    let line_start = starts[line];
    let line_end = starts.get(line + 1).copied().unwrap_or(text.len());

    let mut utf16 = 0u32;
    for (byte_off, ch) in text[line_start..line_end].char_indices() {
        if utf16 >= pos.character {
            return line_start + byte_off;
        }
        utf16 += ch.len_utf16() as u32;
    }
    line_end
}

/// Convert a byte offset into `text` to an LSP [`Position`].
pub fn offset_to_position(text: &str, offset: usize) -> Position {
    let offset = offset.min(text.len());
    let starts = line_starts(text);
    let line = match starts.binary_search(&offset) {
        Ok(l) => l,
        Err(l) => l - 1,
    };
    let line_start = starts[line];

    let mut utf16 = 0u32;
    for (_, ch) in text[line_start..offset].char_indices() {
        utf16 += ch.len_utf16() as u32;
    }
    Position {
        line: line as u32,
        character: utf16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn maps_position_to_offset() {
        let text = "a: 1px;\nb: 2rem;";
        assert_eq!(position_to_offset(text, pos(0, 0)), 0);
        assert_eq!(position_to_offset(text, pos(0, 3)), 3); // start of "1px"
        assert_eq!(position_to_offset(text, pos(1, 0)), 8); // start of line 1
        assert_eq!(position_to_offset(text, pos(1, 3)), 11); // start of "2rem"
    }

    #[test]
    fn maps_offset_to_position() {
        let text = "a: 1px;\nb: 2rem;";
        assert_eq!(offset_to_position(text, 0), pos(0, 0));
        assert_eq!(offset_to_position(text, 3), pos(0, 3));
        assert_eq!(offset_to_position(text, 8), pos(1, 0));
        assert_eq!(offset_to_position(text, 11), pos(1, 3));
    }

    #[test]
    fn round_trips_through_offset() {
        let text = "font-size: 24px;\nmargin: 1.5rem 0;";
        for offset in 0..=text.len() {
            // Only check char boundaries (offsets that split a char are invalid).
            if !text.is_char_boundary(offset) {
                continue;
            }
            let p = offset_to_position(text, offset);
            assert_eq!(position_to_offset(text, p), offset, "offset {offset}");
        }
    }

    #[test]
    fn handles_multibyte_characters() {
        // "→" is 3 bytes / 1 UTF-16 unit. The px token starts after it.
        let text = "/* → */ 8px";
        let token_byte = text.find("8px").unwrap();
        let p = offset_to_position(text, token_byte);
        assert_eq!(position_to_offset(text, p), token_byte);
    }

    #[test]
    fn clamps_out_of_range() {
        let text = "a: 1px;";
        assert_eq!(position_to_offset(text, pos(9, 9)), text.len());
        assert_eq!(position_to_offset(text, pos(0, 999)), text.len());
    }
}
