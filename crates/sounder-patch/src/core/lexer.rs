//! The tokens of a Core program text.

use super::CoreError;

/// The kind of a token.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Kind {
    Name(String),
    Number(f32),
    /// A symbol of one or two characters, for example `;` or `<=`.
    Symbol(&'static str),
    End,
}

/// A token and its place.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Token {
    pub kind: Kind,
    pub line: usize,
    pub column: usize,
}

/// The symbols, the two-character symbols first.
const SYMBOLS: [&str; 24] = [
    "<=", ">=", "==", "!=", "&&", "||", ";", ",", "=", "(", ")", "[", "]", ".", "+", "-", "*", "/",
    "%", "<", ">", "!", "?", ":",
];

/// Split a program text into tokens. The last token is [`Kind::End`].
pub(super) fn tokens(source: &str) -> Result<Vec<Token>, CoreError> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line, mut column) = (0, 1, 1);
    while i < chars.len() {
        let c = chars[i];
        let start = (line, column);
        let token = |kind| Token {
            kind,
            line: start.0,
            column: start.1,
        };
        if c == '\n' {
            (i, line, column) = (i + 1, line + 1, 1);
        } else if c.is_whitespace() {
            (i, column) = (i + 1, column + 1);
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let end = scan(&chars, i, |c| c.is_ascii_alphanumeric() || c == '_');
            out.push(token(Kind::Name(chars[i..end].iter().collect())));
            (column, i) = (column + end - i, end);
        } else if c.is_ascii_digit()
            || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let end = number_end(&chars, i);
            let text: String = chars[i..end].iter().collect();
            let value = text.parse().map_err(|_| CoreError {
                line,
                column,
                message: format!("`{text}` is not a number"),
            })?;
            out.push(token(Kind::Number(value)));
            (column, i) = (column + end - i, end);
        } else if let Some(symbol) = SYMBOLS.iter().find(|s| {
            s.chars()
                .enumerate()
                .all(|(k, sc)| chars.get(i + k) == Some(&sc))
        }) {
            out.push(token(Kind::Symbol(symbol)));
            (column, i) = (column + symbol.len(), i + symbol.len());
        } else {
            return Err(CoreError {
                line,
                column,
                message: format!("unexpected character `{c}`"),
            });
        }
    }
    out.push(Token {
        kind: Kind::End,
        line,
        column,
    });
    Ok(out)
}

/// Give the index after the characters from `start` that `keep` accepts.
fn scan(chars: &[char], start: usize, keep: impl Fn(char) -> bool) -> usize {
    chars[start..]
        .iter()
        .position(|c| !keep(*c))
        .map_or(chars.len(), |p| start + p)
}

/// Give the index after a number: digits, a point, digits and an exponent.
fn number_end(chars: &[char], start: usize) -> usize {
    let mut end = scan(chars, start, |c| c.is_ascii_digit() || c == '.');
    if matches!(chars.get(end), Some('e' | 'E')) {
        let sign = usize::from(matches!(chars.get(end + 1), Some('+' | '-')));
        if chars.get(end + 1 + sign).is_some_and(char::is_ascii_digit) {
            end = scan(chars, end + 1 + sign, |c| c.is_ascii_digit());
        }
    }
    end
}
