//! A tolerant TOML tokenizer for the raw editor's syntax highlighting.
//!
//! Display-only: nothing here feeds a write path, and the lexer never fails. Any input
//! it cannot classify becomes [`TokenKind::Plain`]. The pure lexer has no Slint types;
//! [`to_slint_tokens`] is the only adapter to the generated `RawToken` struct.

/// Documents with more lines than this are not highlighted. The UI then shows plain
/// text, which keeps a very large buffer from stalling a render.
pub const MAX_HIGHLIGHT_LINES: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Header,
    Key,
    Operator,
    String,
    Number,
    Bool,
    Date,
    Comment,
    Plain,
}

impl TokenKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Key => "key",
            Self::Operator => "operator",
            Self::String => "string",
            Self::Number => "number",
            Self::Bool => "bool",
            Self::Date => "date",
            Self::Comment => "comment",
            Self::Plain => "plain",
        }
    }
}

/// One colored run. `line` and `column` are character offsets, 0-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub line: usize,
    pub column: usize,
    pub text: String,
    pub kind: TokenKind,
}

/// Tokenize a whole document. Returns an empty vector above [`MAX_HIGHLIGHT_LINES`].
pub fn highlight_toml(text: &str) -> Vec<Token> {
    if text.split('\n').count() > MAX_HIGHLIGHT_LINES {
        return Vec::new();
    }

    let mut tokens = Vec::new();
    let mut multiline: Option<&'static str> = None;
    for (line_index, raw_line) in text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        highlight_line(line, line_index, &mut multiline, &mut tokens);
    }
    tokens
}

/// Convert the pure tokens to the Slint model struct declared by the UI.
pub fn to_slint_tokens(tokens: &[Token]) -> Vec<crate::RawToken> {
    tokens
        .iter()
        .map(|token| crate::RawToken {
            line: token.line as i32,
            column: token.column as i32,
            text: slint::SharedString::from(token.text.clone()),
            kind: slint::SharedString::from(token.kind.as_str()),
        })
        .collect()
}

fn highlight_line(
    line: &str,
    line_index: usize,
    multiline: &mut Option<&'static str>,
    out: &mut Vec<Token>,
) {
    if line.is_empty() {
        return;
    }

    // Tabs and non-ASCII text break the one-column-per-character assumption the UI
    // overlay relies on, so such a line is rendered as a single plain run.
    if !line.is_ascii() || line.contains('\t') {
        if let Some(delimiter) = *multiline
            && find_multiline_close(line, 0, delimiter).is_some()
        {
            *multiline = None;
        }
        if !line.trim().is_empty() {
            push(out, line_index, 0, line, TokenKind::Plain);
        }
        return;
    }

    if let Some(delimiter) = *multiline {
        if line.trim().is_empty() {
            return;
        }
        match find_multiline_close(line, 0, delimiter) {
            Some(close) => {
                push(out, line_index, 0, &line[..close + 3], TokenKind::String);
                *multiline = None;
                scan_value(line, close + 3, line_index, multiline, out);
            }
            None => push(out, line_index, 0, line, TokenKind::String),
        }
        return;
    }

    let bytes = line.as_bytes();
    let first = line.len() - line.trim_start_matches(' ').len();
    if first >= line.len() {
        return;
    }

    match bytes[first] {
        b'#' => push(out, line_index, first, &line[first..], TokenKind::Comment),
        b'[' => match header_span(line, first) {
            Some(end) => {
                push(out, line_index, first, &line[first..end], TokenKind::Header);
                let mut rest = end;
                while rest < bytes.len() && bytes[rest] == b' ' {
                    rest += 1;
                }
                if rest < bytes.len() {
                    scan_value(line, rest, line_index, multiline, out);
                }
            }
            None => scan_value(line, first, line_index, multiline, out),
        },
        _ => {
            if let Some(equal) = find_assignment(line) {
                let key_end = line[..equal].trim_end_matches(' ').len();
                if key_end > first {
                    push(
                        out,
                        line_index,
                        first,
                        &line[first..key_end],
                        TokenKind::Key,
                    );
                    push(out, line_index, equal, "=", TokenKind::Operator);
                    scan_value(line, equal + 1, line_index, multiline, out);
                    return;
                }
            }
            scan_value(line, first, line_index, multiline, out);
        }
    }
}

fn push(out: &mut Vec<Token>, line: usize, column: usize, text: &str, kind: TokenKind) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.line == line
        && last.kind == kind
        && last.column + last.text.len() == column
    {
        last.text.push_str(text);
        return;
    }
    out.push(Token {
        line,
        column,
        text: text.to_string(),
        kind,
    });
}

/// Span of a structurally valid `[section]` or `[[array]]` header, ending after its
/// closing bracket.
///
/// A `[`-leading line is only a header when the opening form closes on the same line
/// with balanced brackets, no top-level comma, and nothing after it but whitespace or a
/// `#` comment. Anything else (an array element such as `[1, 2]`, an unterminated
/// bracket, or trailing text) is left to value scanning.
fn header_span(line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let double = bytes.get(start + 1) == Some(&b'[');
    let mut index = start + if double { 2 } else { 1 };
    let mut quote: Option<u8> = None;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(delimiter) = quote {
            if delimiter == b'"' && byte == b'\\' {
                index += 2;
                continue;
            }
            if byte == delimiter {
                quote = None;
            }
            index += 1;
            continue;
        }
        match byte {
            b'"' | b'\'' => quote = Some(byte),
            b'#' | b',' | b'[' => return None,
            b']' => {
                if double {
                    if bytes.get(index + 1) != Some(&b']') {
                        return None;
                    }
                    return header_tail(line, index + 2);
                }
                return header_tail(line, index + 1);
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// The header span when only whitespace or a comment follows its closing bracket.
fn header_tail(line: &str, end: usize) -> Option<usize> {
    let rest = line[end..].trim_start_matches([' ', '\t', '\r']);
    (rest.is_empty() || rest.starts_with('#')).then_some(end)
}

/// Position of the `=` that separates a key from its value, outside strings/comments.
fn find_assignment(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut index = 0;
    let mut quote: Option<u8> = None;
    while index < bytes.len() {
        let byte = bytes[index];
        match quote {
            Some(delimiter) => {
                if delimiter == b'"' && byte == b'\\' {
                    index += 2;
                    continue;
                }
                if byte == delimiter {
                    quote = None;
                }
            }
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'#' => return None,
                b'=' => return Some(index),
                _ => {}
            },
        }
        index += 1;
    }
    None
}

fn scan_value(
    line: &str,
    mut index: usize,
    line_index: usize,
    multiline: &mut Option<&'static str>,
    out: &mut Vec<Token>,
) {
    let bytes = line.as_bytes();
    while index < bytes.len() {
        match bytes[index] {
            b' ' | b'\r' => index += 1,
            b'#' => {
                push(out, line_index, index, &line[index..], TokenKind::Comment);
                return;
            }
            b'"' | b'\'' => {
                index = scan_string(line, index, line_index, multiline, out);
            }
            b'[' | b']' | b'{' | b'}' | b',' | b'.' | b'=' => {
                push(
                    out,
                    line_index,
                    index,
                    &line[index..index + 1],
                    TokenKind::Operator,
                );
                index += 1;
            }
            _ => {
                if let Some(end) = try_date(line, index) {
                    push(out, line_index, index, &line[index..end], TokenKind::Date);
                    index = end;
                } else if let Some(end) = try_number(line, index) {
                    push(out, line_index, index, &line[index..end], TokenKind::Number);
                    index = end;
                } else if let Some(end) = try_keyword(line, index) {
                    push(out, line_index, index, &line[index..end], TokenKind::Bool);
                    index = end;
                } else {
                    push(
                        out,
                        line_index,
                        index,
                        &line[index..index + 1],
                        TokenKind::Plain,
                    );
                    index += 1;
                }
            }
        }
    }
}

/// Consume a string at `index` and return the next index. Single-line strings stop at
/// the closing quote or the end of the line; triple-quoted strings may continue.
fn scan_string(
    line: &str,
    index: usize,
    line_index: usize,
    multiline: &mut Option<&'static str>,
    out: &mut Vec<Token>,
) -> usize {
    let bytes = line.as_bytes();
    let quote = bytes[index];
    let triple = bytes.len() >= index + 3 && bytes[index + 1] == quote && bytes[index + 2] == quote;

    if triple {
        let delimiter = if quote == b'"' { "\"\"\"" } else { "'''" };
        match find_multiline_close(line, index + 3, delimiter) {
            Some(close) => {
                push(
                    out,
                    line_index,
                    index,
                    &line[index..close + 3],
                    TokenKind::String,
                );
                close + 3
            }
            None => {
                push(out, line_index, index, &line[index..], TokenKind::String);
                *multiline = Some(delimiter);
                line.len()
            }
        }
    } else {
        let mut end = index + 1;
        let mut closed = false;
        while end < bytes.len() {
            if quote == b'"' && bytes[end] == b'\\' {
                end += 2;
                continue;
            }
            if bytes[end] == quote {
                end += 1;
                closed = true;
                break;
            }
            end += 1;
        }
        let end = end.min(bytes.len());
        push(out, line_index, index, &line[index..end], TokenKind::String);
        if closed { end } else { line.len() }
    }
}

/// Index of an unescaped closing delimiter at or after `from`.
fn find_multiline_close(line: &str, from: usize, delimiter: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let needle = delimiter.as_bytes();
    let mut index = from;
    while index + needle.len() <= bytes.len() {
        if &bytes[index..index + needle.len()] == needle {
            if delimiter == "\"\"\"" {
                let mut backslashes = 0;
                let mut start = index;
                while start > 0 && bytes[start - 1] == b'\\' {
                    backslashes += 1;
                    start -= 1;
                }
                if backslashes % 2 == 0 {
                    return Some(index);
                }
            } else {
                return Some(index);
            }
        }
        index += 1;
    }
    None
}

fn is_digits(bytes: &[u8], index: usize, count: usize) -> bool {
    index + count <= bytes.len() && bytes[index..index + count].iter().all(u8::is_ascii_digit)
}

fn boundary_ok(bytes: &[u8], index: usize) -> bool {
    match bytes.get(index) {
        Some(byte) => !(byte.is_ascii_alphanumeric() || *byte == b'_'),
        None => true,
    }
}

/// A TOML date, time, or date-time, including offsets.
fn try_date(line: &str, index: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    if index > 0 {
        let previous = bytes[index - 1];
        if previous.is_ascii_alphanumeric() || previous == b'_' {
            return None;
        }
    }

    let is_local_date = is_digits(bytes, index, 4)
        && bytes.get(index + 4) == Some(&b'-')
        && is_digits(bytes, index + 5, 2)
        && bytes.get(index + 7) == Some(&b'-')
        && is_digits(bytes, index + 8, 2);
    if is_local_date {
        let mut end = index + 10;
        if let Some(separator) = bytes.get(end)
            && matches!(*separator, b'T' | b't' | b' ')
            && let Some(time_end) = parse_time(bytes, end + 1)
        {
            end = parse_offset(bytes, time_end);
        }
        return Some(end);
    }

    parse_time(bytes, index).map(|end| parse_offset(bytes, end))
}

fn parse_time(bytes: &[u8], index: usize) -> Option<usize> {
    let valid = is_digits(bytes, index, 2)
        && bytes.get(index + 2) == Some(&b':')
        && is_digits(bytes, index + 3, 2)
        && bytes.get(index + 5) == Some(&b':')
        && is_digits(bytes, index + 6, 2);
    if !valid {
        return None;
    }
    let mut end = index + 8;
    if bytes.get(end) == Some(&b'.') {
        let mut digits = end + 1;
        while digits < bytes.len() && bytes[digits].is_ascii_digit() {
            digits += 1;
        }
        if digits > end + 1 {
            end = digits;
        }
    }
    Some(end)
}

fn parse_offset(bytes: &[u8], index: usize) -> usize {
    match bytes.get(index) {
        Some(b'Z' | b'z') => index + 1,
        Some(b'+' | b'-') => {
            if is_digits(bytes, index + 1, 2)
                && bytes.get(index + 3) == Some(&b':')
                && is_digits(bytes, index + 4, 2)
            {
                index + 6
            } else {
                index
            }
        }
        _ => index,
    }
}

fn try_number(line: &str, index: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    if index > 0 {
        let previous = bytes[index - 1];
        if previous.is_ascii_alphanumeric() || previous == b'_' {
            return None;
        }
    }

    let mut start = index;
    if matches!(bytes.get(start), Some(b'+' | b'-')) {
        let next = *bytes.get(start + 1)?;
        if !next.is_ascii_digit() && next != b'i' && next != b'n' {
            return None;
        }
        start += 1;
    }
    if start >= bytes.len() {
        return None;
    }

    let rest = &line[start..];
    if rest.starts_with("inf") || rest.starts_with("nan") {
        let end = start + 3;
        return boundary_ok(bytes, end).then_some(end);
    }

    if !bytes[start].is_ascii_digit() {
        return None;
    }

    if bytes[start] == b'0' && start + 1 < bytes.len() {
        match bytes[start + 1] {
            b'x' => return scan_radix(bytes, start + 2, 16),
            b'o' => return scan_radix(bytes, start + 2, 8),
            b'b' => return scan_radix(bytes, start + 2, 2),
            _ => {}
        }
    }

    let mut end = start;
    while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'_') {
        end += 1;
    }

    if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
        end += 1;
        while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'_') {
            end += 1;
        }
    }

    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut exponent = end + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        let digits_start = exponent;
        while exponent < bytes.len()
            && (bytes[exponent].is_ascii_digit() || bytes[exponent] == b'_')
        {
            exponent += 1;
        }
        if exponent > digits_start {
            end = exponent;
        }
    }

    Some(end)
}

fn scan_radix(bytes: &[u8], mut index: usize, radix: u32) -> Option<usize> {
    let start = index;
    while index < bytes.len() {
        let character = bytes[index] as char;
        if character == '_' || character.is_digit(radix) {
            index += 1;
        } else {
            break;
        }
    }
    (index > start).then_some(index)
}

fn try_keyword(line: &str, index: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    if index > 0 {
        let previous = bytes[index - 1];
        if previous.is_ascii_alphanumeric() || previous == b'_' {
            return None;
        }
    }
    for word in ["true", "false"] {
        if line[index..].starts_with(word) {
            let end = index + word.len();
            if boundary_ok(bytes, end) {
                return Some(end);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{MAX_HIGHLIGHT_LINES, TokenKind, highlight_toml};

    fn kinds(text: &str) -> Vec<(usize, usize, String, &'static str)> {
        highlight_toml(text)
            .into_iter()
            .map(|token| (token.line, token.column, token.text, token.kind.as_str()))
            .collect()
    }

    fn one(text: &str) -> (usize, usize, String, &'static str) {
        let mut tokens = kinds(text);
        assert_eq!(
            tokens.len(),
            1,
            "expected one token for {text:?}: {tokens:?}"
        );
        tokens.remove(0)
    }

    #[test]
    fn comments_run_to_end_of_line() {
        assert_eq!(one("# hello"), (0, 0, "# hello".to_string(), "comment"));
        assert_eq!(
            one("   # indented"),
            (0, 3, "# indented".to_string(), "comment")
        );
    }

    #[test]
    fn headers_cover_their_brackets_and_trailing_comment() {
        assert_eq!(one("[server]"), (0, 0, "[server]".to_string(), "header"));
        assert_eq!(
            one("  [[window_rule]]"),
            (0, 2, "[[window_rule]]".to_string(), "header")
        );
        assert_eq!(
            kinds("[[rules]] # comment"),
            vec![
                (0, 0, "[[rules]]".to_string(), "header"),
                (0, 10, "# comment".to_string(), "comment"),
            ]
        );
        assert_eq!(one("[a.b.c]"), (0, 0, "[a.b.c]".to_string(), "header"));
        assert_eq!(
            one("[quoted.\"key\"]"),
            (0, 0, "[quoted.\"key\"]".to_string(), "header")
        );
        assert_eq!(
            kinds("[unterminated"),
            vec![
                (0, 0, "[".to_string(), "operator"),
                (0, 1, "unterminated".to_string(), "plain"),
            ],
            "an unclosed bracket is a value, not a header"
        );
    }

    #[test]
    fn bracket_lines_that_are_not_table_headers_fall_through_to_values() {
        assert_eq!(
            kinds("matrix = [\n  [1, 2],\n  [3, 4],\n]"),
            vec![
                (0, 0, "matrix".to_string(), "key"),
                (0, 7, "=".to_string(), "operator"),
                (0, 9, "[".to_string(), "operator"),
                (1, 2, "[".to_string(), "operator"),
                (1, 3, "1".to_string(), "number"),
                (1, 4, ",".to_string(), "operator"),
                (1, 6, "2".to_string(), "number"),
                (1, 7, "],".to_string(), "operator"),
                (2, 2, "[".to_string(), "operator"),
                (2, 3, "3".to_string(), "number"),
                (2, 4, ",".to_string(), "operator"),
                (2, 6, "4".to_string(), "number"),
                (2, 7, "],".to_string(), "operator"),
                (3, 0, "]".to_string(), "operator"),
            ]
        );
        assert_eq!(
            kinds("[1, 2]"),
            vec![
                (0, 0, "[".to_string(), "operator"),
                (0, 1, "1".to_string(), "number"),
                (0, 2, ",".to_string(), "operator"),
                (0, 4, "2".to_string(), "number"),
                (0, 5, "]".to_string(), "operator"),
            ]
        );
        assert_eq!(
            kinds("[a] trailing"),
            vec![
                (0, 0, "[".to_string(), "operator"),
                (0, 1, "a".to_string(), "plain"),
                (0, 2, "]".to_string(), "operator"),
                (0, 4, "trailing".to_string(), "plain"),
            ]
        );
        assert_eq!(
            kinds("[[a]"),
            vec![
                (0, 0, "[[".to_string(), "operator"),
                (0, 2, "a".to_string(), "plain"),
                (0, 3, "]".to_string(), "operator"),
            ],
            "an unbalanced double bracket is a value, not a header"
        );
    }

    #[test]
    fn key_value_lines_split_key_operator_and_value() {
        assert_eq!(
            kinds("key = \"value\""),
            vec![
                (0, 0, "key".to_string(), "key"),
                (0, 4, "=".to_string(), "operator"),
                (0, 6, "\"value\"".to_string(), "string"),
            ]
        );
        assert_eq!(
            kinds("a.b.c = 1"),
            vec![
                (0, 0, "a.b.c".to_string(), "key"),
                (0, 6, "=".to_string(), "operator"),
                (0, 8, "1".to_string(), "number"),
            ]
        );
        assert_eq!(
            kinds("\"quoted key\" = 1")[0],
            (0, 0, "\"quoted key\"".to_string(), "key")
        );
    }

    #[test]
    fn strings_handle_escapes_literals_and_hashes() {
        assert_eq!(
            kinds("x = \"a\\\"b\" # tail"),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "\"a\\\"b\"".to_string(), "string"),
                (0, 11, "# tail".to_string(), "comment"),
            ]
        );
        assert_eq!(
            kinds("x = 'a#b'"),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "'a#b'".to_string(), "string"),
            ]
        );
        assert_eq!(
            kinds("x = \"# not a comment\""),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "\"# not a comment\"".to_string(), "string"),
            ]
        );
    }

    #[test]
    fn multiline_strings_continue_across_lines() {
        assert_eq!(
            kinds("title = \"\"\"\nline two\n\"\"\""),
            vec![
                (0, 0, "title".to_string(), "key"),
                (0, 6, "=".to_string(), "operator"),
                (0, 8, "\"\"\"".to_string(), "string"),
                (1, 0, "line two".to_string(), "string"),
                (2, 0, "\"\"\"".to_string(), "string"),
            ]
        );
        assert_eq!(
            kinds("x = '''\nraw \\\"\"\"\n'''"),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "'''".to_string(), "string"),
                (1, 0, "raw \\\"\"\"".to_string(), "string"),
                (2, 0, "'''".to_string(), "string"),
            ]
        );
    }

    #[test]
    fn escaped_multiline_delimiter_does_not_close_the_string() {
        assert_eq!(
            kinds("x = \"\"\"a\\\"\"\"b\nend\"\"\""),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "\"\"\"a\\\"\"\"b".to_string(), "string"),
                (1, 0, "end\"\"\"".to_string(), "string"),
            ]
        );
    }

    #[test]
    fn unterminated_strings_stop_at_end_of_line() {
        assert_eq!(
            kinds("x = \"abc"),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "\"abc".to_string(), "string"),
            ]
        );
        assert_eq!(
            kinds("y = 1\nx = \"abc"),
            vec![
                (0, 0, "y".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "1".to_string(), "number"),
                (1, 0, "x".to_string(), "key"),
                (1, 2, "=".to_string(), "operator"),
                (1, 4, "\"abc".to_string(), "string"),
            ]
        );
    }

    #[test]
    fn numbers_cover_integers_floats_radices_and_specials() {
        for (value, expected) in [
            ("1_000", "1_000"),
            ("3.14", "3.14"),
            ("1e-9", "1e-9"),
            ("1.5E+10", "1.5E+10"),
            ("0xff", "0xff"),
            ("0o17", "0o17"),
            ("0b1010", "0b1010"),
            ("+inf", "+inf"),
            ("-nan", "-nan"),
        ] {
            let tokens = highlight_toml(&format!("x = {value}"));
            assert_eq!(tokens.len(), 3, "{value}: {tokens:?}");
            assert_eq!(tokens[2].text, expected, "{value}");
            assert_eq!(tokens[2].kind, TokenKind::Number, "{value}");
            assert_eq!(tokens[2].column, 4, "{value}");
        }
    }

    #[test]
    fn booleans_need_a_word_boundary() {
        assert_eq!(
            kinds("x = true\nx = false"),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "true".to_string(), "bool"),
                (1, 0, "x".to_string(), "key"),
                (1, 2, "=".to_string(), "operator"),
                (1, 4, "false".to_string(), "bool"),
            ]
        );
        assert_eq!(
            kinds("x = trueish"),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "trueish".to_string(), "plain"),
            ]
        );
    }

    #[test]
    fn dates_cover_local_and_offset_forms() {
        for value in [
            "1979-05-27",
            "07:32:00",
            "07:32:00.999",
            "1979-05-27T07:32:00",
            "1979-05-27T07:32:00Z",
            "1979-05-27 07:32:00-07:00",
        ] {
            let tokens = highlight_toml(&format!("x = {value}"));
            assert_eq!(tokens.len(), 3, "{value}: {tokens:?}");
            assert_eq!(tokens[2].text, value, "{value}");
            assert_eq!(tokens[2].kind, TokenKind::Date, "{value}");
        }
        assert_eq!(
            kinds("x = 1979-05-27 # comment"),
            vec![
                (0, 0, "x".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "1979-05-27".to_string(), "date"),
                (0, 15, "# comment".to_string(), "comment"),
            ]
        );
    }

    #[test]
    fn inline_punctuation_is_operator() {
        assert_eq!(
            kinds("point = { x = 1, y = [2, 3] }"),
            vec![
                (0, 0, "point".to_string(), "key"),
                (0, 6, "=".to_string(), "operator"),
                (0, 8, "{".to_string(), "operator"),
                (0, 10, "x".to_string(), "plain"),
                (0, 12, "=".to_string(), "operator"),
                (0, 14, "1".to_string(), "number"),
                (0, 15, ",".to_string(), "operator"),
                (0, 17, "y".to_string(), "plain"),
                (0, 19, "=".to_string(), "operator"),
                (0, 21, "[".to_string(), "operator"),
                (0, 22, "2".to_string(), "number"),
                (0, 23, ",".to_string(), "operator"),
                (0, 25, "3".to_string(), "number"),
                (0, 26, "]".to_string(), "operator"),
                (0, 28, "}".to_string(), "operator"),
            ]
        );
    }

    #[test]
    fn tabs_and_non_ascii_fall_back_to_one_plain_line() {
        assert_eq!(
            one("\tkey = \"value\""),
            (0, 0, "\tkey = \"value\"".to_string(), "plain")
        );
        assert_eq!(
            one("title = \"héllo\""),
            (0, 0, "title = \"héllo\"".to_string(), "plain")
        );
        assert_eq!(
            kinds("a = 1\né = 2\nb = 3"),
            vec![
                (0, 0, "a".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "1".to_string(), "number"),
                (1, 0, "é = 2".to_string(), "plain"),
                (2, 0, "b".to_string(), "key"),
                (2, 2, "=".to_string(), "operator"),
                (2, 4, "3".to_string(), "number"),
            ]
        );
    }

    #[test]
    fn documents_over_the_line_cap_are_not_highlighted() {
        let at_cap = vec!["a = 1"; MAX_HIGHLIGHT_LINES].join("\n");
        assert!(!highlight_toml(&at_cap).is_empty());

        let over_cap = vec!["a = 1"; MAX_HIGHLIGHT_LINES + 1].join("\n");
        assert!(highlight_toml(&over_cap).is_empty());

        let trailing_newline = "a = 1\n".repeat(MAX_HIGHLIGHT_LINES);
        assert!(highlight_toml(&trailing_newline).is_empty());
    }

    #[test]
    fn carriage_returns_are_not_part_of_tokens() {
        let tokens = highlight_toml("a = 1\r\nb = 2\r\n");
        assert!(
            tokens.iter().all(|token| !token.text.contains('\r')),
            "{tokens:?}"
        );
        assert_eq!(
            tokens
                .iter()
                .map(|token| (
                    token.line,
                    token.column,
                    token.text.as_str(),
                    token.kind.as_str()
                ))
                .collect::<Vec<_>>(),
            vec![
                (0, 0, "a", "key"),
                (0, 2, "=", "operator"),
                (0, 4, "1", "number"),
                (1, 0, "b", "key"),
                (1, 2, "=", "operator"),
                (1, 4, "2", "number"),
            ]
        );
    }

    #[test]
    fn empty_lines_and_trailing_newlines_emit_nothing() {
        assert!(highlight_toml("").is_empty());
        assert!(highlight_toml("\n\n").is_empty());
        assert_eq!(highlight_toml("a = 1\n").len(), 3);
    }

    #[test]
    fn whitespace_only_fallback_lines_emit_nothing() {
        assert!(highlight_toml("\t").is_empty());
        assert!(highlight_toml(" \t \n\t\t").is_empty());
        assert!(highlight_toml("\u{a0}").is_empty());
        assert_eq!(
            kinds("a = 1\n\t\nb = 2"),
            vec![
                (0, 0, "a".to_string(), "key"),
                (0, 2, "=".to_string(), "operator"),
                (0, 4, "1".to_string(), "number"),
                (2, 0, "b".to_string(), "key"),
                (2, 2, "=".to_string(), "operator"),
                (2, 4, "2".to_string(), "number"),
            ]
        );
    }

    #[test]
    fn no_token_is_only_whitespace() {
        let text = "[a]\nk = \"v\"\n  # c\nn = 1\n\t\n";
        for token in highlight_toml(text) {
            assert!(
                !token.text.trim().is_empty(),
                "whitespace-only token: {token:?}"
            );
        }
    }

    #[test]
    fn columns_and_lines_are_character_offsets() {
        let tokens = highlight_toml("  key = \"v\"\n\nnext = 2");
        assert_eq!(
            tokens
                .iter()
                .map(|token| (
                    token.line,
                    token.column,
                    token.text.as_str(),
                    token.kind.as_str()
                ))
                .collect::<Vec<_>>(),
            vec![
                (0, 2, "key", "key"),
                (0, 6, "=", "operator"),
                (0, 8, "\"v\"", "string"),
                (2, 0, "next", "key"),
                (2, 5, "=", "operator"),
                (2, 7, "2", "number"),
            ]
        );
    }

    #[test]
    fn slint_adapter_preserves_fields_and_kind_names() {
        let tokens = highlight_toml("key = \"v\" # c");
        let mapped = super::to_slint_tokens(&tokens);
        assert_eq!(mapped.len(), tokens.len());
        assert_eq!((mapped[0].line, mapped[0].column), (0, 0));
        assert_eq!(mapped[0].text.as_str(), "key");
        assert_eq!(mapped[0].kind.as_str(), "key");
        assert_eq!(mapped[2].kind.as_str(), "string");
        assert_eq!((mapped[3].column, mapped[3].kind.as_str()), (10, "comment"));
    }
}
