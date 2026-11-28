//! An instrument file (`.node`) as a tree: its declarations, its voice and its sound code.

use super::lexer::{lex, Tok, Token};
use crate::error::Diag;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64, Pos),
    Name(String, Pos),
    Unary(UnOp, Box<Expr>, Pos),
    Binary(BinOp, Box<Expr>, Box<Expr>, Pos),
    Call(String, Vec<Expr>, Pos),
    /// `object.method(args)`; `object.property` has `None` for its arguments.
    Method(String, String, Option<Vec<Expr>>, Pos),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>, Pos),
}

impl Expr {
    pub fn pos(&self) -> Pos {
        match self {
            Expr::Num(_, p)
            | Expr::Name(_, p)
            | Expr::Unary(_, _, p)
            | Expr::Binary(_, _, _, p)
            | Expr::Call(_, _, p)
            | Expr::Method(_, _, _, p)
            | Expr::Cond(_, _, _, p) => *p,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjKind {
    Delay,
    Filter,
    Env,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Var(String, Expr, Pos),
    Let(String, Expr, Pos),
    Assign(String, Expr, Pos),
    If(Expr, Vec<Stmt>, Vec<Stmt>, Pos),
    End(Pos),
    Expr(Expr, Pos),
    /// `delay buf 2` (seconds), `filter f`, `env e`.
    Object(ObjKind, String, f64, Pos),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub pos: Pos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InKind {
    Notes,
    Audio,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KnobDecl {
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub unit: Option<String>,
    pub pos: Pos,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TakeDecl {
    pub name: String,
    pub path: String,
    pub pos: Pos,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodeAst {
    pub input: Option<(InKind, Pos)>,
    pub output: Option<Pos>,
    pub knobs: Vec<KnobDecl>,
    pub voices: Option<(usize, Pos)>,
    pub takes: Vec<TakeDecl>,
    pub voice: Option<Block>,
    pub process: Option<Block>,
}

pub const MAX_VOICES: usize = 64;

pub fn parse_node(src: &str) -> Result<NodeAst, Diag> {
    let tokens = lex(src)?;
    let mut p = Parser { tokens, at: 0 };
    p.node()
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn pos(&self) -> Pos {
        let t = self.peek();
        Pos { line: t.line, col: t.col }
    }

    fn next(&mut self) -> Token {
        let t = self.tokens[self.at].clone();
        if !matches!(t.tok, Tok::Eof) {
            self.at += 1;
        }
        t
    }

    fn fail<T>(&self, message: impl Into<String>) -> Result<T, Diag> {
        let p = self.pos();
        Err(Diag::at("", p.line, p.col, message))
    }

    fn is_sym(&self, s: &str) -> bool {
        matches!(&self.peek().tok, Tok::Sym(x) if *x == s)
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(&self.peek().tok, Tok::Ident(x) if x == w)
    }

    fn eat_sym(&mut self, s: &str) -> bool {
        if self.is_sym(s) {
            self.next();
            true
        } else {
            false
        }
    }

    fn expect_sym(&mut self, s: &str, what: &str) -> Result<(), Diag> {
        if self.eat_sym(s) {
            Ok(())
        } else {
            self.fail(format!("expected `{s}` {what}, found {}", describe(&self.peek().tok)))
        }
    }

    fn ident(&mut self, what: &str) -> Result<String, Diag> {
        match self.peek().tok.clone() {
            Tok::Ident(name) => {
                self.next();
                Ok(name)
            }
            other => self.fail(format!("expected {what}, found {}", describe(&other))),
        }
    }

    fn number(&mut self, what: &str) -> Result<f64, Diag> {
        let negative = self.eat_sym("-");
        match self.peek().tok.clone() {
            Tok::Num(v) => {
                self.next();
                Ok(if negative { -v } else { v })
            }
            other => self.fail(format!("expected {what} (a number), found {}", describe(&other))),
        }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().tok, Tok::Newline) {
            self.next();
        }
    }

    fn end_of_line(&mut self) -> Result<(), Diag> {
        match self.peek().tok {
            Tok::Newline => {
                self.next();
                Ok(())
            }
            Tok::Eof => Ok(()),
            Tok::Sym("}") => Ok(()),
            ref other => {
                let d = describe(other);
                self.fail(format!("expected the end of the line, found {d}: one statement a line"))
            }
        }
    }

    fn node(&mut self) -> Result<NodeAst, Diag> {
        let mut node = NodeAst::default();
        loop {
            self.skip_newlines();
            let pos = self.pos();
            let word = match self.peek().tok.clone() {
                Tok::Eof => break,
                Tok::Ident(w) => w,
                other => {
                    return self.fail(format!(
                        "expected a declaration (`in`, `out`, `knob`, `voices`, `take`) or a block (`voice {{ }}`, \
                         `process {{ }}`), found {}",
                        describe(&other)
                    ))
                }
            };
            self.next();
            let twice = |what: &str| Err(Diag::at("", pos.line, pos.col, format!("`{what}` is declared twice")));
            match word.as_str() {
                "in" => {
                    if node.input.is_some() {
                        return twice("in");
                    }
                    let kind = match self.ident("`notes` or `audio`")?.as_str() {
                        "notes" => InKind::Notes,
                        "audio" => InKind::Audio,
                        other => {
                            return Err(Diag::at(
                                "",
                                pos.line,
                                pos.col + 3,
                                format!("an input is `in notes` (it plays notes) or `in audio` (it takes sound), not `{other}`"),
                            ))
                        }
                    };
                    node.input = Some((kind, pos));
                }
                "out" => {
                    if node.output.is_some() {
                        return twice("out");
                    }
                    let what = self.ident("`audio`")?;
                    if what != "audio" {
                        return Err(Diag::at("", pos.line, pos.col + 4, format!("an output is `out audio`, not `{what}`")));
                    }
                    node.output = Some(pos);
                }
                "knob" => {
                    let name = self.ident("the knob's name")?;
                    let min = self.number("its lowest value")?;
                    self.expect_sym("..", "between the lowest and the highest value, as in `knob cutoff 20 .. 20000 = 1000`")?;
                    let max = self.number("its highest value")?;
                    self.expect_sym("=", "before the value it starts at")?;
                    let default = self.number("the value it starts at")?;
                    let unit = match self.peek().tok.clone() {
                        Tok::Ident(u) => {
                            self.next();
                            Some(u)
                        }
                        _ => None,
                    };
                    if !(min < max) {
                        return Err(Diag::at("", pos.line, pos.col, format!("knob `{name}`: its lowest value must be below its highest")));
                    }
                    if default < min || default > max {
                        return Err(Diag::at("", pos.line, pos.col, format!("knob `{name}` starts at {default}, outside {min} .. {max}")));
                    }
                    if node.knobs.iter().any(|k| k.name == name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("knob `{name}` is declared twice")));
                    }
                    node.knobs.push(KnobDecl { name, min, max, default, unit, pos });
                }
                "voices" => {
                    if node.voices.is_some() {
                        return twice("voices");
                    }
                    let n = self.number("how many notes it plays at once")?;
                    if n < 1.0 || n.fract() != 0.0 || n > MAX_VOICES as f64 {
                        return Err(Diag::at("", pos.line, pos.col, format!("`voices` is a whole number from 1 to {MAX_VOICES}")));
                    }
                    node.voices = Some((n as usize, pos));
                }
                "take" => {
                    let name = self.ident("the take's name")?;
                    let path = match self.peek().tok.clone() {
                        Tok::Str(s) => {
                            self.next();
                            s
                        }
                        other => {
                            return self.fail(format!(
                                "expected the take's file, as in `take voice \"takes/voice.wav\"`, found {}",
                                describe(&other)
                            ))
                        }
                    };
                    if node.takes.iter().any(|t| t.name == name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("take `{name}` is declared twice")));
                    }
                    node.takes.push(TakeDecl { name, path, pos });
                }
                "voice" | "process" => {
                    let block = self.block()?;
                    let slot = if word == "voice" { &mut node.voice } else { &mut node.process };
                    if slot.is_some() {
                        return twice(&word);
                    }
                    *slot = Some(Block { stmts: block, pos });
                }
                other => {
                    return Err(Diag::at(
                        "",
                        pos.line,
                        pos.col,
                        format!(
                            "`{other}` is not a declaration: a node is made of `in`, `out`, `knob`, `voices`, `take`, \
                             `voice {{ }}` and `process {{ }}`"
                        ),
                    ))
                }
            }
            self.end_of_line()?;
        }
        Ok(node)
    }

    fn block(&mut self) -> Result<Vec<Stmt>, Diag> {
        self.expect_sym("{", "to open the block")?;
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            if self.eat_sym("}") {
                return Ok(stmts);
            }
            if matches!(self.peek().tok, Tok::Eof) {
                return self.fail("this block is never closed: it needs a `}`");
            }
            stmts.push(self.stmt()?);
            self.end_of_line()?;
        }
    }

    fn stmt(&mut self) -> Result<Stmt, Diag> {
        let pos = self.pos();
        let word = match self.peek().tok.clone() {
            Tok::Ident(w) => w,
            other => return self.fail(format!("expected a statement, found {}", describe(&other))),
        };
        match word.as_str() {
            "var" | "let" => {
                self.next();
                let name = self.ident("a name")?;
                self.expect_sym("=", &format!("after `{word} {name}`: it needs a starting value"))?;
                let e = self.expr()?;
                Ok(if word == "var" { Stmt::Var(name, e, pos) } else { Stmt::Let(name, e, pos) })
            }
            "if" => self.if_stmt(),
            "end" => {
                self.next();
                Ok(Stmt::End(pos))
            }
            "delay" | "filter" | "env" => {
                self.next();
                let name = self.ident(&format!("the {word}'s name"))?;
                let kind = match word.as_str() {
                    "delay" => ObjKind::Delay,
                    "filter" => ObjKind::Filter,
                    _ => ObjKind::Env,
                };
                let size = if kind == ObjKind::Delay {
                    let s = self.number("its longest delay in seconds, as in `delay buf 2`")?;
                    if !(s > 0.0 && s <= 60.0) {
                        return Err(Diag::at("", pos.line, pos.col, "a delay holds more than 0 and at most 60 seconds"));
                    }
                    s
                } else {
                    0.0
                };
                Ok(Stmt::Object(kind, name, size, pos))
            }
            _ => {
                if matches!(self.tokens.get(self.at + 1).map(|t| &t.tok), Some(Tok::Sym("="))) {
                    self.next();
                    self.next();
                    let e = self.expr()?;
                    return Ok(Stmt::Assign(word, e, pos));
                }
                let e = self.expr()?;
                if !matches!(e, Expr::Method(_, _, Some(_), _)) {
                    return Err(Diag::at(
                        "",
                        pos.line,
                        pos.col,
                        "a statement is `name = value`, `var`, `let`, `if`, `end`, or a call such as `buf.write(x)`; this value is not used",
                    ));
                }
                Ok(Stmt::Expr(e, pos))
            }
        }
    }

    fn if_stmt(&mut self) -> Result<Stmt, Diag> {
        let pos = self.pos();
        self.next(); // if
        let cond = self.expr()?;
        let then = self.block()?;
        // `else` may come on the next line.
        let save = self.at;
        self.skip_newlines();
        if self.is_word("else") {
            self.next();
            let other = if self.is_word("if") { vec![self.if_stmt()?] } else { self.block()? };
            return Ok(Stmt::If(cond, then, other, pos));
        }
        self.at = save;
        Ok(Stmt::If(cond, then, Vec::new(), pos))
    }

    fn expr(&mut self) -> Result<Expr, Diag> {
        let cond = self.or()?;
        if self.is_sym("?") {
            let pos = self.pos();
            self.next();
            self.skip_newlines();
            let a = self.expr()?;
            self.skip_newlines();
            self.expect_sym(":", "after the value for when it is true")?;
            self.skip_newlines();
            let b = self.expr()?;
            return Ok(Expr::Cond(Box::new(cond), Box::new(a), Box::new(b), pos));
        }
        Ok(cond)
    }

    fn binary(&mut self, ops: &[(&'static str, BinOp)], next: fn(&mut Self) -> Result<Expr, Diag>, once: bool) -> Result<Expr, Diag> {
        let mut left = next(self)?;
        loop {
            let Some((_, op)) = ops.iter().find(|(s, _)| self.is_sym(s)) else { return Ok(left) };
            let pos = self.pos();
            self.next();
            self.skip_newlines();
            let right = next(self)?;
            left = Expr::Binary(*op, Box::new(left), Box::new(right), pos);
            if once && ops.iter().any(|(s, _)| self.is_sym(s)) {
                return self.fail("comparisons do not chain: write `a < b && b < c`");
            }
        }
    }

    fn or(&mut self) -> Result<Expr, Diag> {
        self.binary(&[("||", BinOp::Or)], Self::and, false)
    }

    fn and(&mut self) -> Result<Expr, Diag> {
        self.binary(&[("&&", BinOp::And)], Self::compare, false)
    }

    fn compare(&mut self) -> Result<Expr, Diag> {
        self.binary(
            &[("<=", BinOp::Le), (">=", BinOp::Ge), ("==", BinOp::Eq), ("!=", BinOp::Ne), ("<", BinOp::Lt), (">", BinOp::Gt)],
            Self::sum,
            true,
        )
    }

    fn sum(&mut self) -> Result<Expr, Diag> {
        self.binary(&[("+", BinOp::Add), ("-", BinOp::Sub)], Self::product, false)
    }

    fn product(&mut self) -> Result<Expr, Diag> {
        self.binary(&[("*", BinOp::Mul), ("/", BinOp::Div), ("%", BinOp::Mod)], Self::unary, false)
    }

    fn unary(&mut self) -> Result<Expr, Diag> {
        let pos = self.pos();
        if self.eat_sym("-") {
            return Ok(Expr::Unary(UnOp::Neg, Box::new(self.unary()?), pos));
        }
        if self.eat_sym("!") {
            return Ok(Expr::Unary(UnOp::Not, Box::new(self.unary()?), pos));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, Diag> {
        let pos = self.pos();
        match self.peek().tok.clone() {
            Tok::Num(v) => {
                self.next();
                Ok(Expr::Num(v, pos))
            }
            Tok::Sym("(") => {
                self.next();
                let e = self.expr()?;
                self.expect_sym(")", "to close the parenthesis")?;
                Ok(e)
            }
            Tok::Ident(name) => {
                self.next();
                if self.is_sym("(") {
                    let args = self.args()?;
                    return Ok(Expr::Call(name, args, pos));
                }
                if self.eat_sym(".") {
                    let member = self.ident("a method or property after `.`")?;
                    let args = if self.is_sym("(") { Some(self.args()?) } else { None };
                    return Ok(Expr::Method(name, member, args, pos));
                }
                Ok(Expr::Name(name, pos))
            }
            other => self.fail(format!("expected a value, found {}", describe(&other))),
        }
    }

    fn args(&mut self) -> Result<Vec<Expr>, Diag> {
        self.expect_sym("(", "")?;
        let mut args = Vec::new();
        if self.eat_sym(")") {
            return Ok(args);
        }
        loop {
            args.push(self.expr()?);
            if self.eat_sym(")") {
                return Ok(args);
            }
            self.expect_sym(",", "between the arguments")?;
        }
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Num(v) => format!("the number {v}"),
        Tok::Ident(w) => format!("`{w}`"),
        Tok::Str(s) => format!("the text \"{s}\""),
        Tok::Sym(s) => format!("`{s}`"),
        Tok::Newline => "the end of the line".into(),
        Tok::Eof => "the end of the file".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_node() {
        let n = parse_node(
            "in notes\nout audio\nknob cutoff 20 .. 20000 = 1200 hz\nknob gain -24 .. 6 = 0\nvoices 4\n\
             take kick \"takes/kick.wav\"\n\
             voice {\n  var ph = 0\n  env e\n  ph = wrap(ph + freq / rate)\n  out = saw(ph) * e.adsr(0.01, 0.1, 0.5, 0.2)\n}\n\
             process {\n  filter f\n  out = f.lp(voices, cutoff, 0.7)\n  if out > 1 { out = 1 } else if out < -1 {\n out = -1\n }\n}\n",
        )
        .unwrap();
        assert_eq!(n.input.unwrap().0, InKind::Notes);
        assert_eq!(n.knobs.len(), 2);
        assert_eq!(n.knobs[1].min, -24.0);
        assert_eq!(n.knobs[0].unit.as_deref(), Some("hz"));
        assert_eq!(n.voices.unwrap().0, 4);
        assert_eq!(n.takes[0].path, "takes/kick.wav");
        assert_eq!(n.voice.as_ref().unwrap().stmts.len(), 4);
        assert!(matches!(n.process.as_ref().unwrap().stmts[2], Stmt::If(_, _, ref e, _) if e.len() == 1));
    }

    #[test]
    fn precedence() {
        let n = parse_node("process {\n out = 1 + 2 * 3 < 4 ? -x : y\n}").unwrap();
        let Stmt::Assign(_, Expr::Cond(c, a, _, _), _) = &n.process.unwrap().stmts[0] else { panic!() };
        assert!(
            matches!(**c, Expr::Binary(BinOp::Lt, ref l, _, _) if matches!(**l, Expr::Binary(BinOp::Add, _, ref r, _) if matches!(**r, Expr::Binary(BinOp::Mul, ..))))
        );
        assert!(matches!(**a, Expr::Unary(UnOp::Neg, ..)));
    }

    #[test]
    fn mistakes_say_where_and_what() {
        let e = parse_node("out audio\nknob q 1 .. 0 = 0.5").unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.message.contains("lowest value must be below"));
        let e = parse_node("process {\n out = 1\n").unwrap_err();
        assert!(e.message.contains("never closed"));
        let e = parse_node("sound {\n}").unwrap_err();
        assert!(e.message.contains("not a declaration"));
        let e = parse_node("process {\n x + 1\n}").unwrap_err();
        assert!(e.message.contains("not used"));
        let e = parse_node("process {\n out = a < b < c\n}").unwrap_err();
        assert!(e.message.contains("do not chain"));
        let e = parse_node("voices 100").unwrap_err();
        assert!(e.message.contains("1 to 64"));
    }
}
