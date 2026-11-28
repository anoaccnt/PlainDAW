//! An instrument's `voice` or `process` block, checked and turned into instructions for the VM.
//!
//! Every value is a number. Each block runs in a context: a file of number registers (its
//! built-in values, its knobs, its state, its temporaries) and its state objects. State (`var`,
//! `delay`, `filter`, `env`) is declared at the top level of a block and starts at the beginning
//! of the context: at a note's start for a voice, when the song starts for the sound code.

use std::collections::HashMap;

use super::parser::{BinOp, Block, Expr, KnobDecl, ObjKind, Pos, Stmt, TakeDecl, UnOp};
use crate::error::{did_you_mean, Diag};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Voice,
    Process,
}

/// Where the built-in values are, by kind of block.
pub mod slot {
    pub const RATE: u32 = 0;
    pub const PI: u32 = 1;
    pub const TAU: u32 = 2;
    // a voice
    pub const PITCH: u32 = 3;
    pub const FREQ: u32 = 4;
    pub const VEL: u32 = 5;
    pub const GATE: u32 = 6;
    pub const AGE: u32 = 7;
    pub const FROM: u32 = 8;
    pub const OUT: u32 = 9;
    pub const PAN: u32 = 10;
    pub const OUTL: u32 = 11;
    pub const OUTR: u32 = 12;
    pub const VOICE_KNOBS: u32 = 13;
    // the sound code
    pub const IN: u32 = 3;
    pub const INL: u32 = 4;
    pub const INR: u32 = 5;
    pub const VOICES: u32 = 6;
    pub const LANE: u32 = 7;
    pub const POUT: u32 = 8;
    pub const PROCESS_KNOBS: u32 = 9;
}

/// The built-in values: name, slot, whether the code may set it, what it is.
pub fn builtins(kind: Kind) -> &'static [(&'static str, u32, bool, &'static str)] {
    use slot::*;
    match kind {
        Kind::Voice => &[
            ("rate", RATE, false, "samples per second"),
            ("pi", PI, false, "π"),
            ("tau", TAU, false, "2π"),
            ("pitch", PITCH, false, "the note's pitch as a note number (60 is C4), fractions allowed"),
            ("freq", FREQ, false, "the note's frequency in Hz (A4 = 440)"),
            ("vel", VEL, false, "the note's velocity, 0 to 1"),
            ("gate", GATE, false, "1 while the note is held, 0 after its length"),
            ("age", AGE, false, "seconds since the note started"),
            (
                "from",
                FROM,
                false,
                "where `play` starts, in seconds; when playing starts in the middle of a note, how far into it (else 0 for notes)",
            ),
            ("out", OUT, true, "the voice's sound (set it each sample)"),
            ("pan", PAN, true, "where the voice sits, -1 left to 1 right (0, the middle, by default)"),
            ("outl", OUTL, true, "the left side, in place of `out` and `pan`"),
            ("outr", OUTR, true, "the right side, in place of `out` and `pan`"),
        ],
        Kind::Process => &[
            ("rate", RATE, false, "samples per second"),
            ("pi", PI, false, "π"),
            ("tau", TAU, false, "2π"),
            ("in", IN, false, "this side's incoming sound (`in audio`)"),
            ("inl", INL, false, "the incoming sound's left side"),
            ("inr", INR, false, "the incoming sound's right side"),
            ("voices", VOICES, false, "this side's sum of the sounding voices"),
            ("lane", LANE, false, "which side this run is for: 0 left, 1 right"),
            ("out", POUT, true, "this side's sound (set it each sample)"),
        ],
    }
}

pub fn knob_base(kind: Kind) -> u32 {
    match kind {
        Kind::Voice => slot::VOICE_KNOBS,
        Kind::Process => slot::PROCESS_KNOBS,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F1 {
    Sin,
    Cos,
    Tan,
    Tanh,
    Exp,
    Log,
    Log2,
    Log10,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Round,
    Sign,
    Wrap,
    Sine,
    Saw,
    Square,
    Tri,
    Mtof,
    Ftom,
    Dbtoa,
    Atodb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F2 {
    Min,
    Max,
    Pow,
    Atan2,
    Mod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F3 {
    Clamp,
    Mix,
}

/// The functions: name, arguments, what it does.
pub const FUNCTIONS: [(&str, &str, &str); 31] = [
    ("sin", "x", "sine of x (radians)"),
    ("cos", "x", "cosine of x (radians)"),
    ("tan", "x", "tangent of x (radians)"),
    ("tanh", "x", "hyperbolic tangent: a soft clip to -1 .. 1"),
    ("exp", "x", "e to the x"),
    ("log", "x", "natural logarithm"),
    ("log2", "x", "base-2 logarithm"),
    ("log10", "x", "base-10 logarithm"),
    ("sqrt", "x", "square root"),
    ("abs", "x", "absolute value"),
    ("floor", "x", "largest whole number not above x"),
    ("ceil", "x", "smallest whole number not below x"),
    ("round", "x", "nearest whole number"),
    ("sign", "x", "-1, 0 or 1"),
    ("wrap", "x", "x minus floor(x): a phase kept in 0 .. 1"),
    ("sine", "phase", "a sine wave at a phase 0 .. 1"),
    ("saw", "phase", "a sawtooth, -1 to 1, at a phase 0 .. 1"),
    ("square", "phase", "a square wave, 1 then -1, at a phase 0 .. 1"),
    ("tri", "phase", "a triangle wave, -1 to 1, at a phase 0 .. 1"),
    ("mtof", "note", "a note number's frequency in Hz (69 is A4 = 440)"),
    ("ftom", "hz", "a frequency's note number"),
    ("dbtoa", "db", "decibels to a gain (0 dB is 1)"),
    ("atodb", "gain", "a gain to decibels"),
    ("min", "a, b", "the smaller"),
    ("max", "a, b", "the larger"),
    ("pow", "a, b", "a to the power b"),
    ("atan2", "y, x", "the angle of (x, y)"),
    ("mod", "a, b", "a modulo b, never negative for b > 0"),
    ("clamp", "x, lo, hi", "x kept in lo .. hi"),
    ("mix", "a, b, t", "a when t is 0, b when t is 1, in between in between"),
    ("noise", "", "white noise, -1 to 1: the same every time the project plays"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    Lp,
    Hp,
    Bp,
    Notch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Mono,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Instr {
    Copy {
        d: u32,
        s: u32,
    },
    Neg {
        d: u32,
        a: u32,
    },
    Not {
        d: u32,
        a: u32,
    },
    Bin {
        op: BinOp,
        d: u32,
        a: u32,
        b: u32,
    },
    F1 {
        f: F1,
        d: u32,
        a: u32,
    },
    F2 {
        f: F2,
        d: u32,
        a: u32,
        b: u32,
    },
    F3 {
        f: F3,
        d: u32,
        a: u32,
        b: u32,
        c: u32,
    },
    Noise {
        d: u32,
    },
    /// Jump to `to` when register `c` is 0.
    Jz {
        c: u32,
        to: u32,
    },
    Jmp {
        to: u32,
    },
    DelayRead {
        d: u32,
        o: u16,
        t: u32,
    },
    DelayWrite {
        o: u16,
        x: u32,
    },
    Filter {
        mode: FilterMode,
        d: u32,
        o: u16,
        x: u32,
        f: u32,
        q: u32,
    },
    Adsr {
        d: u32,
        o: u16,
        a: u32,
        dc: u32,
        s: u32,
        r: u32,
    },
    EnvDone {
        d: u32,
        o: u16,
    },
    Take {
        ch: Channel,
        d: u32,
        t: u16,
        at: u32,
    },
    TakeLen {
        d: u32,
        t: u16,
    },
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub kind: Kind,
    /// Run once when the context starts: the `var` starting values.
    pub init: Vec<Instr>,
    /// Run every sample.
    pub code: Vec<Instr>,
    pub nregs: usize,
    /// Registers holding constants.
    pub presets: Vec<(u32, f64)>,
    /// Each delay line's length in seconds.
    pub delays: Vec<f64>,
    pub filters: usize,
    pub envs: usize,
    /// Whether the block sets `outl` or `outr` (a voice in stereo).
    pub stereo: bool,
}

#[derive(Debug, Clone, Copy)]
enum Sym {
    Builtin(u32, bool),
    Knob(u32),
    Var(u32),
    Let(u32),
}

struct Comp<'a> {
    kind: Kind,
    file: &'a str,
    knobs: &'a [KnobDecl],
    takes: &'a [TakeDecl],
    scopes: Vec<HashMap<String, u32>>,
    vars: HashMap<String, u32>,
    objects: HashMap<String, (ObjKind, u16)>,
    consts: HashMap<u64, u32>,
    presets: Vec<(u32, f64)>,
    nregs: u32,
    delays: Vec<f64>,
    filters: u16,
    envs: u16,
    init: Vec<Instr>,
    code: Vec<Instr>,
    in_init: bool,
    stereo: bool,
}

pub fn compile_block(kind: Kind, block: &Block, knobs: &[KnobDecl], takes: &[TakeDecl], file: &str) -> Result<Program, Diag> {
    let base = knob_base(kind);
    let mut c = Comp {
        kind,
        file,
        knobs,
        takes,
        scopes: Vec::new(),
        vars: HashMap::new(),
        objects: HashMap::new(),
        consts: HashMap::new(),
        presets: Vec::new(),
        nregs: base + knobs.len() as u32,
        delays: Vec::new(),
        filters: 0,
        envs: 0,
        init: Vec::new(),
        code: Vec::new(),
        in_init: false,
        stereo: false,
    };
    // State first, so that it can be used anywhere in the block.
    for stmt in &block.stmts {
        match stmt {
            Stmt::Var(name, _, pos) => {
                c.check_new_name(name, *pos)?;
                let r = c.reg();
                c.vars.insert(name.clone(), r);
            }
            Stmt::Object(obj, name, seconds, pos) => {
                c.check_new_name(name, *pos)?;
                if *obj == ObjKind::Env && kind == Kind::Process {
                    return Err(c.err(*pos, "an `env` follows a note's gate: declare it in `voice`"));
                }
                let id = match obj {
                    ObjKind::Delay => {
                        c.delays.push(*seconds);
                        c.delays.len() - 1
                    }
                    ObjKind::Filter => {
                        c.filters += 1;
                        c.filters as usize - 1
                    }
                    ObjKind::Env => {
                        c.envs += 1;
                        c.envs as usize - 1
                    }
                };
                c.objects.insert(name.clone(), (*obj, id as u16));
            }
            _ => {}
        }
    }
    c.in_init = true;
    for stmt in &block.stmts {
        if let Stmt::Var(name, e, _) = stmt {
            let r = c.expr(e)?;
            let target = c.vars[name];
            c.emit(Instr::Copy { d: target, s: r });
        }
    }
    c.in_init = false;
    c.scopes.push(HashMap::new());
    c.stmts(&block.stmts, true)?;
    Ok(Program {
        kind,
        init: c.init,
        code: c.code,
        nregs: c.nregs as usize,
        presets: c.presets,
        delays: c.delays,
        filters: c.filters as usize,
        envs: c.envs as usize,
        stereo: c.stereo,
    })
}

impl<'a> Comp<'a> {
    fn err(&self, pos: Pos, message: impl Into<String>) -> Diag {
        Diag::at(self.file, pos.line, pos.col, message)
    }

    fn reg(&mut self) -> u32 {
        self.nregs += 1;
        self.nregs - 1
    }

    fn emit(&mut self, i: Instr) {
        if self.in_init {
            self.init.push(i)
        } else {
            self.code.push(i)
        }
    }

    fn here(&self) -> u32 {
        (if self.in_init { self.init.len() } else { self.code.len() }) as u32
    }

    fn patch(&mut self, at: u32, to: u32) {
        let list = if self.in_init { &mut self.init } else { &mut self.code };
        match &mut list[at as usize] {
            Instr::Jz { to: t, .. } | Instr::Jmp { to: t } => *t = to,
            _ => unreachable!(),
        }
    }

    fn constant(&mut self, v: f64) -> u32 {
        if let Some(r) = self.consts.get(&v.to_bits()) {
            return *r;
        }
        let r = self.reg();
        self.presets.push((r, v));
        self.consts.insert(v.to_bits(), r);
        r
    }

    fn known_names(&self) -> Vec<String> {
        let mut names: Vec<String> = builtins(self.kind).iter().map(|b| b.0.to_string()).collect();
        names.extend(self.knobs.iter().map(|k| k.name.clone()));
        names.extend(self.vars.keys().cloned());
        names.extend(self.scopes.iter().flat_map(|s| s.keys().cloned()));
        names
    }

    fn check_new_name(&self, name: &str, pos: Pos) -> Result<(), Diag> {
        let taken = if builtins(self.kind).iter().any(|b| b.0 == name) {
            Some("a built-in value")
        } else if self.knobs.iter().any(|k| k.name == name) {
            Some("a knob")
        } else if self.takes.iter().any(|t| t.name == name) {
            Some("a take")
        } else if self.vars.contains_key(name) || self.objects.contains_key(name) {
            Some("declared already")
        } else if self.scopes.iter().any(|s| s.contains_key(name)) {
            Some("a `let` already")
        } else if FUNCTIONS.iter().any(|f| f.0 == name) {
            Some("a function")
        } else {
            None
        };
        match taken {
            Some(what) => Err(self.err(pos, format!("`{name}` is {what}: pick another name"))),
            None => Ok(()),
        }
    }

    fn lookup(&self, name: &str) -> Option<Sym> {
        for scope in self.scopes.iter().rev() {
            if let Some(r) = scope.get(name) {
                return Some(Sym::Let(*r));
            }
        }
        if let Some(r) = self.vars.get(name) {
            return Some(Sym::Var(*r));
        }
        if let Some(i) = self.knobs.iter().position(|k| k.name == name) {
            return Some(Sym::Knob(knob_base(self.kind) + i as u32));
        }
        builtins(self.kind).iter().find(|b| b.0 == name).map(|b| Sym::Builtin(b.1, b.2))
    }

    fn unknown(&self, name: &str, pos: Pos) -> Diag {
        if self.takes.iter().any(|t| t.name == name) {
            return self.err(pos, format!("`{name}` is a take: read it with `{name}.read(seconds)`"));
        }
        if let Some((kind, _)) = self.objects.get(name) {
            let how = match kind {
                ObjKind::Delay => "`.read(seconds)` and `.write(x)`",
                ObjKind::Filter => "`.lp(x, cutoff, q)`, `.hp`, `.bp` or `.notch`",
                ObjKind::Env => "`.adsr(attack, decay, sustain, release)` and `.done`",
            };
            return self.err(pos, format!("`{name}` is a state object: use it with {how}"));
        }
        let other = match self.kind {
            Kind::Voice => builtins(Kind::Process),
            Kind::Process => builtins(Kind::Voice),
        };
        if other.iter().any(|b| b.0 == name) {
            let (here, there) = match self.kind {
                Kind::Voice => ("a voice", "the sound code (`process`)"),
                Kind::Process => ("the sound code", "a voice"),
            };
            return self.err(pos, format!("`{name}` belongs to {there}, not to {here}"));
        }
        let names = self.known_names();
        self.err(pos, format!("there is no `{name}` here.{}", did_you_mean(name, names.iter().map(|s| s.as_str()))))
    }

    fn stmts(&mut self, stmts: &[Stmt], top: bool) -> Result<(), Diag> {
        for stmt in stmts {
            match stmt {
                Stmt::Var(_, _, pos) | Stmt::Object(_, _, _, pos) => {
                    if !top {
                        return Err(self.err(*pos, "declare state (`var`, `delay`, `filter`, `env`) at the top level of the block"));
                    }
                }
                Stmt::Let(name, e, pos) => {
                    self.check_new_name(name, *pos)?;
                    let r = self.expr(e)?;
                    let slot = self.reg();
                    self.emit(Instr::Copy { d: slot, s: r });
                    self.scopes.last_mut().unwrap().insert(name.clone(), slot);
                }
                Stmt::Assign(name, e, pos) => {
                    let target = match self.lookup(name) {
                        Some(Sym::Var(r)) | Some(Sym::Let(r)) | Some(Sym::Builtin(r, true)) => r,
                        Some(Sym::Knob(_)) => {
                            return Err(
                                self.err(*pos, format!("`{name}` is a knob: commands set it (`set`, `ramp`), the code only reads it"))
                            )
                        }
                        Some(Sym::Builtin(_, false)) => {
                            return Err(self.err(*pos, format!("`{name}` is a built-in value: it can be read, not set")))
                        }
                        None => return Err(self.unknown(name, *pos)),
                    };
                    if self.kind == Kind::Voice && (target == slot::OUTL || target == slot::OUTR) {
                        self.stereo = true;
                    }
                    let r = self.expr(e)?;
                    self.emit(Instr::Copy { d: target, s: r });
                }
                Stmt::If(cond, then, other, _) => {
                    let c = self.expr(cond)?;
                    let jz = self.here();
                    self.emit(Instr::Jz { c, to: 0 });
                    self.scopes.push(HashMap::new());
                    self.stmts(then, false)?;
                    self.scopes.pop();
                    if other.is_empty() {
                        let end = self.here();
                        self.patch(jz, end);
                    } else {
                        let jmp = self.here();
                        self.emit(Instr::Jmp { to: 0 });
                        let start = self.here();
                        self.patch(jz, start);
                        self.scopes.push(HashMap::new());
                        self.stmts(other, false)?;
                        self.scopes.pop();
                        let end = self.here();
                        self.patch(jmp, end);
                    }
                }
                Stmt::End(pos) => {
                    if self.kind != Kind::Voice {
                        return Err(self.err(*pos, "`end` ends a voice: it belongs in `voice`"));
                    }
                    self.emit(Instr::End);
                }
                Stmt::Expr(e, _) => {
                    self.expr(e)?;
                }
            }
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<u32, Diag> {
        match e {
            Expr::Num(v, _) => Ok(self.constant(*v)),
            Expr::Name(name, pos) => match self.lookup(name) {
                Some(Sym::Var(r)) | Some(Sym::Let(r)) | Some(Sym::Knob(r)) | Some(Sym::Builtin(r, _)) => Ok(r),
                None => Err(self.unknown(name, *pos)),
            },
            Expr::Unary(op, a, _) => {
                let a = self.expr(a)?;
                let d = self.reg();
                self.emit(match op {
                    UnOp::Neg => Instr::Neg { d, a },
                    UnOp::Not => Instr::Not { d, a },
                });
                Ok(d)
            }
            Expr::Binary(op, a, b, _) => {
                let a = self.expr(a)?;
                let b = self.expr(b)?;
                let d = self.reg();
                self.emit(Instr::Bin { op: *op, d, a, b });
                Ok(d)
            }
            Expr::Cond(c, a, b, _) => {
                let c = self.expr(c)?;
                let d = self.reg();
                let jz = self.here();
                self.emit(Instr::Jz { c, to: 0 });
                let ra = self.expr(a)?;
                self.emit(Instr::Copy { d, s: ra });
                let jmp = self.here();
                self.emit(Instr::Jmp { to: 0 });
                let start = self.here();
                self.patch(jz, start);
                let rb = self.expr(b)?;
                self.emit(Instr::Copy { d, s: rb });
                let end = self.here();
                self.patch(jmp, end);
                Ok(d)
            }
            Expr::Call(name, args, pos) => self.call(name, args, *pos),
            Expr::Method(obj, method, args, pos) => self.method(obj, method, args.as_deref(), *pos),
        }
    }

    fn args(&mut self, args: &[Expr], want: usize, what: &str, pos: Pos) -> Result<Vec<u32>, Diag> {
        if args.len() != want {
            return Err(self.err(pos, format!("{what} takes {want} value{}, not {}", if want == 1 { "" } else { "s" }, args.len())));
        }
        args.iter().map(|a| self.expr(a)).collect()
    }

    fn call(&mut self, name: &str, args: &[Expr], pos: Pos) -> Result<u32, Diag> {
        let f1 = match name {
            "sin" => Some(F1::Sin),
            "cos" => Some(F1::Cos),
            "tan" => Some(F1::Tan),
            "tanh" => Some(F1::Tanh),
            "exp" => Some(F1::Exp),
            "log" => Some(F1::Log),
            "log2" => Some(F1::Log2),
            "log10" => Some(F1::Log10),
            "sqrt" => Some(F1::Sqrt),
            "abs" => Some(F1::Abs),
            "floor" => Some(F1::Floor),
            "ceil" => Some(F1::Ceil),
            "round" => Some(F1::Round),
            "sign" => Some(F1::Sign),
            "wrap" => Some(F1::Wrap),
            "sine" => Some(F1::Sine),
            "saw" => Some(F1::Saw),
            "square" => Some(F1::Square),
            "tri" => Some(F1::Tri),
            "mtof" => Some(F1::Mtof),
            "ftom" => Some(F1::Ftom),
            "dbtoa" => Some(F1::Dbtoa),
            "atodb" => Some(F1::Atodb),
            _ => None,
        };
        let what = format!("`{name}`");
        if let Some(f) = f1 {
            let a = self.args(args, 1, &what, pos)?;
            let d = self.reg();
            self.emit(Instr::F1 { f, d, a: a[0] });
            return Ok(d);
        }
        let f2 = match name {
            "min" => Some(F2::Min),
            "max" => Some(F2::Max),
            "pow" => Some(F2::Pow),
            "atan2" => Some(F2::Atan2),
            "mod" => Some(F2::Mod),
            _ => None,
        };
        if let Some(f) = f2 {
            let a = self.args(args, 2, &what, pos)?;
            let d = self.reg();
            self.emit(Instr::F2 { f, d, a: a[0], b: a[1] });
            return Ok(d);
        }
        let f3 = match name {
            "clamp" => Some(F3::Clamp),
            "mix" => Some(F3::Mix),
            _ => None,
        };
        if let Some(f) = f3 {
            let a = self.args(args, 3, &what, pos)?;
            let d = self.reg();
            self.emit(Instr::F3 { f, d, a: a[0], b: a[1], c: a[2] });
            return Ok(d);
        }
        if name == "noise" {
            self.args(args, 0, &what, pos)?;
            let d = self.reg();
            self.emit(Instr::Noise { d });
            return Ok(d);
        }
        if self.objects.contains_key(name) || self.takes.iter().any(|t| t.name == name) {
            return Err(self.unknown(name, pos));
        }
        Err(self.err(pos, format!("there is no function `{name}`.{}", did_you_mean(name, FUNCTIONS.iter().map(|f| f.0)))))
    }

    fn method(&mut self, obj: &str, method: &str, args: Option<&[Expr]>, pos: Pos) -> Result<u32, Diag> {
        if let Some(t) = self.takes.iter().position(|t| t.name == obj) {
            let t = t as u16;
            let d = self.reg();
            match (method, args) {
                ("length", None) => self.emit(Instr::TakeLen { d, t }),
                ("read" | "l" | "r", Some(args)) => {
                    let a = self.args(args, 1, &format!("`{obj}.{method}`"), pos)?;
                    let ch = match method {
                        "read" => Channel::Mono,
                        "l" => Channel::Left,
                        _ => Channel::Right,
                    };
                    self.emit(Instr::Take { ch, d, t, at: a[0] });
                }
                _ => {
                    return Err(self.err(
                        pos,
                        format!(
                            "a take has `.read(seconds)` (both sides mixed), `.l(seconds)`, `.r(seconds)` and `.length`, not `.{method}`"
                        ),
                    ))
                }
            }
            return Ok(d);
        }
        let Some(&(kind, o)) = self.objects.get(obj) else {
            if self.lookup(obj).is_some() {
                return Err(self.err(pos, format!("`{obj}` is a number: it has no `.{method}`")));
            }
            return Err(self.unknown(obj, pos));
        };
        let d = self.reg();
        let name = format!("`{obj}.{method}`");
        match (kind, method, args) {
            (ObjKind::Delay, "read", Some(args)) => {
                let a = self.args(args, 1, &name, pos)?;
                self.emit(Instr::DelayRead { d, o, t: a[0] });
            }
            (ObjKind::Delay, "write", Some(args)) => {
                let a = self.args(args, 1, &name, pos)?;
                self.emit(Instr::DelayWrite { o, x: a[0] });
            }
            (ObjKind::Filter, "lp" | "hp" | "bp" | "notch", Some(args)) => {
                let a = self.args(args, 3, &name, pos)?;
                let mode = match method {
                    "lp" => FilterMode::Lp,
                    "hp" => FilterMode::Hp,
                    "bp" => FilterMode::Bp,
                    _ => FilterMode::Notch,
                };
                self.emit(Instr::Filter { mode, d, o, x: a[0], f: a[1], q: a[2] });
            }
            (ObjKind::Env, "adsr", Some(args)) => {
                let a = self.args(args, 4, &name, pos)?;
                self.emit(Instr::Adsr { d, o, a: a[0], dc: a[1], s: a[2], r: a[3] });
            }
            (ObjKind::Env, "done", None) => self.emit(Instr::EnvDone { d, o }),
            _ => {
                let (has, names): (&str, &[&str]) = match kind {
                    ObjKind::Delay => ("`.read(seconds)` and `.write(x)`", &["read", "write"]),
                    ObjKind::Filter => ("`.lp(x, cutoff, q)`, `.hp(…)`, `.bp(…)` and `.notch(…)`", &["lp", "hp", "bp", "notch"]),
                    ObjKind::Env => ("`.adsr(attack, decay, sustain, release)` and `.done`", &["adsr", "done"]),
                };
                let called = if args.is_none() { "" } else { "(…)" };
                let hint = did_you_mean(method, names.iter().copied());
                return Err(self.err(pos, format!("`{obj}` has {has}, not `.{method}{called}`.{hint}")));
            }
        }
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::parser::parse_node;

    fn compile(src: &str) -> Result<Program, Diag> {
        let n = parse_node(src)?;
        let (kind, block) = match (&n.voice, &n.process) {
            (Some(v), _) => (Kind::Voice, v),
            (None, Some(p)) => (Kind::Process, p),
            _ => panic!(),
        };
        compile_block(kind, block, &n.knobs, &n.takes, "test.node")
    }

    #[test]
    fn state_starts_once_and_code_runs_each_sample() {
        let p = compile("voice {\n var ph = freq * 0\n ph = wrap(ph + freq / rate)\n out = saw(ph)\n}").unwrap();
        assert!(!p.init.is_empty() && !p.code.is_empty());
    }

    #[test]
    fn mistakes_are_explained() {
        let msg = |src: &str| compile(src).unwrap_err().message;
        assert!(msg("knob cutoff 1 .. 2 = 1\nprocess {\n out = cutof\n}").contains("Did you mean `cutoff`"));
        assert!(msg("knob cutoff 1 .. 2 = 1\nprocess {\n cutoff = 1\n}").contains("is a knob"));
        assert!(msg("process {\n rate = 1\n}").contains("can be read, not set"));
        assert!(msg("process {\n out = freq\n}").contains("belongs to a voice"));
        assert!(msg("process {\n end\n}").contains("ends a voice"));
        assert!(msg("process {\n if 1 {\n var x = 1\n }\n}").contains("top level"));
        assert!(msg("process {\n out = sin(1, 2)\n}").contains("takes 1 value"));
        assert!(msg("process {\n out = sinn(1)\n}").contains("Did you mean `sin`"));
        assert!(msg("process {\n delay d 1\n out = d.peek(1)\n}").contains("`.read(seconds)`"));
        assert!(msg("process {\n filter f\n out = f.lpp(1, 2, 3)\n}").ends_with("not `.lpp(…)`. Did you mean `lp`?"));
        assert!(msg("process {\n env e\n}").contains("declare it in `voice`"));
        assert!(msg("process {\n let x = 1\n let x = 2\n}").contains("a `let` already"));
        assert!(msg("take t \"a.wav\"\nprocess {\n out = t\n}").contains("is a take"));
    }
}
