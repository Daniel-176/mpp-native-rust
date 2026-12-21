//! Chat markdown, ported from mppnet-experimental `parseMarkdown` (util.ts). Same alternatives in the same order:
//! `||spoiler||`, ```code```, ``code``, `code`, ***bold italic***, **bold**, *italic*, ___underline italic___,
//! __underline__, _italic_ (closing `_` must be followed by whitespace or the end), ~~strike~~. Each needs at least
//! one character inside that is not all whitespace, none spans a line break, and a `\` in front of a token shows it
//! literally (the backslash is dropped). Emphasis and spoilers nest; code does not.

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub spoiler: bool,
}

impl Style {
    pub fn is_plain(&self) -> bool {
        *self == Style::default()
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

/// Opening delimiter, closing delimiter, how the content is styled.
const TOKENS: [(&str, &str, Kind); 11] = [
    ("||", "||", Kind::Spoiler),
    ("```", "```", Kind::Code),
    ("``", "``", Kind::Code),
    ("`", "`", Kind::Code),
    ("***", "***", Kind::BoldItalic),
    ("**", "**", Kind::Bold),
    ("*", "*", Kind::Italic),
    ("___", "___", Kind::UnderlineItalic),
    ("__", "__", Kind::Underline),
    ("_", "_", Kind::Italic),
    ("~~", "~~", Kind::Strike),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Spoiler,
    Code,
    BoldItalic,
    Bold,
    Italic,
    UnderlineItalic,
    Underline,
    Strike,
}

/// `s` starts with `open` at byte 0: find the end (exclusive) of the closing delimiter, with `.+?` semantics.
fn find_close(s: &str, open: &str, close: &str) -> Option<usize> {
    let body = &s[open.len()..];
    let mut chars = body.char_indices();
    // `.+?`: at least one character, and `.` doesn't match a line break
    let (_, first) = chars.next()?;
    if first == '\n' || first == '\r' {
        return None;
    }
    let after_first = first.len_utf8();
    let mut i = after_first;
    loop {
        if body[i..].starts_with(close) {
            let end = i + close.len();
            // `_.+?_(?:\s|$)`
            if open == "_" {
                match body[end..].chars().next() {
                    None => return Some(open.len() + end),
                    Some(c) if c.is_whitespace() => return Some(open.len() + end),
                    _ => {}
                }
            } else {
                return Some(open.len() + end);
            }
        }
        let c = body[i..].chars().next()?;
        if c == '\n' || c == '\r' {
            return None;
        }
        i += c.len_utf8();
        if i >= body.len() {
            return None;
        }
    }
}

fn token_at(s: &str) -> Option<(usize, usize, Kind, usize)> {
    // (open length, total length, kind, close length)
    for (open, close, kind) in TOKENS {
        if s.starts_with(open) {
            if let Some(end) = find_close(s, open, close) {
                return Some((open.len(), end, kind, close.len()));
            }
        }
    }
    None
}

pub fn parse(text: &str) -> Vec<Span> {
    let mut out = vec![];
    parse_into(text, Style::default(), &mut out);
    out
}

fn push(out: &mut Vec<Span>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.style == style {
            last.text.push_str(text);
            return;
        }
    }
    out.push(Span { text: text.to_string(), style });
}

fn parse_into(text: &str, style: Style, out: &mut Vec<Span>) {
    let mut plain_start = 0;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        // `\` + token: the token is shown literally
        if rest.starts_with('\\') {
            if let Some((_, end, _, _)) = token_at(&rest[1..]) {
                push(out, &text[plain_start..i], style);
                push(out, &rest[1..1 + end], style);
                i += 1 + end;
                plain_start = i;
                continue;
            }
        }
        if let Some((open, end, kind, close)) = token_at(rest) {
            let inner = &rest[open..end - close];
            if inner.trim().is_empty() {
                // nothing to style: the match stays as typed
                i += rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                continue;
            }
            push(out, &text[plain_start..i], style);
            let mut s = style;
            match kind {
                Kind::Code => {
                    s.code = true;
                    push(out, inner.trim_matches(|c| c == '\n'), s);
                }
                Kind::Spoiler => {
                    s.spoiler = true;
                    parse_into(inner, s, out);
                }
                Kind::BoldItalic => {
                    s.bold = true;
                    s.italic = true;
                    parse_into(inner, s, out);
                }
                Kind::Bold => {
                    s.bold = true;
                    parse_into(inner, s, out);
                }
                Kind::Italic => {
                    s.italic = true;
                    parse_into(inner, s, out);
                }
                Kind::UnderlineItalic => {
                    s.underline = true;
                    s.italic = true;
                    parse_into(inner, s, out);
                }
                Kind::Underline => {
                    s.underline = true;
                    parse_into(inner, s, out);
                }
                Kind::Strike => {
                    s.strike = true;
                    parse_into(inner, s, out);
                }
            }
            i += end;
            plain_start = i;
            continue;
        }
        i += rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    push(out, &text[plain_start..], style);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(s: &str) -> Vec<(String, Style)> {
        parse(s).into_iter().map(|x| (x.text, x.style)).collect()
    }

    #[test]
    fn plain_text_is_untouched() {
        assert_eq!(flat("hello world"), vec![("hello world".into(), Style::default())]);
        assert!(parse("").is_empty());
    }

    #[test]
    fn bold_italic_and_nesting() {
        let v = flat("a **b *c* d** e");
        assert_eq!(v[0].0, "a ");
        assert!(v[1].1.bold && !v[1].1.italic && v[1].0 == "b ");
        assert!(v[2].1.bold && v[2].1.italic && v[2].0 == "c");
        assert!(v[3].1.bold && !v[3].1.italic && v[3].0 == " d");
        assert_eq!(v[4], (" e".into(), Style::default()));
    }

    #[test]
    fn code_is_literal_and_spoiler_nests() {
        let v = flat("`**x**` ||hi *there*||");
        assert!(v[0].1.code && v[0].0 == "**x**");
        assert!(v[2].1.spoiler && v[2].0 == "hi ");
        assert!(v[3].1.spoiler && v[3].1.italic);
    }

    #[test]
    fn underscore_italic_needs_trailing_space() {
        assert!(flat("snake_case_name")[0].1.is_plain());
        assert!(flat("_hi_ there")[0].1.italic);
    }

    #[test]
    fn escapes_empty_and_unclosed() {
        assert_eq!(flat("\\**no**")[0].0, "**no**");
        assert!(flat("** **")[0].1.is_plain());
        assert!(flat("**unclosed")[0].1.is_plain());
        assert!(flat("a ~~gone~~")[1].1.strike);
        assert!(flat("a\n**b\nc**")[0].1.is_plain());
    }
}
