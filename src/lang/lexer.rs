//! The instrument language's words. Line breaks end statements, except inside parentheses and
//! brackets.

use crate::error::Diag;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Num(f64),
    Ident(String),
    Str(String),
    Sym(&'static str),
    Newline,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub line: usize,
    pub col: usize,
}

const SYMBOLS: [&str; 32] = [
    "..", "->", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "{", "}", "(", ")", "[", "]", ",", ".", "=", "<", ">", "+",
    "-", "*", "/", "%", "!", "?", ":", "|",
];

pub fn lex(src: &str) -> Result<Vec<Token>, Diag> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line, mut col) = (0usize, 1usize, 1usize);
    let mut depth = 0i32; // parentheses and brackets: no line breaks inside
    while i < chars.len() {
        let c = chars[i];
        let (tl, tc) = (line, col);
        if c == '\n' {
            if depth == 0 && !matches!(out.last(), Some(Token { tok: Tok::Newline, .. }) | None) {
                out.push(Token { tok: Tok::Newline, line: tl, col: tc });
            }
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            col += 1;
            continue;
        }
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
                col += 1;
            }
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '-' || chars[j] == '+') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let text: String = chars[start..i].iter().collect();
            if i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '_') {
                return Err(Diag::at("", tl, tc, format!("`{text}{}` is not a number (write units as a comment)", chars[i])));
            }
            let value: f64 = text.parse().map_err(|_| Diag::at("", tl, tc, format!("`{text}` is not a number")))?;
            col += i - start;
            out.push(Token { tok: Tok::Num(value), line: tl, col: tc });
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            col += i - start;
            out.push(Token { tok: Tok::Ident(chars[start..i].iter().collect()), line: tl, col: tc });
            continue;
        }
        if c == '"' {
            let mut text = String::new();
            i += 1;
            col += 1;
            loop {
                if i >= chars.len() || chars[i] == '\n' {
                    return Err(Diag::at("", tl, tc, "a text that is never closed: it needs a `\"` on the same line"));
                }
                let ch = chars[i];
                i += 1;
                col += 1;
                if ch == '"' {
                    break;
                }
                if ch == '\\' && i < chars.len() && (chars[i] == '"' || chars[i] == '\\') {
                    text.push(chars[i]);
                    i += 1;
                    col += 1;
                } else {
                    text.push(ch);
                }
            }
            out.push(Token { tok: Tok::Str(text), line: tl, col: tc });
            continue;
        }
        let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let Some(sym) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) else {
            return Err(Diag::at("", tl, tc, format!("`{c}` has no meaning here")));
        };
        match *sym {
            "(" | "[" => depth += 1,
            ")" | "]" => depth -= 1,
            _ => {}
        }
        i += sym.len();
        col += sym.len();
        out.push(Token { tok: Tok::Sym(sym), line: tl, col: tc });
    }
    if !matches!(out.last(), Some(Token { tok: Tok::Newline, .. }) | None) {
        out.push(Token { tok: Tok::Newline, line, col });
    }
    out.push(Token { tok: Tok::Eof, line, col });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src).unwrap().into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn words_numbers_symbols() {
        assert_eq!(
            toks("knob q 0.1 .. 10 = 0.7 # resonance\n"),
            vec![
                Tok::Ident("knob".into()),
                Tok::Ident("q".into()),
                Tok::Num(0.1),
                Tok::Sym(".."),
                Tok::Num(10.0),
                Tok::Sym("="),
                Tok::Num(0.7),
                Tok::Newline,
                Tok::Eof
            ]
        );
        assert_eq!(toks("1e-3 2.5e2")[..2], [Tok::Num(0.001), Tok::Num(250.0)]);
        assert_eq!(toks("a<=b")[1], Tok::Sym("<="));
        assert_eq!(toks("x[2] += 1")[1..6], [Tok::Sym("["), Tok::Num(2.0), Tok::Sym("]"), Tok::Sym("+="), Tok::Num(1.0)]);
    }

    #[test]
    fn line_breaks_end_statements_but_not_inside_parentheses() {
        let t = toks("x = min(a,\n b)\n\n\ny = 1");
        assert_eq!(t.iter().filter(|t| **t == Tok::Newline).count(), 2);
        let t = toks("let t = [1,\n 2]\n");
        assert_eq!(t.iter().filter(|t| **t == Tok::Newline).count(), 1);
    }

    #[test]
    fn mistakes_say_where() {
        let e = lex("x = 1\ny = 3hz").unwrap_err();
        assert_eq!((e.line, e.col), (2, 5));
        assert!(lex("x = @").unwrap_err().message.contains("`@`"));
        assert!(lex("sound t \"a.wav").is_err());
    }
}
