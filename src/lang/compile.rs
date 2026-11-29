//! An instrument's `voice` or `process` block, checked and turned into instructions for the VM.
//!
//! Every value is a number. Each block runs in a context: a file of number registers (its
//! built-in values, its knobs, its side inputs, its state, its temporaries) and its state objects.
//! State (`var`, `delay`, `filter`, `env`) is declared at the top level of a block and starts at
//! the beginning of the context: at a note's start for a voice, when the song starts for the sound
//! code.
//!
//! Short loops are written out when the code is read: their bounds are numbers known then, and in
//! each pass the counter is a number too, so `phase[i]` is one register and an index past an array's
//! end is a mistake before anything plays. Longer ones (and any other) run as the sound plays. Whatever can be worked out when the code is read is (a
//! constant `let`, `ratios.length - 1`, `2 * pi`): only what changes with the sound is left to run.
//! A node's own functions (`fn`) are written out where they are used, the same way.

use std::collections::HashMap;
use std::rc::Rc;

use super::parser::{BinOp, Block, Expr, FnDecl, KnobDecl, ObjKind, ObjectDecl, Pos, SideDecl, SoundDecl, Stmt, UnOp};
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
    pub const PREV: u32 = 13;
    pub const SINCE: u32 = 14;
    pub const LEGATO: u32 = 15;
    pub const VOICE_KNOBS: u32 = 16;
    // the sound code
    pub const IN: u32 = 3;
    pub const INL: u32 = 4;
    pub const INR: u32 = 5;
    pub const VOICES: u32 = 6;
    pub const LANE: u32 = 7;
    pub const POUT: u32 = 8;
    pub const POUTL: u32 = 9;
    pub const POUTR: u32 = 10;
    pub const VOICESL: u32 = 11;
    pub const VOICESR: u32 = 12;
    pub const PROCESS_KNOBS: u32 = 13;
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
            ("age", AGE, false, "seconds since the voice started"),
            (
                "from",
                FROM,
                false,
                "where `play` starts, in seconds; when playing starts in the middle of a note, how far into it (else 0 for notes)",
            ),
            ("prev", PREV, false, "the pitch of the node's note before this one (this note's own pitch for the first)"),
            ("since", SINCE, false, "seconds since this note began (with `legato`, a note can take over a voice: then less than `age`)"),
            ("legato", LEGATO, false, "1 when this note took over a held note's voice (with `legato`), else 0"),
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
            ("voicesl", VOICESL, false, "the voices' sum, left"),
            ("voicesr", VOICESR, false, "the voices' sum, right"),
            (
                "outl",
                POUTL,
                true,
                "the left side, set together with `outr`: the code then runs once a sample for both sides (`inl`, `inr`)",
            ),
            ("outr", POUTR, true, "the right side, with `outl`"),
        ],
    }
}

pub fn knob_base(kind: Kind) -> u32 {
    match kind {
        Kind::Voice => slot::VOICE_KNOBS,
        Kind::Process => slot::PROCESS_KNOBS,
    }
}

/// Where a voice's per-note values (`expression`) are, after its knobs.
pub fn expr_base(knobs: usize) -> u32 {
    slot::VOICE_KNOBS + knobs as u32
}

/// Where the side inputs are in the sound code, after the knobs: three registers each (this side,
/// left, right).
pub fn side_base(knobs: usize) -> u32 {
    slot::PROCESS_KNOBS + knobs as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F1 {
    BitNot,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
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
    Trunc,
    Sign,
    Wrap,
    Fold,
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
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Min,
    Max,
    Pow,
    Atan2,
    Mod,
    Blsaw,
    Blsquare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F3 {
    Clamp,
    Mix,
    Smoothstep,
}

/// The functions: name, arguments, what it does.
pub const FUNCTIONS: [(&str, &str, &str); 55] = [
    ("sin", "x", "sine of x (radians)"),
    ("cos", "x", "cosine of x (radians)"),
    ("tan", "x", "tangent of x (radians)"),
    ("asin", "x", "the angle whose sine is x"),
    ("acos", "x", "the angle whose cosine is x"),
    ("atan", "x", "the angle whose tangent is x"),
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
    ("trunc", "x", "x without its fraction (toward 0)"),
    ("sign", "x", "-1, 0 or 1"),
    ("wrap", "x", "x minus floor(x): a phase kept in 0 .. 1"),
    ("fold", "x", "x folded back into -1 .. 1 at its edges (a wavefolder)"),
    ("sine", "phase", "a sine wave at a phase 0 .. 1"),
    ("saw", "phase", "a sawtooth, -1 to 1, at a phase 0 .. 1 (plain: it aliases at high pitches; see `blsaw`)"),
    ("square", "phase", "a square wave, 1 then -1, at a phase 0 .. 1 (plain: see `blsquare`)"),
    ("tri", "phase", "a triangle wave, -1 to 1, at a phase 0 .. 1"),
    ("blsaw", "phase, step", "a sawtooth without aliasing: `step` is how far the phase moves a sample (freq / rate)"),
    ("blsquare", "phase, step", "a square wave without aliasing, `step` as for `blsaw`"),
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
    ("smoothstep", "a, b, x", "0 below a, 1 above b, an S-curve between"),
    ("noise", "", "white noise, -1 to 1: the same every time the project plays"),
    ("bitand", "a, b", "the bits both whole numbers have (as 64-bit integers, fractions dropped)"),
    ("bitor", "a, b", "the bits either has"),
    ("bitxor", "a, b", "the bits one of them has"),
    ("bitnot", "a", "the bits it does not have"),
    ("shl", "a, n", "the bits moved n places up (times 2^n)"),
    ("shr", "a, n", "the bits moved n places down (the sign kept)"),
    ("note_count", "", "in the sound code of a node with `in notes`: how many notes it holds now (each from its start to its end)"),
    ("note_pitch", "k", "the pitch of held note k (0 the one held longest), its bend in it"),
    ("note_vel", "k", "held note k's velocity"),
    ("note_age", "k", "seconds since held note k began"),
    ("note_id", "k", "a number held note k keeps while held, and no other note has: to tell when one comes and goes"),
    ("note_from", "k", "held note k's `from` (for `play`), in seconds"),
    ("note_value", "k, i", "held note k's own value i: 0 its bend in semitones, 1 on the node's `expression`s in the order declared"),
    (
        "fft",
        "re, im",
        "as a statement: the Fourier transform of two arrays (real and imaginary parts, the same power-of-two length), in place",
    ),
    (
        "ifft",
        "re, im",
        "as a statement: the inverse transform, in place, scaled by 1/length (so `fft` then `ifft` gives back what was there)",
    ),
    (
        "glide",
        "seconds",
        "in a voice: the pitch sliding from `prev` to `pitch` over that long since the note began (`mtof(glide(0.1))` for Hz)",
    ),
];

fn f1_of(name: &str) -> Option<F1> {
    Some(match name {
        "bitnot" => F1::BitNot,
        "sin" => F1::Sin,
        "cos" => F1::Cos,
        "tan" => F1::Tan,
        "asin" => F1::Asin,
        "acos" => F1::Acos,
        "atan" => F1::Atan,
        "tanh" => F1::Tanh,
        "exp" => F1::Exp,
        "log" => F1::Log,
        "log2" => F1::Log2,
        "log10" => F1::Log10,
        "sqrt" => F1::Sqrt,
        "abs" => F1::Abs,
        "floor" => F1::Floor,
        "ceil" => F1::Ceil,
        "round" => F1::Round,
        "trunc" => F1::Trunc,
        "sign" => F1::Sign,
        "wrap" => F1::Wrap,
        "fold" => F1::Fold,
        "sine" => F1::Sine,
        "saw" => F1::Saw,
        "square" => F1::Square,
        "tri" => F1::Tri,
        "mtof" => F1::Mtof,
        "ftom" => F1::Ftom,
        "dbtoa" => F1::Dbtoa,
        "atodb" => F1::Atodb,
        _ => return None,
    })
}

fn f2_of(name: &str) -> Option<F2> {
    Some(match name {
        "bitand" => F2::BitAnd,
        "bitor" => F2::BitOr,
        "bitxor" => F2::BitXor,
        "shl" => F2::Shl,
        "shr" => F2::Shr,
        "min" => F2::Min,
        "max" => F2::Max,
        "pow" => F2::Pow,
        "atan2" => F2::Atan2,
        "mod" => F2::Mod,
        "blsaw" => F2::Blsaw,
        "blsquare" => F2::Blsquare,
        _ => return None,
    })
}

fn f3_of(name: &str) -> Option<F3> {
    Some(match name {
        "clamp" => F3::Clamp,
        "mix" => F3::Mix,
        "smoothstep" => F3::Smoothstep,
        _ => return None,
    })
}

fn note_what(name: &str) -> Option<NoteWhat> {
    Some(match name {
        "note_count" => NoteWhat::Count,
        "note_pitch" => NoteWhat::Pitch,
        "note_vel" => NoteWhat::Vel,
        "note_age" => NoteWhat::Age,
        "note_id" => NoteWhat::Id,
        "note_from" => NoteWhat::From,
        "note_value" => NoteWhat::Value,
        _ => return None,
    })
}

fn wrap(x: f64) -> f64 {
    x - x.floor()
}

fn truth(c: bool) -> f64 {
    if c {
        1.0
    } else {
        0.0
    }
}

/// The remainder of a by b, never negative for b > 0 (0 when b is 0).
fn modulo(x: f64, y: f64) -> f64 {
    if y == 0.0 {
        0.0
    } else {
        x - y * (x / y).floor()
    }
}

/// What an operator gives: the VM and the compiler (working out constants) alike.
#[inline]
pub fn bin(op: BinOp, x: f64, y: f64) -> f64 {
    match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        BinOp::Div => x / y,
        BinOp::Mod => modulo(x, y),
        BinOp::Lt => truth(x < y),
        BinOp::Le => truth(x <= y),
        BinOp::Gt => truth(x > y),
        BinOp::Ge => truth(x >= y),
        BinOp::Eq => truth(x == y),
        BinOp::Ne => truth(x != y),
        BinOp::And => truth(x != 0.0 && y != 0.0),
        BinOp::Or => truth(x != 0.0 || y != 0.0),
    }
}

#[inline]
/// A value as the integer its bits are worked on as (a number that is not one is 0).
fn int(x: f64) -> i64 {
    if x.is_finite() {
        x as i64
    } else {
        0
    }
}

#[inline]
pub fn f1(f: F1, x: f64) -> f64 {
    match f {
        F1::BitNot => !int(x) as f64,
        F1::Sin => x.sin(),
        F1::Cos => x.cos(),
        F1::Tan => x.tan(),
        F1::Asin => x.asin(),
        F1::Acos => x.acos(),
        F1::Atan => x.atan(),
        F1::Tanh => x.tanh(),
        F1::Exp => x.exp(),
        F1::Log => x.ln(),
        F1::Log2 => x.log2(),
        F1::Log10 => x.log10(),
        F1::Sqrt => x.sqrt(),
        F1::Abs => x.abs(),
        F1::Floor => x.floor(),
        F1::Ceil => x.ceil(),
        F1::Round => x.round(),
        F1::Trunc => x.trunc(),
        F1::Sign => {
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
        F1::Wrap => wrap(x),
        F1::Fold => 1.0 - (4.0 * wrap((x + 1.0) / 4.0) - 2.0).abs(),
        F1::Sine => (std::f64::consts::TAU * x).sin(),
        F1::Saw => 2.0 * wrap(x) - 1.0,
        F1::Square => {
            if wrap(x) < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        F1::Tri => 1.0 - 4.0 * (wrap(x) - 0.5).abs(),
        F1::Mtof => 440.0 * ((x - 69.0) / 12.0).exp2(),
        F1::Ftom => 69.0 + 12.0 * (x / 440.0).log2(),
        F1::Dbtoa => 10f64.powf(x / 20.0),
        F1::Atodb => 20.0 * x.abs().max(1e-12).log10(),
    }
}

/// The correction that takes the step out of a sawtooth's jump (PolyBLEP): `t` the phase 0 .. 1,
/// `dt` how far it moves a sample.
fn blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

#[inline]
pub fn f2(f: F2, x: f64, y: f64) -> f64 {
    match f {
        F2::BitAnd => (int(x) & int(y)) as f64,
        F2::BitOr => (int(x) | int(y)) as f64,
        F2::BitXor => (int(x) ^ int(y)) as f64,
        F2::Shl => int(x).wrapping_shl(int(y).clamp(0, 63) as u32) as f64,
        F2::Shr => int(x).wrapping_shr(int(y).clamp(0, 63) as u32) as f64,
        F2::Min => x.min(y),
        F2::Max => x.max(y),
        F2::Pow => x.powf(y),
        F2::Atan2 => x.atan2(y),
        F2::Mod => modulo(x, y),
        F2::Blsaw | F2::Blsquare => {
            let t = wrap(x);
            let dt = if y.is_finite() { y.abs().clamp(1e-9, 0.5) } else { 1e-9 };
            if f == F2::Blsaw {
                2.0 * t - 1.0 - blep(t, dt)
            } else {
                let square = if t < 0.5 { 1.0 } else { -1.0 };
                square + blep(t, dt) - blep(wrap(t + 0.5), dt)
            }
        }
    }
}

#[inline]
pub fn f3(f: F3, x: f64, y: f64, z: f64) -> f64 {
    match f {
        F3::Clamp => x.max(y).min(z),
        F3::Mix => x + (y - x) * z,
        F3::Smoothstep => {
            let t = if y == x { truth(z >= y) } else { ((z - x) / (y - x)).clamp(0.0, 1.0) };
            t * t * (3.0 - 2.0 * t)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    Lp,
    Hp,
    Bp,
    Notch,
    Allpass,
    /// A bell: `g` dB at the frequency, nothing far from it.
    Peak,
    Lowshelf,
    Highshelf,
}

/// What `note_…` gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteWhat {
    Count,
    Pitch,
    Vel,
    Age,
    Id,
    From,
    Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Mono,
    Left,
    Right,
}

/// Which of a block's state objects an instruction works on: `first`, or one of the `count` from
/// it, picked as the sound plays by the register `i` (round past the end, as an array's place is).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Obj {
    pub first: u16,
    pub count: u16,
    pub i: Option<u32>,
}

impl Obj {
    pub fn one(first: u16) -> Self {
        Obj { first, count: 1, i: None }
    }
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
    /// `d` = the place `i` of the array at `base`, `len` long (an index past the end comes round).
    Load {
        d: u32,
        base: u32,
        len: u32,
        i: u32,
    },
    /// The place `i` of the array at `base` = `s`.
    Store {
        base: u32,
        len: u32,
        i: u32,
        s: u32,
    },
    /// About the notes a node holds (in its sound code): how many, or one of note `k`'s values
    /// (`i` for `note_value`).
    Note {
        what: NoteWhat,
        d: u32,
        k: u32,
        i: u32,
    },
    /// Every place of the array at `base` = `s`.
    Fill {
        base: u32,
        len: u32,
        s: u32,
    },
    /// The jump back to a loop's start: counted, so a loop that does not end is stopped.
    Back {
        to: u32,
    },
    /// The Fourier transform of the arrays at `re` and `im`, `len` long, in place.
    Fft {
        re: u32,
        im: u32,
        len: u32,
        inverse: bool,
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
        o: Obj,
        t: u32,
    },
    DelayWrite {
        o: Obj,
        x: u32,
    },
    Filter {
        mode: FilterMode,
        d: u32,
        o: Obj,
        x: u32,
        f: u32,
        q: u32,
        /// The gain in dB, for the shapes that take one.
        g: u32,
    },
    Adsr {
        d: u32,
        o: Obj,
        a: u32,
        dc: u32,
        s: u32,
        r: u32,
    },
    EnvDone {
        d: u32,
        o: Obj,
    },
    Sound {
        ch: Channel,
        d: u32,
        t: Obj,
        at: u32,
    },
    SoundLen {
        d: u32,
        t: Obj,
    },
    /// A sound's sample `i` exactly (no in-between), 0 outside it.
    SoundAt {
        ch: Channel,
        d: u32,
        t: Obj,
        i: u32,
    },
    SoundFrames {
        d: u32,
        t: Obj,
    },
    SoundRate {
        d: u32,
        t: Obj,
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
    /// Whether the block sets `outl` or `outr`: a voice in stereo; sound code that runs once a
    /// sample for both sides.
    pub stereo: bool,
    /// The same, compiled to native code (when it could be): what runs, the interpreter kept as the
    /// reference.
    pub native: Option<std::sync::Arc<super::jit::Native>>,
}

/// What a node declares besides its blocks, which its blocks can use.
#[derive(Debug, Clone, Copy)]
pub struct Decls<'a> {
    pub knobs: &'a [KnobDecl],
    /// Each note's own values, read by a voice after its knobs.
    pub exprs: &'a [KnobDecl],
    pub sounds: &'a [SoundDecl],
    pub sides: &'a [SideDecl],
    pub fns: &'a [FnDecl],
    /// The node's own kinds of object (`object allpass { … }`), its libraries' too.
    pub objects: &'a [ObjectDecl],
    /// Whether the node is given notes (`in notes`): its sound code can read them.
    pub notes: bool,
}

/// The most places an array has; the most passes the loops of a block written out when the code
/// is read make in all (any other loop runs as the sound plays).
pub const MOST_PLACES: usize = 1 << 20;
pub const MOST_PASSES: usize = 64;
/// The most state objects of a kind in one array.
pub const MOST_OBJECTS: usize = 256;

#[derive(Debug, Clone, Copy)]
enum Sym {
    Builtin(u32, bool),
    Knob(u32),
    /// A note's own value (`expression`), read by a voice.
    Expr(u32),
    Var(u32),
    Let(u32),
    /// A number known when the code is read: a loop's counter, a `let` of constants never set.
    Const(f64),
    /// The counter of a loop that runs as the sound plays.
    Counter(u32),
    Array {
        base: u32,
        len: u32,
    },
    Side(u32),
    /// A value given to a method: read, not set.
    Param(u32),
    /// A `var` (one place, `array` false) or an array (`len` places) of an object picked as the
    /// sound plays: the copies of it lie one after another from `base`, `total` places in all,
    /// and register `at` says which copy.
    Picked {
        base: u32,
        len: u32,
        total: u32,
        at: u32,
        array: bool,
    },
}

/// What a call to an object of the node's own comes to: its value (a method written out), or a
/// built-in object it holds, to be worked on.
enum Owned {
    Value(u32),
    Builtin(ObjKind, Obj),
}

/// Which of the objects of a kind (laid out together) one is: known when the code is read, or in
/// a register as the sound plays.
#[derive(Debug, Clone, Copy)]
enum At {
    Known(u32),
    Reg(u32),
}

/// Where the state of `n` objects of a kind lies.
struct Layout<'a> {
    kind: &'a ObjectDecl,
    n: u32,
    fields: Vec<(String, Field<'a>)>,
}

enum Field<'a> {
    /// A `var`: `n` places, one for each object.
    Var { base: u32, init: &'a Expr },
    /// An array of `len`: `n * len` places.
    Array { base: u32, len: u32, init: &'a Expr },
    /// Built-in objects, `per` of them for each object (`array` when declared with a count).
    Builtin { kind: ObjKind, first: u16, per: u16, array: bool },
    /// Objects of another kind, `per` for each.
    Inst { layout: Rc<Layout<'a>>, per: u32, array: bool },
}

#[derive(Debug, Clone, Copy)]
struct ObjDecl {
    kind: ObjKind,
    first: u16,
    count: u16,
    array: bool,
}

struct Comp<'a> {
    kind: Kind,
    file: &'a str,
    decls: Decls<'a>,
    /// The whole block: to know whether a `let` is ever set again.
    block: &'a [Stmt],
    scopes: Vec<HashMap<String, Sym>>,
    vars: HashMap<String, Sym>,
    objects: HashMap<String, ObjDecl>,
    /// The block's objects of the node's own kinds: where their state lies, and whether declared
    /// with a count.
    instances: HashMap<String, (Rc<Layout<'a>>, bool)>,
    /// For each function or method being written out: the object a method works on (none for a
    /// function).
    frames: Vec<Option<(Rc<Layout<'a>>, At)>>,
    /// The node's file (a library's function or object says its own).
    node_file: &'a str,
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
    passes: usize,
    /// The functions being written out, innermost last; inside one, only the scopes from `floor`
    /// on are seen (its own values), and none of the block's state.
    inlining: Vec<String>,
    floor: usize,
    /// The loops being compiled, innermost last: their `break`s and `continue`s, to be pointed at
    /// the loop's end and its next pass.
    loops: Vec<(Vec<u32>, Vec<u32>)>,
}

pub fn compile_block(kind: Kind, block: &Block, decls: Decls, file: &str) -> Result<Program, Diag> {
    let base = match kind {
        Kind::Voice => expr_base(decls.knobs.len()) + decls.exprs.len() as u32,
        Kind::Process => side_base(decls.knobs.len()) + 3 * decls.sides.len() as u32,
    };
    let mut c = Comp {
        kind,
        file,
        decls,
        block: &block.stmts,
        scopes: Vec::new(),
        vars: HashMap::new(),
        objects: HashMap::new(),
        instances: HashMap::new(),
        frames: Vec::new(),
        node_file: file,
        consts: HashMap::new(),
        presets: Vec::new(),
        nregs: base,
        delays: Vec::new(),
        filters: 0,
        envs: 0,
        init: Vec::new(),
        code: Vec::new(),
        in_init: false,
        stereo: false,
        passes: 0,
        inlining: Vec::new(),
        floor: 0,
        loops: Vec::new(),
    };
    // Sound code that sets `outl` or `outr` runs once a sample for both sides.
    c.stereo = kind == Kind::Process && (sets(&block.stmts, "outl") || sets(&block.stmts, "outr"));
    c.scopes.push(HashMap::new());
    // State first, so that it can be used anywhere in the block.
    for stmt in &block.stmts {
        match stmt {
            Stmt::Var(name, size, init, pos) => {
                c.check_new_name(name, *pos)?;
                let len = match (size, init) {
                    (Some(size), _) => {
                        let n = c.count(size, MOST_PLACES, "an array's size")?;
                        if let Expr::List(items, _) = init {
                            if items.len() != n {
                                return Err(c.err(*pos, format!("`{name}` has {n} places but {} values to start with", items.len())));
                            }
                        }
                        Some(n)
                    }
                    (None, Expr::List(items, lpos)) => {
                        if items.is_empty() || items.len() > MOST_PLACES {
                            return Err(c.err(*lpos, format!("an array has 1 to {MOST_PLACES} places")));
                        }
                        Some(items.len())
                    }
                    (None, _) => None,
                };
                let sym = match len {
                    Some(n) => {
                        let base = c.nregs;
                        c.nregs += n as u32;
                        Sym::Array { base, len: n as u32 }
                    }
                    None => Sym::Var(c.reg()),
                };
                c.vars.insert(name.clone(), sym);
            }
            Stmt::Object(obj, name, count, seconds, pos) => {
                c.check_new_name(name, *pos)?;
                if *obj == ObjKind::Env && kind == Kind::Process {
                    return Err(c.err(*pos, "an `env` follows a note's gate: declare it in `voice`"));
                }
                let n = match count {
                    Some(e) => c.count(e, MOST_OBJECTS, "how many there are")?,
                    None => 1,
                };
                let first = match obj {
                    ObjKind::Delay => {
                        c.delays.extend(std::iter::repeat_n(*seconds, n));
                        c.delays.len() - n
                    }
                    ObjKind::Filter => {
                        c.filters += n as u16;
                        c.filters as usize - n
                    }
                    ObjKind::Env => {
                        c.envs += n as u16;
                        c.envs as usize - n
                    }
                };
                c.objects.insert(name.clone(), ObjDecl { kind: *obj, first: first as u16, count: n as u16, array: count.is_some() });
            }
            Stmt::Instance(of, name, count, pos) => {
                c.check_new_name(name, *pos)?;
                let n = match count {
                    Some(e) => c.count(e, MOST_PLACES, "how many there are")?,
                    None => 1,
                };
                let kind = c.object_kind(of, *pos)?;
                let layout = c.lay_out(kind, n as u32, &mut Vec::new())?;
                c.instances.insert(name.clone(), (layout, count.is_some()));
            }
            _ => {}
        }
    }
    c.in_init = true;
    for stmt in &block.stmts {
        if let Stmt::Var(name, _, init, _) = stmt {
            match c.vars[name] {
                Sym::Var(target) => {
                    let r = c.expr(init)?;
                    c.emit(Instr::Copy { d: target, s: r });
                }
                Sym::Array { base, len } => match init {
                    Expr::List(items, _) => {
                        for (k, item) in items.iter().enumerate() {
                            let r = c.expr(item)?;
                            c.emit(Instr::Copy { d: base + k as u32, s: r });
                        }
                    }
                    one => {
                        // (worked out once, every place the same)
                        let s = c.expr(one)?;
                        c.emit(Instr::Fill { base, len, s });
                    }
                },
                _ => unreachable!(),
            }
        }
    }
    // The objects' state starts, in the order they were declared.
    for stmt in &block.stmts {
        if let Stmt::Instance(_, name, _, _) = stmt {
            let layout = c.instances[name].0.clone();
            c.start(&layout)?;
        }
    }
    c.in_init = false;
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
        native: None,
    })
}

/// Whether a statement among `stmts` (or inside them) sets `name`.
fn sets(stmts: &[Stmt], name: &str) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Assign { name: n, .. } => n == name,
        Stmt::If(_, a, b, _) => sets(a, name) || sets(b, name),
        Stmt::For(_, _, _, body, _) | Stmt::While(_, body, _) => sets(body, name),
        _ => false,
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

    /// A whole number known when the code is read, from 1 to `most`.
    fn count(&self, e: &Expr, most: usize, what: &str) -> Result<usize, Diag> {
        match self.konst(e) {
            Some(v) if v.fract() == 0.0 && v >= 1.0 && v <= most as f64 => Ok(v as usize),
            Some(v) => Err(self.err(e.pos(), format!("{what} is a whole number from 1 to {most}, not {v}"))),
            None => Err(self.err(e.pos(), format!("{what} must be known when the code is read: a number, or worked out from numbers"))),
        }
    }

    fn known_names(&self) -> Vec<String> {
        let mut names: Vec<String> = builtins(self.kind).iter().map(|b| b.0.to_string()).collect();
        names.extend(self.decls.knobs.iter().map(|k| k.name.clone()));
        names.extend(self.vars.keys().cloned());
        names.extend(self.scopes.iter().flat_map(|s| s.keys().cloned()));
        if self.kind == Kind::Process {
            names.extend(self.decls.sides.iter().map(|s| s.name.clone()));
        }
        names
    }

    fn check_new_name(&self, name: &str, pos: Pos) -> Result<(), Diag> {
        let taken = if builtins(self.kind).iter().any(|b| b.0 == name) {
            Some("a built-in value")
        } else if self.decls.knobs.iter().any(|k| k.name == name) {
            Some("a knob")
        } else if self.decls.exprs.iter().any(|k| k.name == name) {
            Some("a note's own value (`expression`)")
        } else if self.decls.sounds.iter().any(|t| t.name == name) {
            Some("a sound")
        } else if self.decls.sides.iter().any(|s| s.name == name) {
            Some("a side input")
        } else if self.inlining.is_empty()
            && (self.vars.contains_key(name) || self.objects.contains_key(name) || self.instances.contains_key(name))
        {
            Some("declared already")
        } else if self.scopes[self.floor..].iter().any(|s| s.contains_key(name)) {
            Some("in use already (a `let`, or a loop's counter)")
        } else if FUNCTIONS.iter().any(|f| f.0 == name) || self.decls.fns.iter().any(|f| f.name == name) {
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
        for scope in self.scopes[self.floor..].iter().rev() {
            if let Some(s) = scope.get(name) {
                return Some(*s);
            }
        }
        if self.inlining.is_empty() {
            if let Some(s) = self.vars.get(name) {
                return Some(*s);
            }
        }
        if let Some(i) = self.decls.knobs.iter().position(|k| k.name == name) {
            return Some(Sym::Knob(knob_base(self.kind) + i as u32));
        }
        if self.kind == Kind::Voice {
            if let Some(i) = self.decls.exprs.iter().position(|k| k.name == name) {
                return Some(Sym::Expr(expr_base(self.decls.knobs.len()) + i as u32));
            }
        }
        if self.kind == Kind::Process {
            if let Some(i) = self.decls.sides.iter().position(|s| s.name == name) {
                return Some(Sym::Side(side_base(self.decls.knobs.len()) + 3 * i as u32));
            }
        }
        builtins(self.kind).iter().find(|b| b.0 == name).map(|b| Sym::Builtin(b.1, b.2))
    }

    fn unknown(&self, name: &str, pos: Pos) -> Diag {
        if self.decls.sounds.iter().any(|t| t.name == name) {
            return self.err(pos, format!("`{name}` is a sound: read it with `{name}.read(seconds)`"));
        }
        if let Some(o) = self.objects.get(name) {
            if !self.inlining.is_empty() {
                return self.err(pos, format!("`{name}` is a state object: a function cannot use one (it has no state of its own)"));
            }
            let how = match o.kind {
                ObjKind::Delay => "`.read(seconds)` and `.write(x)`",
                ObjKind::Filter => {
                    "`.lp(x, cutoff, q)`, `.hp`, `.bp`, `.notch`, `.allpass`, or `.peak(x, freq, q, db)`, `.lowshelf`, `.highshelf`"
                }
                ObjKind::Env => "`.adsr(attack, decay, sustain, release)` and `.done`",
            };
            let which = if o.array { format!(" (one of them: `{name}[i]…`)") } else { String::new() };
            return self.err(pos, format!("`{name}` is a state object: use it with {how}{which}"));
        }
        if !self.inlining.is_empty() && self.vars.contains_key(name) {
            return self.err(
                pos,
                format!(
                    "`{name}` is the block's state: a function sees only its own values, the knobs and the built-in values (give it `{name}` as a value)"
                ),
            );
        }
        if self.kind == Kind::Process && self.decls.exprs.iter().any(|k| k.name == name) {
            return self.err(pos, format!("`{name}` is a value of each note's own (`expression`): a voice reads it, not the sound code"));
        }
        if self.kind == Kind::Voice && self.decls.sides.iter().any(|s| s.name == name) {
            return self.err(pos, format!("`{name}` is a side input: the sound code (`process`) hears it, not a voice"));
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

    /// A value worked out when the code is read, when it can be: numbers, loop counters, `let`s of
    /// such, `pi`, the length of an array, and what the pure functions make of them.
    fn konst(&self, e: &Expr) -> Option<f64> {
        match e {
            Expr::Num(v, _) => Some(*v),
            Expr::Name(name, _) => match self.lookup(name)? {
                Sym::Const(v) => Some(v),
                Sym::Builtin(slot::PI, _) => Some(std::f64::consts::PI),
                Sym::Builtin(slot::TAU, _) => Some(std::f64::consts::TAU),
                _ => None,
            },
            Expr::Unary(UnOp::Neg, a, _) => Some(-self.konst(a)?),
            Expr::Unary(UnOp::Not, a, _) => Some(truth(self.konst(a)? == 0.0)),
            Expr::Binary(op, a, b, _) => Some(bin(*op, self.konst(a)?, self.konst(b)?)),
            Expr::Cond(c, a, b, _) => {
                if self.konst(c)? != 0.0 {
                    self.konst(a)
                } else {
                    self.konst(b)
                }
            }
            Expr::Call(name, args, _) => {
                let v: Option<Vec<f64>> = args.iter().map(|a| self.konst(a)).collect();
                let v = v?;
                match (v.len(), f1_of(name), f2_of(name), f3_of(name)) {
                    (1, Some(f), _, _) => Some(f1(f, v[0])),
                    (2, _, Some(f), _) => Some(f2(f, v[0], v[1])),
                    (3, _, _, Some(f)) => Some(f3(f, v[0], v[1], v[2])),
                    _ => None,
                }
            }
            Expr::Method { obj, index, name, args: None, .. } if (name == "count" || name == "id") && self.sound_of(obj).is_some() => {
                let (first, count, _) = self.sound_of(obj)?;
                match (name.as_str(), index) {
                    ("count", None) => Some(count as f64),
                    ("id", None) => Some(first as f64),
                    ("id", Some(i)) => {
                        let k = self.konst(i)?;
                        (k.fract() == 0.0 && k >= 0.0 && k < count as f64).then_some(first as f64 + k)
                    }
                    _ => None,
                }
            }
            Expr::Method { obj, index: None, name, args: None, .. } if name == "length" => match self.lookup(obj) {
                Some(Sym::Array { len, .. }) | Some(Sym::Picked { len, array: true, .. }) => Some(len as f64),
                Some(_) => None,
                None => self
                    .objects
                    .get(obj)
                    .filter(|o| o.array && self.inlining.is_empty())
                    .map(|o| o.count as f64)
                    .or_else(|| self.instances.get(obj).filter(|i| i.1 && self.inlining.is_empty()).map(|i| i.0.n as f64))
                    .or_else(|| match self.frames.last()?.as_ref()?.0.fields.iter().find(|f| f.0 == *obj)?.1 {
                        Field::Builtin { per, array: true, .. } => Some(per as f64),
                        Field::Inst { per, array: true, .. } => Some(per as f64),
                        _ => None,
                    }),
            },
            _ => None,
        }
    }

    /// A place in an array known when the code is read, checked.
    /// Place `index` of the copy register `at` says, of an array `len` long: the place among
    /// all the copies (checked when known, else round past the end).
    fn picked_place(&mut self, name: &str, len: u32, at: u32, index: &Expr) -> Result<u32, Diag> {
        let j = match self.place(name, len, index)? {
            Some(k) => self.constant(k as f64),
            None => {
                let v = self.expr(index)?;
                let n = self.constant(len as f64);
                let m = self.reg();
                self.emit(Instr::Bin { op: BinOp::Mod, d: m, a: v, b: n });
                m
            }
        };
        let n = self.constant(len as f64);
        let off = self.reg();
        self.emit(Instr::Bin { op: BinOp::Mul, d: off, a: at, b: n });
        let i = self.reg();
        self.emit(Instr::Bin { op: BinOp::Add, d: i, a: off, b: j });
        Ok(i)
    }

    fn place(&self, name: &str, len: u32, index: &Expr) -> Result<Option<u32>, Diag> {
        let Some(k) = self.konst(index) else { return Ok(None) };
        if k.fract() != 0.0 || k < 0.0 || k >= len as f64 {
            return Err(self.err(index.pos(), format!("`{name}` has {len} places, 0 .. {}: there is no place {k}", len - 1)));
        }
        Ok(Some(k as u32))
    }

    fn stmts(&mut self, stmts: &[Stmt], top: bool) -> Result<(), Diag> {
        for stmt in stmts {
            match stmt {
                Stmt::Var(_, _, _, pos) | Stmt::Object(_, _, _, _, pos) | Stmt::Instance(_, _, _, pos) => {
                    if !top || self.frames.last().is_some_and(|f| f.is_some()) {
                        let where_ = if self.frames.last().is_some_and(|f| f.is_some()) {
                            "at the top of the object, before its methods"
                        } else {
                            "at the top level of the block"
                        };
                        return Err(self.err(*pos, format!("declare state (`var`, `delay`, `filter`, `env`, objects) {where_}")));
                    }
                }
                Stmt::Let(name, e, pos) => {
                    self.check_new_name(name, *pos)?;
                    let set_later = sets(self.block, name);
                    let sym = match e {
                        Expr::List(items, lpos) => {
                            if items.is_empty() || items.len() > MOST_PLACES {
                                return Err(self.err(*lpos, format!("an array has 1 to {MOST_PLACES} places")));
                            }
                            let base = self.nregs;
                            self.nregs += items.len() as u32;
                            let known: Option<Vec<f64>> = items.iter().map(|i| self.konst(i)).collect();
                            match known {
                                // (numbers that are never changed: there from the start, nothing to do each sample)
                                Some(values) if !set_later => {
                                    for (k, v) in values.into_iter().enumerate() {
                                        self.presets.push((base + k as u32, v));
                                    }
                                }
                                _ => {
                                    for (k, item) in items.iter().enumerate() {
                                        let r = self.expr(item)?;
                                        self.emit(Instr::Copy { d: base + k as u32, s: r });
                                    }
                                }
                            }
                            Sym::Array { base, len: items.len() as u32 }
                        }
                        _ => match self.konst(e) {
                            Some(v) if !set_later => Sym::Const(v),
                            _ => {
                                let r = self.expr(e)?;
                                let slot = self.reg();
                                self.emit(Instr::Copy { d: slot, s: r });
                                Sym::Let(slot)
                            }
                        },
                    };
                    self.scopes.last_mut().unwrap().insert(name.clone(), sym);
                }
                Stmt::Assign { name, index, op, value, pos } => self.assign(name, index.as_ref(), *op, value, *pos)?,
                Stmt::If(cond, then, other, _) => {
                    if let Some(c) = self.konst(cond) {
                        // (known when the code is read: only the branch taken is kept)
                        self.scopes.push(HashMap::new());
                        self.stmts(if c != 0.0 { then } else { other }, false)?;
                        self.scopes.pop();
                        continue;
                    }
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
                Stmt::For(var, from, to, body, pos) => {
                    self.check_new_name(var, *pos)?;
                    let whole = |v: f64| v.fract() == 0.0 && v.abs() < 1e9;
                    let known = match (self.konst(from), self.konst(to)) {
                        (Some(a), Some(b)) if whole(a) && whole(b) => Some((a as i64, b as i64)),
                        (Some(v), _) | (_, Some(v)) if !whole(v) => {
                            return Err(self.err(*pos, format!("a loop counts in whole numbers, not {v}")));
                        }
                        _ => None,
                    };
                    match known {
                        // Known when the code is read and short: written out, the counter a number.
                        Some((a, b)) if b < a || self.passes + (b - a + 1) as usize <= MOST_PASSES => {
                            self.passes += (b - a + 1).max(0) as usize;
                            self.loops.push((Vec::new(), Vec::new()));
                            for v in a..=b {
                                self.scopes.push(HashMap::from([(var.clone(), Sym::Const(v as f64))]));
                                self.stmts(body, false)?;
                                self.scopes.pop();
                                let next = self.here();
                                for c in std::mem::take(&mut self.loops.last_mut().unwrap().1) {
                                    self.patch(c, next);
                                }
                            }
                            let (breaks, _) = self.loops.pop().unwrap();
                            let end = self.here();
                            for b in breaks {
                                self.patch(b, end);
                            }
                        }
                        // Else it runs as the sound plays.
                        _ => {
                            let i = self.reg();
                            let first = self.expr(from)?;
                            self.emit(Instr::Copy { d: i, s: first });
                            let last = self.reg();
                            let l = self.expr(to)?;
                            self.emit(Instr::Copy { d: last, s: l });
                            let start = self.here();
                            let more = self.reg();
                            self.emit(Instr::Bin { op: BinOp::Le, d: more, a: i, b: last });
                            let jz = self.here();
                            self.emit(Instr::Jz { c: more, to: 0 });
                            self.loops.push((Vec::new(), Vec::new()));
                            self.scopes.push(HashMap::from([(var.clone(), Sym::Counter(i))]));
                            self.stmts(body, false)?;
                            self.scopes.pop();
                            let next = self.here();
                            let one = self.constant(1.0);
                            self.emit(Instr::Bin { op: BinOp::Add, d: i, a: i, b: one });
                            self.emit(Instr::Back { to: start });
                            let end = self.here();
                            self.patch(jz, end);
                            let (breaks, continues) = self.loops.pop().unwrap();
                            breaks.into_iter().for_each(|b| self.patch(b, end));
                            continues.into_iter().for_each(|c| self.patch(c, next));
                        }
                    }
                }
                Stmt::While(cond, body, _) => {
                    let start = self.here();
                    let c = self.expr(cond)?;
                    let jz = self.here();
                    self.emit(Instr::Jz { c, to: 0 });
                    self.loops.push((Vec::new(), Vec::new()));
                    self.scopes.push(HashMap::new());
                    self.stmts(body, false)?;
                    self.scopes.pop();
                    let next = self.here();
                    self.emit(Instr::Back { to: start });
                    let end = self.here();
                    self.patch(jz, end);
                    let (breaks, continues) = self.loops.pop().unwrap();
                    breaks.into_iter().for_each(|b| self.patch(b, end));
                    continues.into_iter().for_each(|c| self.patch(c, next));
                }
                Stmt::Break(pos) | Stmt::Continue(pos) => {
                    if self.loops.is_empty() {
                        return Err(self.err(*pos, "`break` and `continue` belong in a loop (`for`, `while`)"));
                    }
                    let at = self.here();
                    self.emit(Instr::Jmp { to: 0 });
                    let lp = self.loops.last_mut().unwrap();
                    if matches!(stmt, Stmt::Break(_)) {
                        lp.0.push(at);
                    } else {
                        lp.1.push(at);
                    }
                }
                Stmt::End(pos) => {
                    if self.kind != Kind::Voice {
                        return Err(self.err(*pos, "`end` ends a voice: it belongs in `voice`"));
                    }
                    self.emit(Instr::End);
                }
                Stmt::Expr(Expr::Call(name, args, pos), _) => match name.as_str() {
                    "fft" | "ifft" => self.fft(args, name == "ifft", *pos)?,
                    _ => {
                        return Err(
                            self.err(*pos, format!("`{name}(…)` gives a value, which is not used here: `let x = {name}(…)`, or `x = …`"))
                        )
                    }
                },
                Stmt::Expr(e, _) => {
                    self.expr(e)?;
                }
            }
        }
        Ok(())
    }

    /// `fft(re, im)`: two arrays of one power-of-two length, transformed in place.
    fn fft(&mut self, args: &[Expr], inverse: bool, pos: Pos) -> Result<(), Diag> {
        let what = if inverse { "ifft" } else { "fft" };
        let arrays: Vec<(u32, u32)> = args
            .iter()
            .map(|a| match a {
                Expr::Name(n, p) => match self.lookup(n) {
                    Some(Sym::Array { base, len }) => Ok((base, len)),
                    _ => Err(self.err(*p, format!("`{what}` works on two arrays: `{n}` is not one"))),
                },
                other => Err(self.err(other.pos(), format!("`{what}` works on two arrays, by name: `{what}(re, im)`"))),
            })
            .collect::<Result<_, _>>()?;
        let [(re, a), (im, b)] = arrays[..] else {
            return Err(self.err(pos, format!("`{what}` takes two arrays: the real parts and the imaginary parts")));
        };
        if a != b || !a.is_power_of_two() || a < 2 {
            return Err(self.err(pos, format!("`{what}`'s arrays have one length, a power of two from 2: here {a} and {b}")));
        }
        self.emit(Instr::Fft { re, im, len: a, inverse });
        Ok(())
    }

    fn assign(&mut self, name: &str, index: Option<&Expr>, op: Option<BinOp>, value: &Expr, pos: Pos) -> Result<(), Diag> {
        self.one_side(name, pos)?;
        if self.frames.last().is_some_and(|f| f.is_some()) && matches!(self.lookup(name), Some(Sym::Builtin(..))) {
            return Err(self.err(pos, format!("a method sets its object's state and its own `let`s: `{name}` is the block's to set")));
        }
        let target = match self.lookup(name) {
            Some(Sym::Param(_)) => {
                return Err(self.err(pos, format!("`{name}` is a value given to the method: it cannot be set (a `let` can be)")))
            }
            Some(Sym::Picked { base, len, total, at, array }) => {
                let i = match (array, index) {
                    (true, Some(index)) => self.picked_place(name, len, at, index)?,
                    (true, None) => return Err(self.err(pos, format!("`{name}` is an array of {len}: set one place, as `{name}[i] = …`"))),
                    (false, Some(i)) => return Err(self.err(i.pos(), format!("`{name}` is one number, not an array"))),
                    (false, None) => at,
                };
                let v = self.expr(value)?;
                let s = match op {
                    Some(op) => {
                        let old = self.reg();
                        self.emit(Instr::Load { d: old, base, len: total, i });
                        let d = self.reg();
                        self.emit(Instr::Bin { op, d, a: old, b: v });
                        d
                    }
                    None => v,
                };
                self.emit(Instr::Store { base, len: total, i, s });
                return Ok(());
            }
            Some(Sym::Var(r)) | Some(Sym::Let(r)) | Some(Sym::Builtin(r, true)) => {
                if let Some(i) = index {
                    return Err(self.err(i.pos(), format!("`{name}` is one number, not an array")));
                }
                r
            }
            Some(Sym::Array { base, len }) => {
                let Some(index) = index else {
                    return Err(self.err(pos, format!("`{name}` is an array of {len}: set one place, as `{name}[i] = …`")));
                };
                match self.place(name, len, index)? {
                    Some(k) => base + k,
                    None => {
                        // A place worked out as the sound plays.
                        let i = self.expr(index)?;
                        let v = self.expr(value)?;
                        let s = match op {
                            Some(op) => {
                                let old = self.reg();
                                self.emit(Instr::Load { d: old, base, len, i });
                                let d = self.reg();
                                self.emit(Instr::Bin { op, d, a: old, b: v });
                                d
                            }
                            None => v,
                        };
                        self.emit(Instr::Store { base, len, i, s });
                        return Ok(());
                    }
                }
            }
            Some(Sym::Counter(_)) => {
                return Err(self.err(pos, format!("`{name}` counts the loop: it cannot be set (`break` leaves the loop)")))
            }
            Some(Sym::Const(_)) => {
                return Err(self.err(
                    pos,
                    format!("`{name}` is known when the code is read (a loop's counter, or a value of a function): it cannot be set"),
                ))
            }
            Some(Sym::Knob(_)) => {
                return Err(self.err(pos, format!("`{name}` is a knob: commands set it (`set`, `ramp`), the code only reads it")))
            }
            Some(Sym::Expr(_)) => {
                return Err(self.err(pos, format!("`{name}` is a note's own value: commands to the note set it, the code only reads it")))
            }
            Some(Sym::Side(_)) => return Err(self.err(pos, format!("`{name}` is a side input: it can be read, not set"))),
            Some(Sym::Builtin(_, false)) => return Err(self.err(pos, format!("`{name}` is a built-in value: it can be read, not set"))),
            None => return Err(self.unknown(name, pos)),
        };
        if self.kind == Kind::Voice && (target == slot::OUTL || target == slot::OUTR) {
            self.stereo = true;
        }
        let v = self.expr(value)?;
        match op {
            Some(op) => self.emit(Instr::Bin { op, d: target, a: target, b: v }),
            None => self.emit(Instr::Copy { d: target, s: v }),
        }
        Ok(())
    }

    /// In sound code that runs once for both sides, what belongs to one side has no meaning.
    fn one_side(&self, name: &str, pos: Pos) -> Result<(), Diag> {
        let side = matches!(name, "in" | "lane" | "voices" | "out") || self.decls.sides.iter().any(|s| s.name == name);
        if self.kind == Kind::Process && self.stereo && side && self.inlining.is_empty() {
            return Err(self.err(
                pos,
                format!(
                    "this sound code sets `outl`/`outr`, so it runs once a sample for both sides: `{name}` (one side's) has no meaning; \
                     use `inl`/`inr`, `voicesl`/`voicesr`, `key.l`/`key.r`"
                ),
            ));
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<u32, Diag> {
        if let Some(v) = self.konst(e) {
            return Ok(self.constant(v));
        }
        if let Expr::Name(name, pos) = e {
            self.one_side(name, *pos)?;
        }
        match e {
            Expr::Num(v, _) => Ok(self.constant(*v)),
            Expr::Name(name, pos) => match self.lookup(name) {
                Some(Sym::Var(r))
                | Some(Sym::Let(r))
                | Some(Sym::Knob(r))
                | Some(Sym::Expr(r))
                | Some(Sym::Builtin(r, _))
                | Some(Sym::Side(r))
                | Some(Sym::Param(r))
                | Some(Sym::Counter(r)) => Ok(r),
                Some(Sym::Picked { base, total, at, array: false, .. }) => {
                    let d = self.reg();
                    self.emit(Instr::Load { d, base, len: total, i: at });
                    Ok(d)
                }
                Some(Sym::Picked { len, .. }) => {
                    Err(self.err(*pos, format!("`{name}` is an array of {len}: read one place, as `{name}[i]`")))
                }
                Some(Sym::Const(v)) => Ok(self.constant(v)),
                Some(Sym::Array { len, .. }) => {
                    Err(self.err(*pos, format!("`{name}` is an array of {len}: read one place, as `{name}[i]`")))
                }
                None => Err(self.unknown(name, *pos)),
            },
            Expr::Index(name, index, pos) => match self.lookup(name) {
                Some(Sym::Array { base, len }) => match self.place(name, len, index)? {
                    Some(k) => Ok(base + k),
                    None => {
                        let i = self.expr(index)?;
                        let d = self.reg();
                        self.emit(Instr::Load { d, base, len, i });
                        Ok(d)
                    }
                },
                Some(Sym::Picked { base, len, total, at, array: true }) => {
                    let i = self.picked_place(name, len, at, index)?;
                    let d = self.reg();
                    self.emit(Instr::Load { d, base, len: total, i });
                    Ok(d)
                }
                Some(_) => Err(self.err(*pos, format!("`{name}` is one number, not an array"))),
                None => Err(self.unknown(name, *pos)),
            },
            Expr::List(_, pos) => {
                Err(self.err(*pos, "a list `[ … ]` gives an array its values, as in `var g = [1, 0.5]` or `let ratios = [1, 2.76]`"))
            }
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
            Expr::Method { obj, index, name, args, pos } => self.method(obj, index.as_deref(), name, args.as_deref(), *pos),
        }
    }

    fn args(&mut self, args: &[Expr], want: usize, what: &str, pos: Pos) -> Result<Vec<u32>, Diag> {
        if args.len() != want {
            return Err(self.err(pos, format!("{what} takes {want} value{}, not {}", if want == 1 { "" } else { "s" }, args.len())));
        }
        args.iter().map(|a| self.expr(a)).collect()
    }

    fn call(&mut self, name: &str, args: &[Expr], pos: Pos) -> Result<u32, Diag> {
        let what = format!("`{name}`");
        if let Some(f) = f1_of(name) {
            let a = self.args(args, 1, &what, pos)?;
            let d = self.reg();
            self.emit(Instr::F1 { f, d, a: a[0] });
            return Ok(d);
        }
        if let Some(f) = f2_of(name) {
            let a = self.args(args, 2, &what, pos)?;
            let d = self.reg();
            self.emit(Instr::F2 { f, d, a: a[0], b: a[1] });
            return Ok(d);
        }
        if let Some(f) = f3_of(name) {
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
        if let Some(what) = note_what(name) {
            if self.kind != Kind::Process || !self.decls.notes {
                return Err(self
                    .err(pos, format!("`{name}` reads the notes a node holds: in the sound code (`process`) of a node with `in notes`")));
            }
            let want = match what {
                NoteWhat::Count => 0,
                NoteWhat::Value => 2,
                _ => 1,
            };
            let a = self.args(args, want, &format!("`{name}`"), pos)?;
            let zero = self.constant(0.0);
            let d = self.reg();
            self.emit(Instr::Note { what, d, k: a.first().copied().unwrap_or(zero), i: a.get(1).copied().unwrap_or(zero) });
            return Ok(d);
        }
        if name == "glide" {
            if self.kind != Kind::Voice {
                return Err(self.err(pos, "`glide` slides a note's pitch: it belongs in `voice`"));
            }
            // prev + (pitch - prev) * clamp(since / seconds, 0, 1)
            let t = self.args(args, 1, &what, pos)?[0];
            let (prev, pitch, since) = (slot::PREV, slot::PITCH, slot::SINCE);
            let tiny = self.constant(1e-9);
            let (zero, one) = (self.constant(0.0), self.constant(1.0));
            let seconds = self.reg();
            self.emit(Instr::F2 { f: F2::Max, d: seconds, a: t, b: tiny });
            let part = self.reg();
            self.emit(Instr::Bin { op: BinOp::Div, d: part, a: since, b: seconds });
            let kept = self.reg();
            self.emit(Instr::F3 { f: F3::Clamp, d: kept, a: part, b: zero, c: one });
            let d = self.reg();
            self.emit(Instr::F3 { f: F3::Mix, d, a: prev, b: pitch, c: kept });
            return Ok(d);
        }
        if let Some(d) = self.sound_call(name, args, pos)? {
            return Ok(d);
        }
        if let Some(f) = self.decls.fns.iter().find(|f| f.name == name) {
            return self.inline(f, args, pos);
        }
        if self.objects.contains_key(name) || self.decls.sounds.iter().any(|t| t.name == name) {
            return Err(self.unknown(name, pos));
        }
        let sounds =
            ["sound_read", "sound_l", "sound_r", "sound_l_at", "sound_r_at", "sound_length", "sound_frames", "sound_rate", "sound_count"];
        let all = FUNCTIONS.iter().map(|f| f.0).chain(sounds).chain(self.decls.fns.iter().map(|f| f.name.as_str()));
        Err(self.err(pos, format!("there is no function `{name}`.{}", did_you_mean(name, all))))
    }

    /// A function of the node's own, written out here: its values are worked out where it is
    /// called, then its body with only them (and the knobs and built-in values) in sight.
    fn inline(&mut self, f: &'a FnDecl, args: &[Expr], pos: Pos) -> Result<u32, Diag> {
        if args.len() != f.params.len() {
            let want = f.params.len();
            return Err(self.err(pos, format!("`{}` takes {want} value{}, not {}", f.name, if want == 1 { "" } else { "s" }, args.len())));
        }
        if self.inlining.contains(&f.name) {
            return Err(
                self.err(pos, format!("`{}` calls itself: a function is written out where it is used, so it cannot call itself", f.name))
            );
        }
        let mut bound = HashMap::new();
        for (p, a) in f.params.iter().zip(args) {
            let sym = match self.konst(a) {
                Some(v) => Sym::Const(v),
                None => Sym::Let(self.expr(a)?),
            };
            bound.insert(p.clone(), sym);
        }
        let (floor, depth) = (self.floor, self.scopes.len());
        let file = std::mem::replace(&mut self.file, f.file.as_deref().unwrap_or(self.node_file));
        self.floor = depth;
        self.scopes.push(bound);
        self.inlining.push(f.name.clone());
        self.frames.push(None);
        let r = self.fn_body(f);
        self.frames.pop();
        self.inlining.pop();
        self.scopes.truncate(depth);
        self.floor = floor;
        self.file = file;
        r
    }

    fn fn_body(&mut self, f: &FnDecl) -> Result<u32, Diag> {
        for (name, e, pos) in &f.lets {
            if self.scopes.last().unwrap().contains_key(name) {
                return Err(self.err(*pos, format!("`{name}` is in use already in `{}`: pick another name", f.name)));
            }
            let sym = match self.konst(e) {
                Some(v) => Sym::Const(v),
                None => Sym::Let(self.expr(e)?),
            };
            self.scopes.last_mut().unwrap().insert(name.clone(), sym);
        }
        self.expr(&f.body)
    }

    /// One of the block's built-in objects (`delay`, `filter`, `env`), and which.
    fn builtin_object(&mut self, obj: &str, index: Option<&Expr>, method: &str, pos: Pos) -> Result<(ObjKind, Obj), Diag> {
        let Some(o) = self.objects.get(obj).copied().filter(|_| self.inlining.is_empty()) else {
            return Err(self.unknown(obj, pos));
        };
        let which = match (o.array, index) {
            (false, None) => Obj::one(o.first),
            (false, Some(i)) => return Err(self.err(i.pos(), format!("`{obj}` is one, not an array"))),
            (true, None) => {
                return Err(self.err(pos, format!("`{obj}` is {} of them: say which, as `{obj}[i].{method}…`", o.count)));
            }
            (true, Some(i)) => match self.konst(i) {
                Some(k) if k.fract() == 0.0 && k >= 0.0 && k < o.count as f64 => Obj::one(o.first + k as u16),
                Some(k) => return Err(self.err(i.pos(), format!("`{obj}` has {} of them, 0 .. {}: there is no {k}", o.count, o.count - 1))),
                // Worked out as the sound plays: round past the end, as an array's place is.
                None => Obj { first: o.first, count: o.count, i: Some(self.expr(i)?) },
            },
        };
        Ok((o.kind, which))
    }

    /// The node's own kind of object called `name`.
    fn object_kind(&self, name: &str, pos: Pos) -> Result<&'a ObjectDecl, Diag> {
        match self.decls.objects.iter().find(|o| o.name == name) {
            Some(o) => Ok(o),
            None => {
                let kinds = self.decls.objects.iter().map(|o| o.name.as_str()).chain(["delay", "filter", "env", "var", "let"]);
                Err(self.err(
                    pos,
                    format!("there is no kind of object `{name}` (`object {name} {{ … }}` declares one).{}", did_you_mean(name, kinds)),
                ))
            }
        }
    }

    /// Room for the state of `n` objects of kind `o` (and of the objects they hold), each part
    /// of it for all `n` one after another.
    fn lay_out(&mut self, o: &'a ObjectDecl, n: u32, holding: &mut Vec<String>) -> Result<Rc<Layout<'a>>, Diag> {
        if holding.contains(&o.name) {
            return Err(self.err(o.pos, format!("`{}` holds itself (through {}): it would never end", o.name, holding.join(" → "))));
        }
        holding.push(o.name.clone());
        let file = std::mem::replace(&mut self.file, o.file.as_deref().unwrap_or(self.node_file));
        let mut fields: Vec<(String, Field<'a>)> = Vec::new();
        for stmt in &o.state {
            let (name, pos) = match stmt {
                Stmt::Var(name, _, _, pos) | Stmt::Object(_, name, _, _, pos) | Stmt::Instance(_, name, _, pos) => (name, *pos),
                _ => unreachable!(),
            };
            if fields.iter().any(|f| &f.0 == name) {
                return Err(self.err(pos, format!("`{name}` is declared twice in `{}`", o.name)));
            }
            let field = match stmt {
                Stmt::Var(_, size, init, _) => {
                    let len = match (size, init) {
                        (Some(size), _) => {
                            let k = self.count(size, MOST_PLACES, "an array's size")?;
                            if let Expr::List(items, _) = init {
                                if items.len() != k {
                                    return Err(self.err(pos, format!("`{name}` has {k} places but {} values to start with", items.len())));
                                }
                            }
                            Some(k as u32)
                        }
                        (None, Expr::List(items, lpos)) => {
                            if items.is_empty() || items.len() > MOST_PLACES {
                                return Err(self.err(*lpos, format!("an array has 1 to {MOST_PLACES} places")));
                            }
                            Some(items.len() as u32)
                        }
                        (None, _) => None,
                    };
                    let places = n as u64 * len.unwrap_or(1) as u64;
                    if places > MOST_PLACES as u64 {
                        return Err(self.err(pos, format!("`{name}` would take {places} places for {n} objects: {MOST_PLACES} at most")));
                    }
                    let base = self.nregs;
                    self.nregs += places as u32;
                    match len {
                        Some(len) => Field::Array { base, len, init },
                        None => Field::Var { base, init },
                    }
                }
                Stmt::Object(kind, _, count, seconds, _) => {
                    if *kind == ObjKind::Env && self.kind == Kind::Process {
                        return Err(self.err(pos, format!("an `env` follows a note's gate: `{}` holds one, so it is for a voice", o.name)));
                    }
                    let per = match count {
                        Some(e) => self.count(e, MOST_OBJECTS, "how many there are")?,
                        None => 1,
                    };
                    let total = n as usize * per;
                    let (have, most) = match kind {
                        ObjKind::Delay => (self.delays.len(), u16::MAX as usize),
                        ObjKind::Filter => (self.filters as usize, u16::MAX as usize),
                        ObjKind::Env => (self.envs as usize, u16::MAX as usize),
                    };
                    if have + total > most {
                        return Err(self.err(pos, format!("{total} more of these would be too many in one block ({most} at most)")));
                    }
                    let first = match kind {
                        ObjKind::Delay => {
                            self.delays.extend(std::iter::repeat_n(*seconds, total));
                            self.delays.len() - total
                        }
                        ObjKind::Filter => {
                            self.filters += total as u16;
                            self.filters as usize - total
                        }
                        ObjKind::Env => {
                            self.envs += total as u16;
                            self.envs as usize - total
                        }
                    };
                    Field::Builtin { kind: *kind, first: first as u16, per: per as u16, array: count.is_some() }
                }
                Stmt::Instance(of, _, count, _) => {
                    let per = match count {
                        Some(e) => self.count(e, MOST_PLACES, "how many there are")?,
                        None => 1,
                    } as u32;
                    let kind = self.object_kind(of, pos)?;
                    let layout = self.lay_out(kind, n * per, holding)?;
                    Field::Inst { layout, per, array: count.is_some() }
                }
                _ => unreachable!(),
            };
            fields.push((name.clone(), field));
        }
        self.file = file;
        holding.pop();
        Ok(Rc::new(Layout { kind: o, n, fields }))
    }

    /// The objects' state set to its starting values (in `init`): each `var` worked out once, with
    /// only numbers, knobs and built-in values in sight.
    fn start(&mut self, layout: &Layout<'a>) -> Result<(), Diag> {
        let file = std::mem::replace(&mut self.file, layout.kind.file.as_deref().unwrap_or(self.node_file));
        let (floor, depth) = (self.floor, self.scopes.len());
        self.floor = depth;
        self.scopes.push(HashMap::new());
        self.inlining.push(format!("object {}", layout.kind.name));
        self.frames.push(None);
        for (_, field) in &layout.fields {
            match field {
                Field::Var { base, init } => {
                    let s = self.expr(init)?;
                    self.emit(Instr::Fill { base: *base, len: layout.n, s });
                }
                Field::Array { base, len, init } => match init {
                    Expr::List(items, _) => {
                        for (k, item) in items.iter().enumerate() {
                            let s = self.expr(item)?;
                            for i in 0..layout.n {
                                self.emit(Instr::Copy { d: base + i * len + k as u32, s });
                            }
                        }
                    }
                    one => {
                        let s = self.expr(one)?;
                        self.emit(Instr::Fill { base: *base, len: layout.n * len, s });
                    }
                },
                Field::Inst { layout: inner, .. } => {
                    let inner = inner.clone();
                    self.start(&inner)?;
                }
                Field::Builtin { .. } => {}
            }
        }
        self.frames.pop();
        self.inlining.pop();
        self.scopes.truncate(depth);
        self.floor = floor;
        self.file = file;
        Ok(())
    }

    /// Which one of `per` (for each of the objects `at` names): `index` when there are several
    /// (`count` says so), checked when known, else round past the end as the sound plays.
    fn pick(&mut self, at: At, per: u32, array: bool, name: &str, index: Option<&Expr>, pos: Pos) -> Result<At, Diag> {
        let k = match (array, index) {
            (false, None) => return Ok(self.at_times(at, per, At::Known(0))),
            (false, Some(i)) => return Err(self.err(i.pos(), format!("`{name}` is one, not an array"))),
            (true, None) => return Err(self.err(pos, format!("`{name}` is {per} of them: say which, as `{name}[i]`"))),
            (true, Some(i)) => i,
        };
        let j = match self.konst(k) {
            Some(v) if v.fract() == 0.0 && v >= 0.0 && v < per as f64 => At::Known(v as u32),
            Some(v) => return Err(self.err(k.pos(), format!("`{name}` has {per} of them, 0 .. {}: there is no {v}", per - 1))),
            None => {
                let v = self.expr(k)?;
                let n = self.constant(per as f64);
                let m = self.reg();
                self.emit(Instr::Bin { op: BinOp::Mod, d: m, a: v, b: n });
                let f = self.reg();
                self.emit(Instr::F1 { f: F1::Floor, d: f, a: m });
                At::Reg(f)
            }
        };
        Ok(self.at_times(at, per, j))
    }

    /// `at * per + j`, worked out now when both are known.
    fn at_times(&mut self, at: At, per: u32, j: At) -> At {
        match (at, j) {
            (At::Known(a), At::Known(j)) => At::Known(a * per + j),
            (At::Known(0), j) => j,
            _ => {
                let a = match at {
                    At::Known(a) => self.constant(a as f64),
                    At::Reg(r) => r,
                };
                let a = if per == 1 {
                    a
                } else {
                    let p = self.constant(per as f64);
                    let d = self.reg();
                    self.emit(Instr::Bin { op: BinOp::Mul, d, a, b: p });
                    d
                };
                match j {
                    At::Known(0) => At::Reg(a),
                    j => {
                        let j = match j {
                            At::Known(j) => self.constant(j as f64),
                            At::Reg(r) => r,
                        };
                        let d = self.reg();
                        self.emit(Instr::Bin { op: BinOp::Add, d, a, b: j });
                        At::Reg(d)
                    }
                }
            }
        }
    }

    /// A method of one object (the `at`th of those laid out in `layout`), written out here: its
    /// values worked out where it is called, then its body, seeing them, its object's state, the
    /// knobs and the built-in values.
    fn call_method(&mut self, layout: Rc<Layout<'a>>, at: At, obj: &str, name: &str, args: &[Expr], pos: Pos) -> Result<u32, Diag> {
        let o = layout.kind;
        let Some(m) = o.methods.iter().find(|m| m.name == name) else {
            let names: Vec<&str> = o.methods.iter().map(|m| m.name.as_str()).collect();
            let list = names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
            return Err(
                self.err(pos, format!("`{obj}` (a `{}`) has {list}, not `.{name}`.{}", o.name, did_you_mean(name, names.iter().copied())))
            );
        };
        if args.len() != m.params.len() {
            let want = m.params.len();
            return Err(self.err(pos, format!("`{obj}.{name}` takes {want} value{}, not {}", if want == 1 { "" } else { "s" }, args.len())));
        }
        let key = format!("{}.{}", o.name, m.name);
        if self.inlining.contains(&key) {
            return Err(self.err(pos, format!("`{key}` calls itself: a method is written out where it is used, so it cannot call itself")));
        }
        let mut bound = HashMap::new();
        for (p, a) in m.params.iter().zip(args) {
            let sym = match self.konst(a) {
                Some(v) => Sym::Const(v),
                None => Sym::Param(self.expr(a)?),
            };
            bound.insert(p.clone(), sym);
        }
        // Its object's state, as the method sees it.
        let mut fields = HashMap::new();
        for (fname, f) in &layout.fields {
            let sym = match (f, at) {
                (Field::Var { base, .. }, At::Known(k)) => Sym::Var(base + k),
                (Field::Var { base, .. }, At::Reg(r)) => Sym::Picked { base: *base, len: 1, total: layout.n, at: r, array: false },
                (Field::Array { base, len, .. }, At::Known(k)) => Sym::Array { base: base + k * len, len: *len },
                (Field::Array { base, len, .. }, At::Reg(r)) => {
                    Sym::Picked { base: *base, len: *len, total: layout.n * len, at: r, array: true }
                }
                _ => continue,
            };
            fields.insert(fname.clone(), sym);
        }
        let (floor, depth) = (self.floor, self.scopes.len());
        let file = std::mem::replace(&mut self.file, o.file.as_deref().unwrap_or(self.node_file));
        let block = std::mem::replace(&mut self.block, &m.body);
        let loops = std::mem::take(&mut self.loops);
        self.floor = depth;
        self.scopes.push(fields);
        self.scopes.push(bound);
        self.inlining.push(key);
        self.frames.push(Some((layout.clone(), at)));
        self.stmts(&m.body, false)?;
        let v = match &m.value {
            Some(e) => self.expr(e)?,
            None => self.constant(0.0),
        };
        // (a copy: what it gives may be its state, which a later call changes)
        let d = self.reg();
        self.emit(Instr::Copy { d, s: v });
        self.frames.pop();
        self.inlining.pop();
        self.scopes.truncate(depth);
        self.loops = loops;
        self.block = block;
        self.file = file;
        self.floor = floor;
        Ok(d)
    }

    /// `obj.method(…)` or `obj[i].method(…)` when `obj` is one of the node's own objects (of the
    /// block, or held by the object whose method this is), or a built-in object such an object
    /// holds (then its kind and which).
    fn own_object(
        &mut self,
        obj: &str,
        index: Option<&Expr>,
        method: &str,
        args: Option<&[Expr]>,
        pos: Pos,
    ) -> Result<Option<Owned>, Diag> {
        let in_method = self.frames.last().and_then(|f| f.clone());
        if let Some((layout, at)) = in_method {
            let Some((_, field)) = layout.fields.iter().find(|f| f.0 == obj) else { return Ok(None) };
            return match field {
                Field::Builtin { kind, first, per, array } => {
                    let (kind, first, per, array) = (*kind, *first, *per as u32, *array);
                    let which = self.pick(at, per, array, obj, index, pos)?;
                    let o = match which {
                        At::Known(k) => Obj::one(first + k as u16),
                        At::Reg(r) => Obj { first, count: (layout.n * per) as u16, i: Some(r) },
                    };
                    Ok(Some(Owned::Builtin(kind, o)))
                }
                Field::Inst { layout: inner, per, array } => {
                    let (inner, per, array) = (inner.clone(), *per, *array);
                    let which = self.pick(at, per, array, obj, index, pos)?;
                    let Some(args) = args else {
                        return Err(self.err(pos, format!("`{obj}.{method}` is a method: call it, as `{obj}.{method}(…)`")));
                    };
                    self.call_method(inner, which, obj, method, args, pos).map(|v| Some(Owned::Value(v)))
                }
                _ => Ok(None),
            };
        }
        if !self.inlining.is_empty() {
            return Ok(None);
        }
        let Some((layout, array)) = self.instances.get(obj).cloned() else { return Ok(None) };
        if method == "length" && args.is_none() && index.is_none() {
            return Ok(Some(Owned::Value(self.constant(layout.n as f64))));
        }
        let which = self.pick(At::Known(0), layout.n, array, obj, index, pos)?;
        let Some(args) = args else {
            return Err(self.err(pos, format!("`{obj}.{method}` is a method: call it, as `{obj}.{method}(…)`")));
        };
        self.call_method(layout, which, obj, method, args, pos).map(|v| Some(Owned::Value(v)))
    }

    /// A sound's first number, how many it is, and whether declared as several. The node's sounds are
    /// numbered from 0 in the order they are declared, each of several its own number.
    fn sound_of(&self, name: &str) -> Option<(u16, u16, bool)> {
        let mut first = 0usize;
        for t in self.decls.sounds {
            if t.name == name {
                return Some((first as u16, t.paths.len() as u16, t.array));
            }
            first += t.paths.len();
        }
        None
    }

    /// How many sounds the node has.
    fn sounds_total(&self) -> usize {
        self.decls.sounds.iter().map(|t| t.paths.len()).sum()
    }

    /// A sound's number, in a register.
    fn sound_id(&mut self, t: Obj) -> u32 {
        match t.i {
            None => self.constant(t.first as f64),
            Some(r) => {
                // (as `which` picks it: the whole number below, round past the end, from `first`)
                let n = self.constant(t.count as f64);
                let m = self.reg();
                self.emit(Instr::Bin { op: BinOp::Mod, d: m, a: r, b: n });
                let f = self.reg();
                self.emit(Instr::F1 { f: F1::Floor, d: f, a: m });
                let first = self.constant(t.first as f64);
                let d = self.reg();
                self.emit(Instr::Bin { op: BinOp::Add, d, a: f, b: first });
                d
            }
        }
    }

    /// `sound_read(id, seconds)` and the rest: a sound by its number (any of the node's, round past
    /// the last), so that code that is handed numbers (a library's object) reads them.
    fn sound_call(&mut self, name: &str, args: &[Expr], pos: Pos) -> Result<Option<u32>, Diag> {
        let (method, n) = match name {
            "sound_read" => ("read", 2),
            "sound_l" => ("l", 2),
            "sound_r" => ("r", 2),
            "sound_l_at" => ("l_at", 2),
            "sound_r_at" => ("r_at", 2),
            "sound_length" => ("length", 1),
            "sound_frames" => ("frames", 1),
            "sound_rate" => ("rate", 1),
            "sound_count" => ("count", 0),
            _ => return Ok(None),
        };
        let total = self.sounds_total();
        if name == "sound_count" {
            if !args.is_empty() {
                return Err(self.err(pos, "`sound_count()` takes no values"));
            }
            return Ok(Some(self.constant(total as f64)));
        }
        if args.len() != n {
            let want = if n == 1 { "the sound's number" } else { "the sound's number and one value" };
            return Err(self.err(pos, format!("`{name}` takes {want}")));
        }
        if total == 0 {
            return Err(
                self.err(pos, format!("`{name}` reads a sound by its number: this node declares none (`sound NAME \"sounds/a.wav\"`)"))
            );
        }
        let t = match self.konst(&args[0]) {
            Some(k) if k.is_finite() => Obj::one((k.floor() as i64).rem_euclid(total as i64) as u16),
            _ => Obj { first: 0, count: total as u16, i: Some(self.expr(&args[0])?) },
        };
        let d = self.reg();
        let x = if n == 2 { Some(self.expr(&args[1])?) } else { None };
        self.emit(match method {
            "read" => Instr::Sound { ch: Channel::Mono, d, t, at: x.unwrap() },
            "l" => Instr::Sound { ch: Channel::Left, d, t, at: x.unwrap() },
            "r" => Instr::Sound { ch: Channel::Right, d, t, at: x.unwrap() },
            "l_at" => Instr::SoundAt { ch: Channel::Left, d, t, i: x.unwrap() },
            "r_at" => Instr::SoundAt { ch: Channel::Right, d, t, i: x.unwrap() },
            "length" => Instr::SoundLen { d, t },
            "frames" => Instr::SoundFrames { d, t },
            _ => Instr::SoundRate { d, t },
        });
        Ok(Some(d))
    }

    fn method(&mut self, obj: &str, index: Option<&Expr>, method: &str, args: Option<&[Expr]>, pos: Pos) -> Result<u32, Diag> {
        if let Some((first, count, array)) = self.sound_of(obj) {
            // `.count` (how many) and `.id` (the sound's number, for the `sound_…` functions).
            if args.is_none() && (method == "count" || (method == "id" && index.is_none())) {
                return Ok(self.constant(if method == "count" { count as f64 } else { first as f64 }));
            }
            let t = match (array, index) {
                (false, None) => Obj::one(first),
                (false, Some(i)) => return Err(self.err(i.pos(), format!("`{obj}` is one sound, not several"))),
                (true, None) => {
                    return Err(
                        self.err(pos, format!("`{obj}` is {count} sounds: say which, as `{obj}[k].{method}…` (`{obj}.count` is how many)"))
                    );
                }
                (true, Some(i)) => match self.konst(i) {
                    Some(k) if k.fract() == 0.0 && k >= 0.0 && k < count as f64 => Obj::one(first + k as u16),
                    Some(k) => return Err(self.err(i.pos(), format!("`{obj}` has {count} sounds, 0 .. {}: there is no {k}", count - 1))),
                    // Worked out as the sound plays: round past the end, as an array's place is.
                    None => Obj { first, count, i: Some(self.expr(i)?) },
                },
            };
            if method == "id" && args.is_none() {
                return Ok(self.sound_id(t));
            }
            let d = self.reg();
            match (method, args) {
                ("length", None) => self.emit(Instr::SoundLen { d, t }),
                ("frames", None) => self.emit(Instr::SoundFrames { d, t }),
                ("rate", None) => self.emit(Instr::SoundRate { d, t }),
                ("l_at" | "r_at", Some(args)) => {
                    let a = self.args(args, 1, &format!("`{obj}.{method}`"), pos)?;
                    let ch = if method == "l_at" { Channel::Left } else { Channel::Right };
                    self.emit(Instr::SoundAt { ch, d, t, i: a[0] });
                }
                ("read" | "l" | "r", Some(args)) => {
                    let a = self.args(args, 1, &format!("`{obj}.{method}`"), pos)?;
                    let ch = match method {
                        "read" => Channel::Mono,
                        "l" => Channel::Left,
                        _ => Channel::Right,
                    };
                    self.emit(Instr::Sound { ch, d, t, at: a[0] });
                }
                _ => {
                    return Err(self.err(
                        pos,
                        format!(
                            "a sound has `.read(seconds)` (both sides mixed), `.l(seconds)`, `.r(seconds)`, `.length` (seconds), and exactly: `.l_at(i)`, `.r_at(i)` (sample i), `.frames`, `.rate`; and `.id` (its number); not `.{method}`"
                        ),
                    ))
                }
            }
            return Ok(d);
        }
        match self.lookup(obj) {
            Some(Sym::Side(base)) => {
                return match (index, method, args) {
                    (None, "l", None) => Ok(base + 1),
                    (None, "r", None) => Ok(base + 2),
                    _ => Err(self.err(pos, format!("a side input is `{obj}` (this side), `{obj}.l` and `{obj}.r`, not `.{method}`"))),
                };
            }
            Some(Sym::Array { len, .. }) => {
                return Err(self.err(pos, format!("an array has `.length` ({len} here), not `.{method}`")));
            }
            Some(_) => return Err(self.err(pos, format!("`{obj}` is a number: it has no `.{method}`"))),
            None => {}
        }
        let (o_kind, o) = match self.own_object(obj, index, method, args, pos)? {
            Some(Owned::Value(v)) => return Ok(v),
            Some(Owned::Builtin(kind, o)) => (kind, o),
            None => self.builtin_object(obj, index, method, pos)?,
        };
        let d = self.reg();
        let name = format!("`{obj}.{method}`");
        match (o_kind, method, args) {
            (ObjKind::Delay, "read", Some(args)) => {
                let a = self.args(args, 1, &name, pos)?;
                self.emit(Instr::DelayRead { d, o, t: a[0] });
            }
            (ObjKind::Delay, "write", Some(args)) => {
                let a = self.args(args, 1, &name, pos)?;
                self.emit(Instr::DelayWrite { o, x: a[0] });
            }
            (ObjKind::Filter, "lp" | "hp" | "bp" | "notch" | "allpass", Some(args)) => {
                let a = self.args(args, 3, &name, pos)?;
                let mode = match method {
                    "lp" => FilterMode::Lp,
                    "hp" => FilterMode::Hp,
                    "bp" => FilterMode::Bp,
                    "notch" => FilterMode::Notch,
                    _ => FilterMode::Allpass,
                };
                let g = self.constant(0.0);
                self.emit(Instr::Filter { mode, d, o, x: a[0], f: a[1], q: a[2], g });
            }
            (ObjKind::Filter, "peak" | "lowshelf" | "highshelf", Some(args)) => {
                let a = self.args(args, 4, &name, pos)?;
                let mode = match method {
                    "peak" => FilterMode::Peak,
                    "lowshelf" => FilterMode::Lowshelf,
                    _ => FilterMode::Highshelf,
                };
                self.emit(Instr::Filter { mode, d, o, x: a[0], f: a[1], q: a[2], g: a[3] });
            }
            (ObjKind::Env, "adsr", Some(args)) => {
                let a = self.args(args, 4, &name, pos)?;
                self.emit(Instr::Adsr { d, o, a: a[0], dc: a[1], s: a[2], r: a[3] });
            }
            (ObjKind::Env, "done", None) => self.emit(Instr::EnvDone { d, o }),
            _ => {
                let (has, names): (&str, &[&str]) = match o_kind {
                    ObjKind::Delay => ("`.read(seconds)` and `.write(x)`", &["read", "write"]),
                    ObjKind::Filter => (
                        "`.lp(x, cutoff, q)`, `.hp(…)`, `.bp(…)`, `.notch(…)`, `.allpass(…)`, and `.peak(x, freq, q, db)`, `.lowshelf(…)`, `.highshelf(…)`",
                        &["lp", "hp", "bp", "notch", "allpass", "peak", "lowshelf", "highshelf"],
                    ),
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

/// The node's own kinds of object, checked where they are written, used or not: one of each is
/// declared in a block and every method called once, in a voice and in sound code. The mistake
/// is the first one's that fails both ways (an object may be for one kind of block only).
pub fn check_objects(decls: Decls, file: &str) -> Result<(), Diag> {
    for o in decls.objects {
        let pos = o.pos;
        // (a name no file can write, so it is no one's)
        let me = "the object".to_string();
        let mut stmts = vec![Stmt::Instance(o.name.clone(), me.clone(), None, pos)];
        for m in &o.methods {
            let args = m.params.iter().map(|_| Expr::Call("noise".into(), Vec::new(), m.pos)).collect();
            let call = Expr::Method { obj: me.clone(), index: None, name: m.name.clone(), args: Some(args), pos: m.pos };
            stmts.push(Stmt::Expr(call, m.pos));
        }
        let block = Block { stmts, pos };
        let voice = compile_block(Kind::Voice, &block, decls, file);
        if let Err(e) = voice {
            compile_block(Kind::Process, &block, decls, file).map_err(|_| e)?;
        }
    }
    Ok(())
}

/// A node's own functions, checked where they are written (a function that is never used is
/// checked too): every name in one is one of its values, a knob, a sound, a built-in value, or a
/// function; and none is named as something else is.
pub fn check_fns(decls: Decls, node_file: &str) -> Result<(), Diag> {
    let builtin = |name: &str| builtins(Kind::Voice).iter().chain(builtins(Kind::Process)).any(|b| b.0 == name);
    for f in decls.fns {
        let file = f.file.as_deref().unwrap_or(node_file);
        let err = |pos: Pos, m: String| Diag::at(file, pos.line, pos.col, m);
        let taken = if FUNCTIONS.iter().any(|x| x.0 == f.name) {
            Some("a built-in function")
        } else if builtin(&f.name) {
            Some("a built-in value")
        } else if decls.knobs.iter().chain(decls.exprs).any(|k| k.name == f.name) {
            Some("a knob")
        } else if decls.sounds.iter().any(|t| t.name == f.name) {
            Some("a sound")
        } else if decls.sides.iter().any(|s| s.name == f.name) {
            Some("a side input")
        } else {
            None
        };
        if let Some(what) = taken {
            return Err(err(f.pos, format!("`{}` is {what}: pick another name for the function", f.name)));
        }
        fn walk(e: &Expr, check: &dyn Fn(&str, Pos, bool) -> Result<(), Diag>) -> Result<(), Diag> {
            match e {
                Expr::Num(..) => Ok(()),
                Expr::Name(n, p) => check(n, *p, false),
                Expr::Index(n, i, p) => {
                    check(n, *p, false)?;
                    walk(i, check)
                }
                Expr::List(items, _) => items.iter().try_for_each(|i| walk(i, check)),
                Expr::Unary(_, a, _) => walk(a, check),
                Expr::Binary(_, a, b, _) => {
                    walk(a, check)?;
                    walk(b, check)
                }
                Expr::Cond(c, a, b, _) => {
                    walk(c, check)?;
                    walk(a, check)?;
                    walk(b, check)
                }
                Expr::Call(n, args, p) => {
                    check(n, *p, true)?;
                    args.iter().try_for_each(|a| walk(a, check))
                }
                Expr::Method { obj, index, args, pos, .. } => {
                    check(obj, *pos, false)?;
                    if let Some(i) = index {
                        walk(i, check)?;
                    }
                    args.iter().flatten().try_for_each(|a| walk(a, check))
                }
            }
        }
        let lets_before = std::cell::Cell::new(0);
        let check = |name: &str, pos: Pos, called: bool| -> Result<(), Diag> {
            let known = if called {
                FUNCTIONS.iter().any(|x| x.0 == name) || decls.fns.iter().any(|g| g.name == name)
            } else {
                f.params.iter().any(|p| p == name)
                    || f.lets[..lets_before.get()].iter().any(|l| l.0 == name)
                    || builtin(name)
                    || decls.knobs.iter().chain(decls.exprs).any(|k| k.name == name)
                    || decls.sounds.iter().any(|t| t.name == name)
                    || decls.sides.iter().any(|s| s.name == name)
            };
            if known {
                return Ok(());
            }
            if called {
                let all = FUNCTIONS.iter().map(|x| x.0).chain(decls.fns.iter().map(|g| g.name.as_str()));
                return Err(err(pos, format!("there is no function `{name}`.{}", did_you_mean(name, all))));
            }
            let mut names: Vec<&str> = f.params.iter().map(|s| s.as_str()).collect();
            names.extend(decls.knobs.iter().map(|k| k.name.as_str()));
            Err(err(
                pos,
                format!(
                    "`{name}` is not one of the function's values, a knob or a built-in value: a function sees only those.{}",
                    did_you_mean(name, names)
                ),
            ))
        };
        for (k, (_, e, _)) in f.lets.iter().enumerate() {
            lets_before.set(k);
            walk(e, &check)?;
        }
        lets_before.set(f.lets.len());
        walk(&f.body, &check)?;
    }
    Ok(())
}

impl F1 {
    /// Every one, in order: what code compiled to native code names it by.
    pub const ALL: [F1; 29] = [
        F1::BitNot,
        F1::Sin,
        F1::Cos,
        F1::Tan,
        F1::Asin,
        F1::Acos,
        F1::Atan,
        F1::Tanh,
        F1::Exp,
        F1::Log,
        F1::Log2,
        F1::Log10,
        F1::Sqrt,
        F1::Abs,
        F1::Floor,
        F1::Ceil,
        F1::Round,
        F1::Trunc,
        F1::Sign,
        F1::Wrap,
        F1::Fold,
        F1::Sine,
        F1::Saw,
        F1::Square,
        F1::Tri,
        F1::Mtof,
        F1::Ftom,
        F1::Dbtoa,
        F1::Atodb,
    ];
}

impl F2 {
    /// Every one, in order: what code compiled to native code names it by.
    pub const ALL: [F2; 12] =
        [F2::BitAnd, F2::BitOr, F2::BitXor, F2::Shl, F2::Shr, F2::Min, F2::Max, F2::Pow, F2::Atan2, F2::Mod, F2::Blsaw, F2::Blsquare];
}

impl F3 {
    /// Every one, in order: what code compiled to native code names it by.
    pub const ALL: [F3; 3] = [F3::Clamp, F3::Mix, F3::Smoothstep];
}

impl FilterMode {
    /// Every one, in order: what code compiled to native code names it by.
    pub const ALL: [FilterMode; 8] = [
        FilterMode::Lp,
        FilterMode::Hp,
        FilterMode::Bp,
        FilterMode::Notch,
        FilterMode::Allpass,
        FilterMode::Peak,
        FilterMode::Lowshelf,
        FilterMode::Highshelf,
    ];
}

impl NoteWhat {
    /// Every one, in order: what code compiled to native code names it by.
    pub const ALL: [NoteWhat; 7] =
        [NoteWhat::Count, NoteWhat::Pitch, NoteWhat::Vel, NoteWhat::Age, NoteWhat::Id, NoteWhat::From, NoteWhat::Value];
}

impl Channel {
    /// Every one, in order: what code compiled to native code names it by.
    pub const ALL: [Channel; 3] = [Channel::Mono, Channel::Left, Channel::Right];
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
        let decls = Decls {
            knobs: &n.knobs,
            exprs: &n.exprs,
            sounds: &n.sounds,
            sides: &n.sides,
            fns: &n.fns,
            objects: &n.objects,
            notes: n.input.is_some_and(|i| i.0 == crate::lang::parser::InKind::Notes),
        };
        check_fns(decls, "test.node")?;
        compile_block(kind, block, decls, "test.node")
    }

    #[test]
    fn state_starts_once_and_code_runs_each_sample() {
        let p = compile("voice {\n var ph = freq * 0\n ph = wrap(ph + freq / rate)\n out = saw(ph)\n}").unwrap();
        assert!(!p.init.is_empty() && !p.code.is_empty());
    }

    #[test]
    fn what_is_known_when_the_code_is_read_is_worked_out_then() {
        // A loop of 8 over an array, with constants: no Load or Store, no loop left.
        let p = compile(
            "process {\n var ph[8] = 0\n let n = 8\n let s = 0\n for i in 0 .. n - 1 {\n ph[i] += (i + 1) * 2 * pi / rate\n s += sin(ph[i])\n }\n out = s\n}",
        )
        .unwrap();
        assert!(!p.code.iter().any(|i| matches!(i, Instr::Load { .. } | Instr::Store { .. } | Instr::Jz { .. } | Instr::Jmp { .. })));
        assert_eq!(p.code.iter().filter(|i| matches!(i, Instr::F1 { f: F1::Sin, .. })).count(), 8);
        // A place worked out as it plays: loaded.
        let p = compile("process {\n let t = [1, 2, 3, 4]\n out = t[floor(in * 4)]\n}").unwrap();
        assert!(p.code.iter().any(|i| matches!(i, Instr::Load { len: 4, .. })));
    }

    #[test]
    fn objects_say_what_is_wrong() {
        let msg = |src: &str| compile(src).unwrap_err().message;
        let ap = "object allpass {\n delay d 0.1\n fn run(x, t, g) {\n let y = d.read(t)\n d.write(x + g * y)\n y\n }\n}\n";
        assert!(msg(&format!("{ap}process {{\n alpass a\n out = 0\n}}")).contains("Did you mean `allpass`"));
        assert!(msg(&format!("{ap}process {{\n allpass a\n out = a.runn(in, 1, 1)\n}}")).contains("has `run`, not `.runn`"));
        assert!(msg(&format!("{ap}process {{\n allpass a\n out = a.run(in)\n}}")).contains("takes 3 values"));
        assert!(msg(&format!("{ap}process {{\n allpass a[4]\n out = a[4].run(in, 1, 1)\n}}")).contains("there is no 4"));
        assert!(msg(&format!("{ap}process {{\n allpass a[4]\n out = a.run(in, 1, 1)\n}}")).contains("say which"));
        assert!(
            msg("object o {\n fn run(x) {\n x = 1\n x\n }\n}\nprocess {\n o a\n out = a.run(in)\n}").contains("value given to the method")
        );
        assert!(
            msg("object o {\n fn run(x) {\n out = x\n }\n}\nprocess {\n o a\n a.run(in)\n}").contains("a method sets its object's state")
        );
        assert!(msg("object o {\n o inner\n fn run(x) {\n x\n }\n}\nprocess {\n o a\n out = a.run(in)\n}").contains("holds itself"));
        assert!(msg("object o {\n env e\n fn run(x) {\n x\n }\n}\nprocess {\n o a\n out = a.run(in)\n}").contains("for a voice"));
        assert!(msg("object o {\n fn run(x) {\n var y = 1\n x\n }\n}\nprocess {\n o a\n out = a.run(in)\n}")
            .contains("at the top of the object"));
        assert!(parse_node("object o {\n fn run(x) {\n x\n }\n var y = 0\n}").unwrap_err().message.contains("before its methods"));
        assert!(parse_node("object o {\n var y = 0\n}").unwrap_err().message.contains("has no methods"));
        // A method no block calls is checked too.
        let n =
            parse_node("object o {\n fn run(x) {\n x\n }\n fn other(x) {\n x + nope\n }\n}\nprocess {\n o a\n out = a.run(in)\n}").unwrap();
        let decls = Decls { knobs: &[], exprs: &[], sounds: &[], sides: &[], fns: &[], objects: &n.objects, notes: false };
        let e = check_objects(decls, "nodes/x.node").unwrap_err();
        assert!(e.message.contains("nope") && e.line == 6, "{e}");
        // Its state starts as said, for each one.
        let p = compile("object o {\n var level = 0.5\n var t[3] = 2\n fn run(x) {\n level += x\n level + t[2]\n }\n}\nprocess {\n o a[2]\n out = a[1].run(in)\n}").unwrap();
        assert!(p.init.iter().any(|i| matches!(i, Instr::Fill { len: 2, .. })));
        assert!(p.init.iter().any(|i| matches!(i, Instr::Fill { len: 6, .. })));
    }

    #[test]
    fn mistakes_are_explained() {
        let msg = |src: &str| compile(src).unwrap_err().message;
        assert!(msg("knob cutoff 1 .. 2 = 1\nprocess {\n out = cutof\n}").contains("Did you mean `cutoff`"));
        assert!(msg("knob cutoff 1 .. 2 = 1\nprocess {\n cutoff = 1\n}").contains("is a knob"));
        assert!(msg("process {\n rate = 1\n}").contains("can be read, not set"));
        assert!(msg("process {\n out = freq\n}").contains("belongs to a voice"));
        assert!(msg("process {\n end\n}").contains("ends a voice"));
        assert!(msg("process {\n if in > 0 {\n var x = 1\n }\n}").contains("top level"));
        assert!(msg("process {\n out = sin(1, 2)\n}").contains("takes 1 value"));
        assert!(msg("process {\n out = sinn(1)\n}").contains("Did you mean `sin`"));
        assert!(msg("process {\n delay d 1\n out = d.peek(1)\n}").contains("`.read(seconds)`"));
        assert!(msg("process {\n filter f\n out = f.lpp(1, 2, 3)\n}").ends_with("not `.lpp(…)`. Did you mean `lp`?"));
        assert!(msg("process {\n env e\n}").contains("declare it in `voice`"));
        assert!(msg("process {\n let x = in\n let x = 2\n}").contains("in use already"));
        assert!(msg("sound t \"a.wav\"\nprocess {\n out = t\n}").contains("is a sound"));
        // arrays and loops
        assert!(msg("process {\n var a[4] = 0\n out = a[4]\n}").contains("has 4 places, 0 .. 3: there is no place 4"));
        assert!(msg("process {\n var a[4] = 0\n for i in 0 .. 4 {\n a[i] = 1\n }\n}").contains("there is no place 4"));
        assert!(msg("process {\n var a[4] = 0\n out = a\n}").contains("read one place"));
        assert!(msg("process {\n var a[4] = 0\n a = 1\n}").contains("set one place"));
        assert!(msg("process {\n var x = 0\n out = x[1]\n}").contains("one number, not an array"));
        assert!(msg("process {\n var a[in] = 0\n}").contains("known when the code is read"));
        assert!(msg("process {\n for i in 0 .. 3 {\n i = 1\n }\n}").contains("cannot be set"));
        assert!(msg("knob n 1 .. 8 = 4\nprocess {\n for i in 0 .. n {\n i = 1\n }\n}").contains("counts the loop"));
        // One of several picked as the sound plays is fine; one known to be past the end is not.
        assert!(compile("knob n 1 .. 8 = 4\nprocess {\n filter f[8]\n for i in 0 .. n {\n out = f[i].lp(in, 100, 1)\n }\n}").is_ok());
        assert!(msg("process {\n filter f[8]\n out = f[8].lp(in, 100, 1)\n}").contains("there is no 8"));
        assert!(msg("process {\n break\n}").contains("belong in a loop"));
        assert!(msg("process {\n var a[4] = 0\n var b[8] = 0\n fft(a, b)\n}").contains("one length"));
        assert!(msg("process {\n var a[4] = 0\n fft(a, in)\n}").contains("`in` is not one"));
        assert!(msg("process {\n sin(1)\n}").contains("not used here"));
        assert!(msg("process {\n outl = in\n outr = inr\n}").contains("runs once a sample for both sides"));
        assert!(msg("process {\n var a[2] = [1, 2, 3]\n}").contains("2 places but 3 values"));
        assert!(msg("process {\n out = [1, 2]\n}").contains("gives an array its values"));
        assert!(msg("process {\n filter f[3]\n out = f.lp(in, 100, 1)\n}").contains("say which"));
        assert!(msg("process {\n filter f[3]\n out = f[3].lp(in, 100, 1)\n}").contains("there is no 3"));
        assert!(compile("process {\n filter f[3]\n out = f[floor(in)].lp(in, 100, 1)\n}").is_ok());
        // functions
        assert!(msg("fn f(x) = x + y\nprocess {\n out = 0\n}").contains("`y` is not one of the function's values"));
        assert!(msg("fn f(x) = g(x)\nprocess {\n out = 0\n}").contains("no function `g`"));
        assert!(msg("fn f(x) = f(x)\nprocess {\n out = f(in)\n}").contains("calls itself"));
        assert!(msg("fn f(x) = x\nprocess {\n out = f(1, 2)\n}").contains("takes 1 value, not 2"));
        assert!(msg("fn sin(x) = x\nprocess {\n out = 0\n}").contains("a built-in function"));
        // glide and side inputs
        assert!(msg("process {\n out = glide(0.1)\n}").contains("belongs in `voice`"));
        assert!(msg("side key\nin notes\nvoice {\n out = key\n}").contains("side input"));
        assert!(msg("side key\nprocess {\n key = 1\n}").contains("read, not set"));
        assert!(msg("side key\nprocess {\n out = key.x\n}").contains("`key.l`"));
        assert!(msg("expression press 0 .. 1 = 0\nprocess {\n out = press\n}").contains("a voice reads it"));
        assert!(msg("expression press 0 .. 1 = 0\nin notes\nvoice {\n press = 1\n}").contains("commands to the note set it"));
    }
}
