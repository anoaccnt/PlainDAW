//! An instrument file (`.node`) as a tree: its declarations, its voice and its sound code.

use super::lexer::{lex, Tok, Token};
use crate::error::{did_you_mean, Diag};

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

impl BinOp {
    /// Every one, in order.
    pub const ALL: [BinOp; 13] = [
        BinOp::Add,
        BinOp::Sub,
        BinOp::Mul,
        BinOp::Div,
        BinOp::Mod,
        BinOp::Lt,
        BinOp::Le,
        BinOp::Gt,
        BinOp::Ge,
        BinOp::Eq,
        BinOp::Ne,
        BinOp::And,
        BinOp::Or,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64, Pos),
    Name(String, Pos),
    /// `name[index]`: a place in an array.
    Index(String, Box<Expr>, Pos),
    /// `[a, b, c]`: the values an array starts with.
    List(Vec<Expr>, Pos),
    Unary(UnOp, Box<Expr>, Pos),
    Binary(BinOp, Box<Expr>, Box<Expr>, Pos),
    Call(String, Vec<Expr>, Pos),
    /// `object.method(args)`, `object[i].method(args)`; `object.property` has `None` for its
    /// arguments.
    Method {
        obj: String,
        index: Option<Box<Expr>>,
        name: String,
        args: Option<Vec<Expr>>,
        pos: Pos,
    },
    Cond(Box<Expr>, Box<Expr>, Box<Expr>, Pos),
}

impl Expr {
    pub fn pos(&self) -> Pos {
        match self {
            Expr::Num(_, p)
            | Expr::Name(_, p)
            | Expr::Index(_, _, p)
            | Expr::List(_, p)
            | Expr::Unary(_, _, p)
            | Expr::Binary(_, _, _, p)
            | Expr::Call(_, _, p)
            | Expr::Method { pos: p, .. }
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
    /// `var x = 0`; `var x[8] = 0` (with its size); `var x = [1, 2, 3]`.
    Var(String, Option<Expr>, Expr, Pos),
    Let(String, Expr, Pos),
    /// `x = v`, `x[i] = v`, and with an operator `x += v`, `x[i] *= v`, …
    Assign {
        name: String,
        index: Option<Expr>,
        op: Option<BinOp>,
        value: Expr,
        pos: Pos,
    },
    If(Expr, Vec<Stmt>, Vec<Stmt>, Pos),
    /// `for i in a .. b { }`: both ends included.
    For(String, Expr, Expr, Vec<Stmt>, Pos),
    /// `while CONDITION { }`.
    While(Expr, Vec<Stmt>, Pos),
    Break(Pos),
    Continue(Pos),
    End(Pos),
    Expr(Expr, Pos),
    /// `delay buf 2` (seconds), `filter f`, `env e`; several with a count: `filter f[4]`.
    Object(ObjKind, String, Option<Expr>, f64, Pos),
    /// One of the node's own objects: `allpass ap`, or several, `allpass ap[4]` (its kind, its
    /// name, how many).
    Instance(String, String, Option<Expr>, Pos),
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
    /// Where the value it starts at is written (the window rewrites it there).
    pub start: Pos,
    /// A knob that only takes these values: min, min + step, … up to max.
    pub step: Option<f64>,
    /// A knob of named choices (`knob wave sine | saw | square = saw`): the code sees 0, 1, 2 …
    /// (min 0, max the last, step 1); commands and the window use the names.
    pub choices: Vec<String>,
}

impl KnobDecl {
    /// The choice a value is, for a knob of choices.
    pub fn choice(&self, v: f64) -> Option<&str> {
        self.choices.get(v.round().clamp(0.0, self.choices.len().saturating_sub(1) as f64) as usize).map(|s| s.as_str())
    }

    /// The value on a step nearest to `v`, in the knob's range.
    pub fn snapped(&self, v: f64) -> f64 {
        let v = v.clamp(self.min, self.max);
        match self.step {
            Some(s) => (self.min + ((v - self.min) / s).round() * s).clamp(self.min, self.max),
            None => v,
        }
    }

    /// Whether `v` is one of the values a stepped knob takes.
    pub fn on_step(&self, v: f64) -> bool {
        self.step.is_none_or(|s| {
            let k = (v - self.min) / s;
            (k - k.round()).abs() < 1e-6
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SoundDecl {
    pub name: String,
    /// Its file, or (`sound piano ["a.wav", "b.wav"]`) its files, in order.
    pub paths: Vec<String>,
    /// Declared as several (a list), read as `NAME[k]`.
    pub array: bool,
    pub pos: Pos,
}

/// `side key`: a second input, which the graph feeds as `kick -> comp.key`.
#[derive(Debug, Clone, PartialEq)]
pub struct SideDecl {
    pub name: String,
    pub pos: Pos,
}

/// `fn soft(x) = x / (1 + abs(x))`, or with a body, `fn f(x) {\n let y = x * 2\n y + 1\n}`: a
/// function of the node's own, written out where it is used.
#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<String>,
    /// The `let`s of a body, in order.
    pub lets: Vec<(String, Expr, Pos)>,
    pub body: Expr,
    pub pos: Pos,
    /// The library it comes from (`use`), when not the node's own file.
    pub file: Option<String>,
}

/// `object allpass {\n delay d 0.1\n fn run(x, t, g) {\n …\n }\n}`: a kind of state of the
/// node's own, as `filter` is a built-in one. Each one declared in a block (`allpass ap[4]`) has
/// its own state; its methods are written out where they are called.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectDecl {
    pub name: String,
    /// Its state: `var`s, arrays, `delay`, `filter`, `env`, and objects of other kinds.
    pub state: Vec<Stmt>,
    pub methods: Vec<MethodDecl>,
    pub pos: Pos,
    pub file: Option<String>,
}

/// A method: statements that may set its object's state, then, on its last line, what it gives
/// (0 when that is not a value).
#[derive(Debug, Clone, PartialEq)]
pub struct MethodDecl {
    pub name: String,
    pub params: Vec<String>,
    pub body: Vec<Stmt>,
    pub value: Option<Expr>,
    pub pos: Pos,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodeAst {
    pub input: Option<(InKind, Pos)>,
    pub output: Option<Pos>,
    pub knobs: Vec<KnobDecl>,
    /// Values of each note's own (`expression press 0 .. 1 = 0`): commands to one note set them.
    pub exprs: Vec<KnobDecl>,
    pub voices: Option<(usize, Pos)>,
    pub sounds: Vec<SoundDecl>,
    pub sides: Vec<SideDecl>,
    pub fns: Vec<FnDecl>,
    pub objects: Vec<ObjectDecl>,
    /// The libraries it uses (`use "lib/reverb.lib"`): files of `fn`s and `object`s.
    pub uses: Vec<(String, Pos)>,
    pub legato: Option<Pos>,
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
                        "expected a declaration (`in`, `out`, `knob`, `expression`, `voices`, `sound`, `side`, `legato`, `fn`, `object`, `use`) or a block \
                         (`voice {{ }}`, `process {{ }}`), found {}",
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
                "knob" if matches!(self.tokens.get(self.at + 1).map(|t| &t.tok), Some(Tok::Ident(_))) => {
                    // knob NAME CHOICE | CHOICE … = CHOICE
                    let name = self.ident("the knob's name")?;
                    let mut choices = vec![self.ident("its first choice")?];
                    while self.eat_sym("|") {
                        let c = self.ident("a choice (a name)")?;
                        if choices.contains(&c) {
                            return Err(Diag::at("", pos.line, pos.col, format!("knob `{name}`: `{c}` is one of its choices twice")));
                        }
                        choices.push(c);
                    }
                    if choices.len() < 2 {
                        return self.fail(format!(
                            "expected `|` and another choice: a knob of choices has two or more, as in `knob {name} {} | saw = saw`, found {}",
                            choices[0],
                            describe(&self.peek().tok)
                        ));
                    }
                    self.expect_sym("=", "before the choice it starts at")?;
                    let start = Pos { line: self.peek().line, col: self.peek().col };
                    let first = self.ident("the choice it starts at")?;
                    let Some(default) = choices.iter().position(|c| *c == first) else {
                        return Err(Diag::at(
                            "",
                            start.line,
                            start.col,
                            format!(
                                "knob `{name}` starts at `{first}`, which is not one of its choices ({}).{}",
                                choices.join(", "),
                                did_you_mean(&first, choices.iter().map(|c| c.as_str()))
                            ),
                        ));
                    };
                    if node.knobs.iter().chain(&node.exprs).any(|k| k.name == name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("`{name}` is declared twice")));
                    }
                    let max = (choices.len() - 1) as f64;
                    node.knobs.push(KnobDecl {
                        name,
                        min: 0.0,
                        max,
                        default: default as f64,
                        unit: None,
                        pos,
                        start,
                        step: Some(1.0),
                        choices,
                    });
                }
                "knob" | "expression" => {
                    let name = self.ident(&format!("the {word}'s name"))?;
                    if word == "expression" && matches!(self.peek().tok, Tok::Ident(_)) {
                        return self
                            .fail("an expression is a range of numbers, as in `expression press 0 .. 1 = 0`: choices are for knobs");
                    }
                    let min = self.number("its lowest value")?;
                    self.expect_sym("..", "between the lowest and the highest value, as in `knob cutoff 20 .. 20000 = 1000`")?;
                    let max = self.number("its highest value")?;
                    self.expect_sym("=", "before the value it starts at")?;
                    let start = Pos { line: self.peek().line, col: self.peek().col };
                    let default = self.number("the value it starts at")?;
                    let unit = match self.peek().tok.clone() {
                        Tok::Ident(u) if u != "step" => {
                            self.next();
                            Some(u)
                        }
                        _ => None,
                    };
                    let step = if self.is_word("step") {
                        if word == "expression" {
                            return self.fail("steps are for knobs: an expression takes any value in its range");
                        }
                        self.next();
                        let s = self.number("the step")?;
                        let steps = (max - min) / s;
                        if !(s > 0.0) || (steps - steps.round()).abs() > 1e-6 {
                            return Err(Diag::at(
                                "",
                                pos.line,
                                pos.col,
                                format!("knob `{name}`: steps of {s} from {min} do not land on {max}"),
                            ));
                        }
                        let k = (default - min) / s;
                        if (k - k.round()).abs() > 1e-6 {
                            return Err(Diag::at(
                                "",
                                start.line,
                                start.col,
                                format!("knob `{name}` starts at {default}, between its steps of {s} from {min}"),
                            ));
                        }
                        Some(s)
                    } else {
                        None
                    };
                    if !(min < max) {
                        return Err(Diag::at(
                            "",
                            pos.line,
                            pos.col,
                            format!("{word} `{name}`: its lowest value must be below its highest"),
                        ));
                    }
                    if default < min || default > max {
                        return Err(Diag::at(
                            "",
                            pos.line,
                            pos.col,
                            format!("{word} `{name}` starts at {default}, outside {min} .. {max}"),
                        ));
                    }
                    if node.knobs.iter().chain(&node.exprs).any(|k| k.name == name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("`{name}` is declared twice")));
                    }
                    let list = if word == "knob" { &mut node.knobs } else { &mut node.exprs };
                    list.push(KnobDecl { name, min, max, default, unit, pos, start, step, choices: Vec::new() });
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
                "sound" => {
                    let name = self.ident("the sound's name")?;
                    let file = |p: &mut Self| match p.peek().tok.clone() {
                        Tok::Str(s) => {
                            p.next();
                            Ok(s)
                        }
                        other => p.fail(format!(
                            "expected the sound's file, as in `sound voice \"sounds/voice.wav\"`, or several in brackets, as in \
                             `sound piano [\"sounds/c3.wav\", \"sounds/eb3.wav\"]`, found {}",
                            describe(&other)
                        )),
                    };
                    let (paths, array) = if self.eat_sym("[") {
                        let mut paths = Vec::new();
                        loop {
                            paths.push(file(self)?);
                            if self.eat_sym("]") {
                                break;
                            }
                            self.expect_sym(",", "between the files")?;
                            if self.eat_sym("]") {
                                break; // (a comma after the last is fine)
                            }
                        }
                        (paths, true)
                    } else {
                        (vec![file(self)?], false)
                    };
                    if node.sounds.iter().any(|t| t.name == name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("sound `{name}` is declared twice")));
                    }
                    node.sounds.push(SoundDecl { name, paths, array, pos });
                }
                "side" => {
                    let name = self.ident("the side input's name, as in `side key`")?;
                    if node.sides.iter().any(|s| s.name == name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("side input `{name}` is declared twice")));
                    }
                    node.sides.push(SideDecl { name, pos });
                }
                "legato" => {
                    if node.legato.is_some() {
                        return twice("legato");
                    }
                    node.legato = Some(pos);
                }
                "fn" => {
                    let name = self.ident("the function's name, as in `fn soft(x) = x / (1 + abs(x))`")?;
                    let params = self.params()?;
                    let mut lets = Vec::new();
                    let body = if self.eat_sym("{") {
                        // `let`s, one a line, then what it gives.
                        loop {
                            self.skip_newlines();
                            if self.is_word("let") {
                                let at = self.pos();
                                self.next();
                                let n = self.ident("a name")?;
                                self.expect_sym("=", &format!("after `let {n}`"))?;
                                lets.push((n, self.expr()?, at));
                                self.end_of_line()?;
                                continue;
                            }
                            if self.is_sym("}") {
                                return self.fail("a function's body ends with what it gives: a value on its last line");
                            }
                            let value = self.expr()?;
                            self.skip_newlines();
                            self.expect_sym("}", "after what the function gives: a body is `let`s, then one value")?;
                            break value;
                        }
                    } else {
                        self.expect_sym("=", "before what the function gives, as in `fn soft(x) = x / (1 + abs(x))`, or a body in `{ }`")?;
                        self.expr()?
                    };
                    if node.fns.iter().any(|f| f.name == name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("function `{name}` is declared twice")));
                    }
                    node.fns.push(FnDecl { name, params, lets, body, pos, file: None });
                }
                "object" => {
                    let name = self.ident("the object's name, as in `object allpass { … }`")?;
                    let o = self.object(name, pos)?;
                    if node.objects.iter().any(|x| x.name == o.name) {
                        return Err(Diag::at("", pos.line, pos.col, format!("object `{}` is declared twice", o.name)));
                    }
                    node.objects.push(o);
                }
                "use" => {
                    let path = match self.peek().tok.clone() {
                        Tok::Str(s) => {
                            self.next();
                            s
                        }
                        other => {
                            return self
                                .fail(format!("expected the library's file, as in `use \"lib/reverb.lib\"`, found {}", describe(&other)))
                        }
                    };
                    node.uses.push((path, pos));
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
                            "`{other}` is not a declaration: a node is made of `in`, `out`, `knob`, `expression`, `voices`, `sound`, \
                             `side`, `legato`, `fn`, `object`, `use`, `voice {{ }}` and `process {{ }}`"
                        ),
                    ))
                }
            }
            self.end_of_line()?;
        }
        Ok(node)
    }

    /// `(a, b, c)`: the names of a function's values.
    fn params(&mut self) -> Result<Vec<String>, Diag> {
        self.expect_sym("(", "after the function's name: its values come in parentheses")?;
        let mut params = Vec::new();
        if !self.eat_sym(")") {
            loop {
                let p = self.ident("a name for one of its values")?;
                if params.contains(&p) {
                    return self.fail(format!("`{p}` is named twice"));
                }
                params.push(p);
                if self.eat_sym(")") {
                    break;
                }
                self.expect_sym(",", "between its values")?;
            }
        }
        Ok(params)
    }

    /// An object's braces: its state, then its methods.
    fn object(&mut self, name: String, pos: Pos) -> Result<ObjectDecl, Diag> {
        self.expect_sym("{", &format!("after `object {name}`: its state and its methods come in braces"))?;
        let (mut state, mut methods) = (Vec::new(), Vec::<MethodDecl>::new());
        loop {
            self.skip_newlines();
            if self.eat_sym("}") {
                break;
            }
            if matches!(self.peek().tok, Tok::Eof) {
                return self.fail(format!("object `{name}` is never closed: it needs a `}}`"));
            }
            let at = self.pos();
            if self.is_word("fn") {
                self.next();
                let m = self.ident("the method's name, as in `fn run(x) { … }`")?;
                let params = self.params()?;
                let (body, value) = self.method_body()?;
                if methods.iter().any(|x| x.name == m) {
                    return Err(Diag::at("", at.line, at.col, format!("`{name}` has two methods `{m}`")));
                }
                methods.push(MethodDecl { name: m, params, body, value, pos: at });
            } else {
                let stmt = self.stmt()?;
                if !matches!(stmt, Stmt::Var(..) | Stmt::Object(..) | Stmt::Instance(..)) {
                    return Err(Diag::at(
                        "",
                        at.line,
                        at.col,
                        "an object holds its state (`var`, `delay`, `filter`, `env`, other objects) and its methods (`fn`): the code goes in a method",
                    ));
                }
                if !methods.is_empty() {
                    return Err(Diag::at("", at.line, at.col, "an object's state comes before its methods"));
                }
                state.push(stmt);
            }
            self.end_of_line()?;
        }
        if methods.is_empty() {
            return Err(Diag::at(
                "",
                pos.line,
                pos.col,
                format!("object `{name}` has no methods: nothing could use it (`fn run(x) {{ … }}`)"),
            ));
        }
        Ok(ObjectDecl { name, state, methods, pos, file: None })
    }

    /// A method's braces: statements, then on the last line, what it gives (when it is a value).
    fn method_body(&mut self) -> Result<(Vec<Stmt>, Option<Expr>), Diag> {
        self.expect_sym("{", "to open the method")?;
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            if self.eat_sym("}") {
                return Ok((stmts, None));
            }
            if matches!(self.peek().tok, Tok::Eof) {
                return self.fail("this method is never closed: it needs a `}`");
            }
            // A value alone on the last line is what it gives.
            let save = self.at;
            if let Ok(e) = self.expr() {
                if matches!(self.peek().tok, Tok::Newline | Tok::Sym("}")) {
                    self.skip_newlines();
                    if self.eat_sym("}") {
                        return Ok((stmts, Some(e)));
                    }
                }
            }
            self.at = save;
            stmts.push(self.stmt()?);
            self.end_of_line()?;
        }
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

    /// `[expr]` after a name, when there is one.
    fn index(&mut self) -> Result<Option<Expr>, Diag> {
        if !self.eat_sym("[") {
            return Ok(None);
        }
        let e = self.expr()?;
        self.expect_sym("]", "to close the index")?;
        Ok(Some(e))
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
                let size = if word == "var" {
                    self.index()?
                } else {
                    if self.is_sym("[") {
                        return self.fail("a `let` array takes its size from its values: `let t = [1, 2, 3]`");
                    }
                    None
                };
                self.expect_sym("=", &format!("after `{word} {name}`: it needs a starting value"))?;
                let e = self.expr()?;
                Ok(if word == "var" { Stmt::Var(name, size, e, pos) } else { Stmt::Let(name, e, pos) })
            }
            "if" => self.if_stmt(),
            "for" => {
                self.next();
                let var = self.ident("a name for the counter, as in `for i in 0 .. 7 { }`")?;
                if !self.is_word("in") {
                    return self.fail(format!("expected `in` after `for {var}`, as in `for {var} in 0 .. 7 {{ }}`"));
                }
                self.next();
                let from = self.expr()?;
                self.expect_sym("..", "between the first and the last value, as in `for i in 0 .. 7`")?;
                let to = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::For(var, from, to, body, pos))
            }
            "end" => {
                self.next();
                Ok(Stmt::End(pos))
            }
            "while" => {
                self.next();
                let cond = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::While(cond, body, pos))
            }
            "break" => {
                self.next();
                Ok(Stmt::Break(pos))
            }
            "continue" => {
                self.next();
                Ok(Stmt::Continue(pos))
            }
            "delay" | "filter" | "env" => {
                self.next();
                let name = self.ident(&format!("the {word}'s name"))?;
                let count = self.index()?;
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
                Ok(Stmt::Object(kind, name, count, size, pos))
            }
            _ => {
                // `allpass ap[4]`: objects of the node's own kind.
                if matches!(self.tokens.get(self.at + 1).map(|t| &t.tok), Some(Tok::Ident(_))) {
                    self.next();
                    let name = self.ident("a name")?;
                    let count = self.index()?;
                    return Ok(Stmt::Instance(word, name, count, pos));
                }
                // `name = v`, `name[i] = v`, `name += v` …; else a call such as `buf.write(x)`.
                let save = self.at;
                self.next();
                let index = self.index()?;
                let op = match &self.peek().tok {
                    Tok::Sym("=") => Some(None),
                    Tok::Sym("+=") => Some(Some(BinOp::Add)),
                    Tok::Sym("-=") => Some(Some(BinOp::Sub)),
                    Tok::Sym("*=") => Some(Some(BinOp::Mul)),
                    Tok::Sym("/=") => Some(Some(BinOp::Div)),
                    _ => None,
                };
                if let Some(op) = op {
                    self.next();
                    let value = self.expr()?;
                    return Ok(Stmt::Assign { name: word, index, op, value, pos });
                }
                self.at = save;
                let e = self.expr()?;
                if !matches!(e, Expr::Method { args: Some(_), .. } | Expr::Call(..)) {
                    return Err(Diag::at(
                        "",
                        pos.line,
                        pos.col,
                        "a statement is `name = value`, `var`, `let`, `if`, `for`, `while`, `end`, or a call such as `buf.write(x)` or `fft(re, im)`; this value is not used",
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
            Tok::Sym("[") => {
                self.next();
                let mut items = Vec::new();
                loop {
                    if self.eat_sym("]") {
                        break;
                    }
                    items.push(self.expr()?);
                    if self.eat_sym("]") {
                        break;
                    }
                    self.expect_sym(",", "between the values")?;
                }
                Ok(Expr::List(items, pos))
            }
            Tok::Ident(name) => {
                self.next();
                if self.is_sym("(") {
                    let args = self.args()?;
                    return Ok(Expr::Call(name, args, pos));
                }
                let index = self.index()?;
                if self.eat_sym(".") {
                    let member = self.ident("a method or property after `.`")?;
                    let args = if self.is_sym("(") { Some(self.args()?) } else { None };
                    return Ok(Expr::Method { obj: name, index: index.map(Box::new), name: member, args, pos });
                }
                Ok(match index {
                    Some(i) => Expr::Index(name, Box::new(i), pos),
                    None => Expr::Name(name, pos),
                })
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
             sound kick \"sounds/kick.wav\"\n\
             voice {\n  var ph = 0\n  env e\n  ph = wrap(ph + freq / rate)\n  out = saw(ph) * e.adsr(0.01, 0.1, 0.5, 0.2)\n}\n\
             process {\n  filter f\n  out = f.lp(voices, cutoff, 0.7)\n  if out > 1 { out = 1 } else if out < -1 {\n out = -1\n }\n}\n",
        )
        .unwrap();
        assert_eq!(n.input.unwrap().0, InKind::Notes);
        assert_eq!(n.knobs.len(), 2);
        assert_eq!(n.knobs[1].min, -24.0);
        assert_eq!(n.knobs[0].unit.as_deref(), Some("hz"));
        assert_eq!(n.voices.unwrap().0, 4);
        assert_eq!(n.sounds[0].paths, ["sounds/kick.wav"]);
        let m = parse_node("sound piano [\"a.wav\",\n  \"b.wav\",\n]\nout audio\n").unwrap();
        assert_eq!((m.sounds[0].paths.len(), m.sounds[0].array), (2, true));
        assert_eq!(n.voice.as_ref().unwrap().stmts.len(), 4);
        assert!(matches!(n.process.as_ref().unwrap().stmts[2], Stmt::If(_, _, ref e, _) if e.len() == 1));
    }

    #[test]
    fn arrays_loops_and_the_rest() {
        let n = parse_node(
            "side key\nlegato\nfn soft(x, k) = x / (k + abs(x))\n\
             voice {\n var ph[7] = 0\n var g = [1, 0.5,\n 0.25]\n filter f[2]\n delay d[3] 0.5\n let s = 0\n\
             for i in 0 .. ph.length - 1 {\n ph[i] += freq / rate\n s += saw(ph[i]) * g[i % 3]\n }\n\
             out = f[1].lp(soft(s, 1), 900, 0.7)\n d[0].write(out)\n}\n",
        )
        .unwrap();
        assert_eq!(n.sides[0].name, "key");
        assert!(n.legato.is_some());
        assert_eq!(n.fns[0].params, ["x", "k"]);
        let v = &n.voice.unwrap().stmts;
        assert!(matches!(&v[0], Stmt::Var(name, Some(Expr::Num(7.0, _)), _, _) if name == "ph"));
        assert!(matches!(&v[1], Stmt::Var(_, None, Expr::List(items, _), _) if items.len() == 3));
        assert!(matches!(&v[2], Stmt::Object(ObjKind::Filter, _, Some(_), _, _)));
        assert!(matches!(&v[3], Stmt::Object(ObjKind::Delay, _, Some(_), size, _) if *size == 0.5));
        let Stmt::For(var, _, _, body, _) = &v[5] else { panic!() };
        assert_eq!(var, "i");
        assert!(matches!(&body[0], Stmt::Assign { index: Some(_), op: Some(BinOp::Add), .. }));
        assert!(matches!(&v[6], Stmt::Assign { value: Expr::Method { index: Some(_), .. }, .. }));
        assert!(matches!(&v[7], Stmt::Expr(Expr::Method { index: Some(_), args: Some(_), .. }, _)));
    }

    #[test]
    fn precedence() {
        let n = parse_node("process {\n out = 1 + 2 * 3 < 4 ? -x : y\n}").unwrap();
        let Stmt::Assign { value: Expr::Cond(c, a, _, _), .. } = &n.process.unwrap().stmts[0] else { panic!() };
        assert!(
            matches!(**c, Expr::Binary(BinOp::Lt, ref l, _, _) if matches!(**l, Expr::Binary(BinOp::Add, _, ref r, _) if matches!(**r, Expr::Binary(BinOp::Mul, ..))))
        );
        assert!(matches!(**a, Expr::Unary(UnOp::Neg, ..)));
    }

    #[test]
    fn knobs_of_choices_and_of_steps() {
        let n = parse_node(
            "out audio\nknob wave sine | saw | square = saw\nknob octave -2 .. 2 = 0 step 1\nknob fine 0 .. 1 = 0.25 x step 0.25\n",
        )
        .unwrap();
        let wave = &n.knobs[0];
        assert_eq!((wave.min, wave.max, wave.default, wave.step), (0.0, 2.0, 1.0, Some(1.0)));
        assert_eq!(wave.choices, ["sine", "saw", "square"]);
        assert_eq!((wave.start.line, wave.start.col, wave.choice(2.0)), (2, 33, Some("square")));
        assert_eq!((n.knobs[1].step, n.knobs[1].unit.as_deref(), n.knobs[1].snapped(0.6)), (Some(1.0), None, 1.0));
        assert_eq!((n.knobs[2].step, n.knobs[2].unit.as_deref()), (Some(0.25), Some("x")));
        assert!(n.knobs[2].on_step(0.75) && !n.knobs[2].on_step(0.3));
        let e = |src: &str| parse_node(src).unwrap_err().message;
        assert!(e("knob wave sine = sine").contains("two or more"));
        assert!(e("knob wave sine | saw | sine = saw").contains("twice"));
        assert!(e("knob wave sine | saw = sqaure").contains("not one of its choices"));
        assert!(e("knob o -1 .. 1 = 0.5 step 1").contains("between its steps"));
        assert!(e("knob o 0 .. 1 = 0 step 0.3").contains("do not land"));
        assert!(e("knob o 0 .. 1 = 0 step 0").contains("do not land"));
        assert!(e("expression x a | b = a").contains("choices are for knobs"));
        assert!(e("expression x 0 .. 1 = 0 step 1").contains("steps are for knobs"));
    }

    #[test]
    fn mistakes_say_where_and_what() {
        let e = parse_node("out audio\nknob q 1 .. 0 = 0.5").unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.message.contains("lowest value must be below"));
        let e = parse_node("process {\n out = 1\n").unwrap_err();
        assert!(e.message.contains("never closed"));
        let e = parse_node("tone {\n}").unwrap_err();
        assert!(e.message.contains("not a declaration"));
        let e = parse_node("process {\n x + 1\n}").unwrap_err();
        assert!(e.message.contains("not used"));
        let e = parse_node("process {\n out = a < b < c\n}").unwrap_err();
        assert!(e.message.contains("do not chain"));
        let e = parse_node("voices 100").unwrap_err();
        assert!(e.message.contains("1 to 64"));
        assert!(parse_node("process {\n for i 0 .. 3 {\n }\n}").unwrap_err().message.contains("expected `in`"));
        assert!(parse_node("process {\n let t[3] = 0\n}").unwrap_err().message.contains("takes its size from its values"));
        assert!(parse_node("fn f(x, x) = x").unwrap_err().message.contains("named twice"));
        let n = parse_node("fn f(x) {\n let y = x * 2\n let z = y + 1\n z * z\n}\n").unwrap();
        assert_eq!(n.fns[0].lets.len(), 2);
        assert!(parse_node("fn f(x) {\n let y = x\n}").unwrap_err().message.contains("ends with what it gives"));
    }
}
