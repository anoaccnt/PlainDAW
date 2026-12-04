//! Runs compiled instrument code: one context (registers and state objects) a sample at a time.

use super::compile::{bin, f1, f2, f3, slot, Channel, FilterMode, Instr, Obj, Program};
use super::dsp::{Fft, C};

/// The most passes back to a loop's start one run of a block makes: past it, the loop is taken not
/// to end, and the run stops there (and says so).
pub const MOST_LOOP_PASSES: u64 = 4_000_000;

/// Recorded sound, as an instrument reads it. Its samples are shared: a sound file read once is
/// the same samples in every reading of the song that still uses it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub left: std::sync::Arc<Vec<f32>>,
    pub right: std::sync::Arc<Vec<f32>>,
    pub rate: f64,
}

impl Sound {
    pub fn seconds(&self) -> f64 {
        self.left.len() as f64 / self.rate
    }

    /// Sample `i` exactly (the whole number below it); 0 outside the sound.
    pub fn at(&self, ch: Channel, i: f64) -> f64 {
        if !(i >= 0.0) || i >= self.left.len() as f64 {
            return 0.0;
        }
        let k = i as usize;
        match ch {
            Channel::Left => self.left[k] as f64,
            Channel::Right => self.right[k] as f64,
            Channel::Mono => 0.5 * (self.left[k] as f64 + self.right[k] as f64),
        }
    }

    /// The sound `t` seconds in, between samples by straight lines; silence outside it.
    pub fn read(&self, ch: Channel, t: f64) -> f64 {
        let pos = t * self.rate;
        if !(pos >= 0.0) || pos > (self.left.len() as f64 - 1.0) {
            return 0.0;
        }
        let i = pos.floor() as usize;
        let frac = pos - i as f64;
        let at = |side: &[f32], k: usize| side.get(k).copied().unwrap_or(0.0) as f64;
        let get = |k: usize| match ch {
            Channel::Left => at(&self.left, k),
            Channel::Right => at(&self.right, k),
            Channel::Mono => 0.5 * (at(&self.left, k) + at(&self.right, k)),
        };
        let a = get(i);
        a + (get(i + 1) - a) * frac
    }
}

#[derive(Debug, Clone)]
pub struct DelayLine {
    buf: Vec<f64>,
    write: usize,
}

impl DelayLine {
    fn new(seconds: f64, rate: f64) -> Self {
        DelayLine { buf: vec![0.0; (seconds * rate).ceil() as usize + 2], write: 0 }
    }

    /// What was written `samples` ago (1 is the latest write), between samples by straight lines.
    fn read(&self, samples: f64) -> f64 {
        let len = self.buf.len();
        let d = if samples >= 1.0 { samples.min((len - 1) as f64) } else { 1.0 };
        let pos = self.write as f64 + len as f64 - d;
        let i = pos.floor();
        let frac = pos - i;
        let i = i as usize;
        let a = self.buf[i % len];
        let b = self.buf[(i + 1) % len];
        a + (b - a) * frac
    }

    fn push(&mut self, x: f64) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) % self.buf.len();
    }
}

/// A state-variable filter (the trapezoidal form, after Andrew Simper): stable at every setting,
/// and every shape from the same two states.
#[derive(Debug, Clone, Copy, Default)]
pub struct Svf {
    ic1: f64,
    ic2: f64,
    /// The coefficients last worked out, and what they were worked out from (a filter whose
    /// cutoff, q and gain stay put does not work them out again).
    made: Option<(FilterMode, [u64; 4])>,
    coef: [f64; 5],
}

impl Svf {
    fn run(&mut self, mode: FilterMode, x: f64, cutoff: f64, q: f64, db: f64, rate: f64) -> f64 {
        let key = (mode, [cutoff.to_bits(), q.to_bits(), db.to_bits(), rate.to_bits()]);
        if self.made != Some(key) {
            let cutoff = if cutoff.is_finite() { cutoff.clamp(1.0, 0.49 * rate) } else { 1000.0 };
            let q = if q.is_finite() { q.max(0.05) } else { 0.7 };
            let a = 10f64.powf(if db.is_finite() { db.clamp(-60.0, 60.0) } else { 0.0 } / 40.0);
            let tan = (std::f64::consts::PI * cutoff / rate).tan();
            let (g, k) = match mode {
                FilterMode::Peak => (tan, 1.0 / (q * a)),
                FilterMode::Lowshelf => (tan / a.sqrt(), 1.0 / q),
                FilterMode::Highshelf => (tan * a.sqrt(), 1.0 / q),
                _ => (tan, 1.0 / q),
            };
            let a1 = 1.0 / (1.0 + g * (g + k));
            let a2 = g * a1;
            self.coef = [a1, a2, g * a2, k, a];
            self.made = Some(key);
        }
        let [a1, a2, a3, k, a] = self.coef;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        match mode {
            FilterMode::Lp => v2,
            FilterMode::Bp => v1,
            FilterMode::Hp => x - k * v1 - v2,
            FilterMode::Notch => x - k * v1,
            FilterMode::Allpass => x - 2.0 * k * v1,
            FilterMode::Peak => x + k * (a * a - 1.0) * v1,
            FilterMode::Lowshelf => x + k * (a - 1.0) * v1 + (a * a - 1.0) * v2,
            FilterMode::Highshelf => a * a * x + k * (1.0 - a) * a * v1 + (1.0 - a * a) * v2,
        }
    }
}

/// Attack, decay, sustain, release, in straight lines, following the voice's gate.
#[derive(Debug, Clone, Copy, Default)]
pub struct Adsr {
    level: f64,
    stage: u8, // 0 idle, 1 attack, 2 decay, 3 sustain, 4 release
    started: bool,
    release_from: f64,
}

impl Adsr {
    fn run(&mut self, gate: bool, a: f64, d: f64, s: f64, r: f64, rate: f64) -> f64 {
        let s = if s.is_finite() { s.clamp(0.0, 1.0) } else { 1.0 };
        let step = |t: f64| 1.0 / (if t.is_finite() { t.max(1e-5) } else { 1e-5 } * rate);
        if gate {
            if self.stage == 0 || self.stage == 4 {
                self.stage = 1;
                self.started = true;
            }
        } else if self.stage != 0 && self.stage != 4 {
            self.stage = 4;
            self.release_from = self.level;
        }
        match self.stage {
            1 => {
                self.level += step(a);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = 2;
                }
            }
            2 => {
                self.level -= (1.0 - s) * step(d);
                if self.level <= s {
                    self.level = s;
                    self.stage = 3;
                }
            }
            3 => self.level = s,
            4 => {
                self.level -= self.release_from * step(r);
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = 0;
                }
            }
            _ => self.level = 0.0,
        }
        self.level
    }

    pub fn done(&self) -> bool {
        self.started && self.stage == 0
    }
}

/// A note a node holds, as its sound code sees it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeldNote {
    pub id: f64,
    pub pitch: f64,
    pub vel: f64,
    pub age: f64,
    pub from: f64,
    /// Its own values: its bend, then the node's `expression`s.
    pub values: Vec<f64>,
}

/// One run of a block: a voice, or one side of the sound code.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub regs: Vec<f64>,
    pub delays: Vec<DelayLine>,
    pub filters: Vec<Svf>,
    pub envs: Vec<Adsr>,
    rng: u64,
    pub ended: bool,
    /// A loop that did not end stopped a run: the code runs no more (a voice ends; the sound code
    /// is silent from then).
    pub runaway: bool,
    /// The notes the node holds now, oldest first (the engine keeps it, for the sound code).
    pub notes: Vec<HeldNote>,
    /// Fourier transforms by length, worked out the first time one is needed.
    ffts: Vec<Fft>,
    scratch: Vec<C>,
}

impl Ctx {
    pub fn new(prog: &Program, rate: f64, seed: u64) -> Self {
        let mut ctx = Ctx {
            regs: vec![0.0; prog.nregs],
            delays: prog.delays.iter().map(|s| DelayLine::new(*s, rate)).collect(),
            filters: vec![Svf::default(); prog.filters],
            envs: vec![Adsr::default(); prog.envs],
            rng: 0,
            ended: false,
            runaway: false,
            notes: Vec::new(),
            ffts: Vec::new(),
            scratch: Vec::new(),
        };
        ctx.restart(prog, rate, seed);
        ctx
    }

    /// Everything back to its start (a voice taken for a new note): built-in values are set after.
    pub fn restart(&mut self, prog: &Program, rate: f64, seed: u64) {
        self.regs.iter_mut().for_each(|r| *r = 0.0);
        for (r, v) in &prog.presets {
            self.regs[*r as usize] = *v;
        }
        self.regs[slot::RATE as usize] = rate;
        self.regs[slot::PI as usize] = std::f64::consts::PI;
        self.regs[slot::TAU as usize] = std::f64::consts::TAU;
        for d in &mut self.delays {
            d.buf.iter_mut().for_each(|x| *x = 0.0);
            d.write = 0;
        }
        self.filters.iter_mut().for_each(|f| *f = Svf::default());
        self.envs.iter_mut().for_each(|e| *e = Adsr::default());
        self.rng = seed | 1;
        self.ended = false;
    }

    pub(crate) fn noise(&mut self) -> f64 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let v = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    pub fn envs_done(&self) -> bool {
        !self.envs.is_empty() && self.envs.iter().all(|e| e.done())
    }
}

// What the instructions that do more than arithmetic do: one function each, for the interpreter and
// for the code compiled to native code alike, so the two give the same sound to the bit.

pub(crate) fn op_note(ctx: &Ctx, what: super::compile::NoteWhat, k: f64, i: f64) -> f64 {
    use super::compile::NoteWhat;
    let held = &ctx.notes;
    let note = if k >= 0.0 { held.get(k as usize) } else { None };
    match (what, note) {
        (NoteWhat::Count, _) => held.len() as f64,
        (_, None) => 0.0,
        (NoteWhat::Pitch, Some(n)) => n.pitch,
        (NoteWhat::Vel, Some(n)) => n.vel,
        (NoteWhat::Age, Some(n)) => n.age,
        (NoteWhat::Id, Some(n)) => n.id,
        (NoteWhat::From, Some(n)) => n.from,
        (NoteWhat::Value, Some(n)) => {
            if i >= 0.0 {
                n.values.get(i as usize).copied().unwrap_or(0.0)
            } else {
                0.0
            }
        }
    }
}

pub(crate) fn op_fft(ctx: &mut Ctx, re: u32, im: u32, len: u32, inverse: bool) {
    let n = len as usize;
    if !ctx.ffts.iter().any(|f| f.size() == n) {
        ctx.ffts.push(Fft::new(n));
    }
    let fft = ctx.ffts.iter().find(|f| f.size() == n).unwrap();
    ctx.scratch.clear();
    ctx.scratch.extend((0..n).map(|k| (ctx.regs[re as usize + k], ctx.regs[im as usize + k])));
    fft.run(&mut ctx.scratch, inverse);
    for (k, c) in ctx.scratch.iter().enumerate() {
        ctx.regs[re as usize + k] = c.0;
        ctx.regs[im as usize + k] = c.1;
    }
}

pub(crate) fn op_delay_read(ctx: &mut Ctx, o: u16, t: f64, rate: f64) -> f64 {
    let samples = t * rate;
    ctx.delays[o as usize].read(if samples.is_finite() { samples } else { 1.0 })
}

pub(crate) fn op_delay_write(ctx: &mut Ctx, o: u16, x: f64) {
    ctx.delays[o as usize].push(x);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn op_filter(ctx: &mut Ctx, mode: FilterMode, o: u16, x: f64, f: f64, q: f64, g: f64, rate: f64) -> f64 {
    ctx.filters[o as usize].run(mode, x, f, q, g, rate)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn op_adsr(ctx: &mut Ctx, o: u16, gate: f64, a: f64, d: f64, s: f64, r: f64, rate: f64) -> f64 {
    ctx.envs[o as usize].run(gate > 0.0, a, d, s, r, rate)
}

pub(crate) fn op_env_done(ctx: &Ctx, o: u16) -> f64 {
    if ctx.envs[o as usize].done() {
        1.0
    } else {
        0.0
    }
}

/// Which state object an instruction works on, its index read from the registers when it is
/// picked as the sound plays.
pub(crate) fn which(o: Obj, regs: &[f64]) -> u16 {
    match o.i {
        Some(i) => o.first + place(regs[i as usize], o.count as u32) as u16,
        None => o.first,
    }
}

/// The place an index names in an array `len` long: past the end it comes round again (-1 is the
/// last); a value that is not a number is the first.
#[inline]
pub(crate) fn place(i: f64, len: u32) -> usize {
    if i.is_finite() {
        (i.floor() as i64).rem_euclid(len as i64) as usize
    } else {
        0
    }
}

/// A program's `init` (when `init`) or its code: compiled to native code when it is and `native`
/// is asked for, else interpreted. The two give the same sound, to the bit.
pub fn exec(prog: &Program, init: bool, native: bool, ctx: &mut Ctx, sounds: &[Sound], rate: f64) {
    if ctx.runaway {
        return;
    }
    if native {
        if let Some(n) = &prog.native {
            n.run(init, ctx, sounds, rate);
            return;
        }
    }
    run(if init { &prog.init } else { &prog.code }, ctx, sounds, rate)
}

/// Interprets code (the reference for what compiled code does).
pub fn run(code: &[Instr], ctx: &mut Ctx, sounds: &[Sound], rate: f64) {
    if ctx.runaway {
        return;
    }
    let mut pc = 0usize;
    let mut passes = 0u64;
    while pc < code.len() {
        let r = &mut ctx.regs;
        match code[pc] {
            Instr::Copy { d, s } => r[d as usize] = r[s as usize],
            Instr::Neg { d, a } => r[d as usize] = -r[a as usize],
            Instr::Not { d, a } => r[d as usize] = if r[a as usize] == 0.0 { 1.0 } else { 0.0 },
            Instr::Bin { op, d, a, b } => r[d as usize] = bin(op, r[a as usize], r[b as usize]),
            Instr::F1 { f, d, a } => r[d as usize] = f1(f, r[a as usize]),
            Instr::F2 { f, d, a, b } => r[d as usize] = f2(f, r[a as usize], r[b as usize]),
            Instr::F3 { f, d, a, b, c } => r[d as usize] = f3(f, r[a as usize], r[b as usize], r[c as usize]),
            Instr::Load { d, base, len, i } => r[d as usize] = r[base as usize + place(r[i as usize], len)],
            Instr::Store { base, len, i, s } => {
                let at = base as usize + place(r[i as usize], len);
                r[at] = r[s as usize];
            }
            Instr::Noise { d } => {
                let v = ctx.noise();
                ctx.regs[d as usize] = v;
            }
            Instr::Note { what, d, k, i } => {
                let (kv, iv) = (r[k as usize], r[i as usize]);
                ctx.regs[d as usize] = op_note(ctx, what, kv, iv);
            }
            Instr::Fill { base, len, s } => {
                let v = r[s as usize];
                r[base as usize..(base + len) as usize].fill(v);
            }
            Instr::Back { to } => {
                passes += 1;
                if passes > MOST_LOOP_PASSES {
                    ctx.runaway = true;
                    return;
                }
                pc = to as usize;
                continue;
            }
            Instr::Fft { re, im, len, inverse } => op_fft(ctx, re, im, len, inverse),
            Instr::SoundAt { ch, d, t, i } => r[d as usize] = sounds[which(t, r) as usize].at(ch, r[i as usize]),
            Instr::SoundFrames { d, t } => r[d as usize] = sounds[which(t, r) as usize].left.len() as f64,
            Instr::SoundRate { d, t } => r[d as usize] = sounds[which(t, r) as usize].rate,
            Instr::Jz { c, to } => {
                if r[c as usize] == 0.0 {
                    pc = to as usize;
                    continue;
                }
            }
            Instr::Jmp { to } => {
                pc = to as usize;
                continue;
            }
            Instr::DelayRead { d, o, t } => {
                let (o, tv) = (which(o, r), r[t as usize]);
                ctx.regs[d as usize] = op_delay_read(ctx, o, tv, rate);
            }
            Instr::DelayWrite { o, x } => {
                let (o, v) = (which(o, r), r[x as usize]);
                op_delay_write(ctx, o, v);
            }
            Instr::Filter { mode, d, o, x, f, q, g } => {
                let o = which(o, r);
                let (xv, fv, qv, gv) = (r[x as usize], r[f as usize], r[q as usize], r[g as usize]);
                ctx.regs[d as usize] = op_filter(ctx, mode, o, xv, fv, qv, gv, rate);
            }
            Instr::Adsr { d, o, a, dc, s, r: rr } => {
                let (o, gate) = (which(o, r), r[slot::GATE as usize]);
                let (av, dv, sv, rv) = (r[a as usize], r[dc as usize], r[s as usize], r[rr as usize]);
                ctx.regs[d as usize] = op_adsr(ctx, o, gate, av, dv, sv, rv, rate);
            }
            Instr::EnvDone { d, o } => {
                let o = which(o, r);
                ctx.regs[d as usize] = op_env_done(ctx, o)
            }
            Instr::Sound { ch, d, t, at } => r[d as usize] = sounds[which(t, r) as usize].read(ch, r[at as usize]),
            Instr::SoundLen { d, t } => r[d as usize] = sounds[which(t, r) as usize].seconds(),
            Instr::End => {
                ctx.ended = true;
                return;
            }
        }
        pc += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::compile::{compile_block, Decls, Kind};
    use crate::lang::parser::parse_node;

    fn process(src: &str, samples: usize) -> Vec<f64> {
        let n = parse_node(src).unwrap();
        let decls =
            Decls { knobs: &n.knobs, exprs: &n.exprs, sounds: &[], sides: &n.sides, fns: &n.fns, objects: &n.objects, notes: false };
        let p = compile_block(Kind::Process, n.process.as_ref().unwrap(), decls, "t").unwrap();
        let mut ctx = Ctx::new(&p, 48000.0, 7);
        run(&p.init, &mut ctx, &[], 48000.0);
        (0..samples)
            .map(|i| {
                ctx.regs[slot::IN as usize] = if i == 0 { 1.0 } else { 0.0 };
                run(&p.code, &mut ctx, &[], 48000.0);
                ctx.regs[slot::POUT as usize]
            })
            .collect()
    }

    #[test]
    fn arithmetic_and_choices() {
        let out = process("process {\n let x = 7 % 3 + 2 * 3 - 1\n out = x > 5 && !(x == 7) ? x : -1\n}", 1);
        assert_eq!(out[0], 6.0);
        let out = process("process {\n out = -7 % 3\n}", 1);
        assert_eq!(out[0], 2.0);
    }

    #[test]
    fn state_lasts_from_sample_to_sample() {
        let out = process("process {\n var n = 10\n n = n + 1\n out = n\n}", 3);
        assert_eq!(out, vec![11.0, 12.0, 13.0]);
    }

    #[test]
    fn if_and_else() {
        let out = process(
            "process {\n var n = 0\n n = n + 1\n if n == 2 {\n out = 20\n } else if n == 3 {\n out = 30\n } else {\n out = 1\n }\n}",
            4,
        );
        assert_eq!(out, vec![1.0, 20.0, 30.0, 1.0]);
    }

    #[test]
    fn a_delay_gives_back_what_it_took() {
        // 3 samples at 48 kHz: the impulse comes out 3 samples later.
        let out = process("process {\n delay d 1\n let y = d.read(3 / rate)\n d.write(in)\n out = y\n}", 6);
        assert_eq!(out, vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_filter_passes_what_it_should() {
        let n = parse_node("process {\n filter f\n out = f.lp(in, 500, 0.7)\n}").unwrap();
        let decls = Decls { knobs: &[], exprs: &[], sounds: &[], sides: &[], fns: &[], objects: &[], notes: false };
        let p = compile_block(Kind::Process, n.process.as_ref().unwrap(), decls, "t").unwrap();
        let level = |hz: f64| {
            let mut ctx = Ctx::new(&p, 48000.0, 1);
            let mut peak: f64 = 0.0;
            for i in 0..48000 {
                ctx.regs[slot::IN as usize] = (std::f64::consts::TAU * hz * i as f64 / 48000.0).sin();
                run(&p.code, &mut ctx, &[], 48000.0);
                if i > 24000 {
                    peak = peak.max(ctx.regs[slot::POUT as usize].abs());
                }
            }
            peak
        };
        assert!(level(50.0) > 0.95);
        assert!(level(8000.0) < 0.01);
    }

    #[test]
    fn the_eq_shapes_do_what_they_say() {
        // The level a sine comes out at, through `out = <shape>` once it has settled.
        let level = |shape: &str, hz: f64| {
            let n = parse_node(&format!("process {{\n filter f\n out = f.{shape}\n}}")).unwrap();
            let decls = Decls { knobs: &[], exprs: &[], sounds: &[], sides: &[], fns: &[], objects: &[], notes: false };
            let p = compile_block(Kind::Process, n.process.as_ref().unwrap(), decls, "t").unwrap();
            let mut ctx = Ctx::new(&p, 48000.0, 1);
            let mut peak: f64 = 0.0;
            for i in 0..48000 {
                ctx.regs[slot::IN as usize] = (std::f64::consts::TAU * hz * i as f64 / 48000.0).sin();
                run(&p.code, &mut ctx, &[], 48000.0);
                if i > 24000 {
                    peak = peak.max(ctx.regs[slot::POUT as usize].abs());
                }
            }
            20.0 * peak.log10()
        };
        let near = |a: f64, b: f64| (a - b).abs() < 0.3;
        assert!(near(level("peak(in, 1000, 1, 6)", 1000.0), 6.0));
        assert!(near(level("peak(in, 1000, 1, 6)", 100.0), 0.0) && near(level("peak(in, 1000, 1, 6)", 10000.0), 0.0));
        assert!(near(level("lowshelf(in, 1000, 0.7, -9)", 50.0), -9.0) && near(level("lowshelf(in, 1000, 0.7, -9)", 15000.0), 0.0));
        assert!(near(level("highshelf(in, 1000, 0.7, 4)", 15000.0), 4.0) && near(level("highshelf(in, 1000, 0.7, 4)", 50.0), 0.0));
        assert!(near(level("allpass(in, 1000, 0.7)", 300.0), 0.0) && near(level("allpass(in, 1000, 0.7)", 3000.0), 0.0));
    }

    #[test]
    fn noise_is_the_same_every_time() {
        let a = process("process {\n out = noise()\n}", 100);
        let b = process("process {\n out = noise()\n}", 100);
        assert_eq!(a, b);
        assert!(a.iter().all(|v| (-1.0..1.0).contains(v)));
        assert!(a.iter().any(|v| *v > 0.5) && a.iter().any(|v| *v < -0.5));
    }

    #[test]
    fn arrays_loops_and_functions() {
        // Three sines a fifth apart, summed in a loop, through a function of the node's own.
        let out = process(
            "fn half(x) = x * 0.5\nprocess {\n var n[3] = 0\n let s = 0\n for i in 0 .. 2 {\n n[i] += i + 1\n s += half(n[i])\n }\n out = s\n}",
            2,
        );
        assert_eq!(out, vec![3.0, 6.0]);
        // A place worked out as it plays comes round past the end; and it can be set.
        let out = process("process {\n var t = [10, 20, 30]\n var k = -1\n k += 1\n t[k + 3] += 1\n out = t[k - 1]\n}", 4);
        assert_eq!(out, vec![30.0, 11.0, 21.0, 31.0]);
        // `var x[n] = VALUE`: worked out once, every place the same.
        let out = process("process {\n var x[2] = noise()\n out = x[0] - x[1]\n}", 1);
        assert_eq!(out[0], 0.0);
        // A function with a body: its `let`s, then what it gives.
        let out = process("fn f(x) {\n let y = x * 2\n let z = y + 1\n z * z\n}\nprocess {\n var n = 0\n n += 1\n out = f(n)\n}", 2);
        assert_eq!(out, vec![9.0, 25.0]);
    }

    #[test]
    fn loops_that_run_as_the_sound_plays() {
        // while, break, continue: the odd numbers below 10, summed, stopping past 7.
        let out = process(
            "process {\n let i = 0\n let s = 0\n while 1 {\n i += 1\n if i % 2 == 0 {\n continue\n }\n if i > 7 {\n break\n }\n s += i\n }\n out = s\n}",
            1,
        );
        assert_eq!(out[0], 16.0); // 1 + 3 + 5 + 7
                                  // A `for` whose last value is known only as it plays (here, the sample count).
        let out = process("process {\n var n = 0\n n += 1\n let s = 0\n for i in 1 .. n {\n s += i\n }\n out = s\n}", 4);
        assert_eq!(out, vec![1.0, 3.0, 6.0, 10.0]);
        // A long one, past what is written out: 100000 passes.
        let out = process("process {\n let s = 0\n for i in 1 .. 100000 {\n s += 1\n }\n out = s\n}", 1);
        assert_eq!(out[0], 100000.0);
        // A loop that does not end is stopped, and says so.
        let n = parse_node("process {\n while 1 {\n }\n out = 1\n}").unwrap();
        let decls = Decls { knobs: &[], exprs: &[], sounds: &[], sides: &[], fns: &[], objects: &[], notes: false };
        let p = compile_block(Kind::Process, n.process.as_ref().unwrap(), decls, "t").unwrap();
        let mut ctx = Ctx::new(&p, 48000.0, 1);
        run(&p.code, &mut ctx, &[], 48000.0);
        assert!(ctx.runaway);
    }

    #[test]
    fn the_fourier_transform_on_arrays() {
        // A cosine of 3 cycles in 16 samples: all its energy in bins 3 and 13; and back again.
        let out = process(
            "process {\n var re[16] = 0\n var im[16] = 0\n for k in 0 .. 15 {\n re[k] = cos(tau * 3 * k / 16)\n im[k] = 0\n }\n \
             fft(re, im)\n let peak = re[3] + re[13]\n let rest = abs(re[2]) + abs(im[3]) + abs(re[5])\n ifft(re, im)\n \
             out = peak * 1000 + rest * 1000000 + abs(re[1] - cos(tau * 3 / 16)) * 1e9\n}",
            1,
        );
        assert!((out[0] - 16000.0).abs() < 1e-6, "{}", out[0]); // 8 + 8, nothing elsewhere, the same back
    }

    #[test]
    fn bits() {
        let one = |e: &str| process(&format!("process {{\n out = {e}\n}}"), 1)[0];
        assert_eq!(one("bitand(12, 10)"), 8.0);
        assert_eq!(one("bitor(12, 10)"), 14.0);
        assert_eq!(one("bitxor(12, 10)"), 6.0);
        assert_eq!(one("bitnot(0)"), -1.0);
        assert_eq!(one("shl(3, 4)"), 48.0);
        assert_eq!(one("shr(-16, 2)"), -4.0);
        assert_eq!(one("bitand(7.9, 255)"), 7.0); // (fractions dropped)
    }

    #[test]
    fn the_new_functions() {
        let one = |e: &str| process(&format!("process {{\n out = {e}\n}}"), 1)[0];
        assert_eq!(one("fold(0.5)"), 0.5);
        assert!((one("fold(1.5)") - 0.5).abs() < 1e-12);
        assert!((one("fold(-1.25)") + 0.75).abs() < 1e-12);
        assert_eq!(one("smoothstep(0, 1, 0.5)"), 0.5);
        assert_eq!(one("smoothstep(0, 1, 2)"), 1.0);
        assert_eq!(one("trunc(-1.5)"), -1.0);
        // Away from the jump the band-limited saw is the plain one; at it, softened.
        assert_eq!(one("blsaw(0.5, 0.01)"), one("saw(0.5)"));
        assert!(one("blsaw(0.001, 0.01)").abs() < 0.9);
        assert_eq!(one("blsquare(0.25, 0.01)"), 1.0);
    }

    #[test]
    fn sounds_are_read_between_samples() {
        let t = Sound { left: vec![0.0, 1.0, 0.0].into(), right: vec![0.0, -1.0, 0.0].into(), rate: 2.0 };
        assert_eq!(t.read(Channel::Left, 0.25), 0.5);
        assert_eq!(t.read(Channel::Right, 0.5), -1.0);
        assert_eq!(t.read(Channel::Mono, 0.5), 0.0);
        assert_eq!(t.read(Channel::Left, 5.0), 0.0);
        assert_eq!(t.seconds(), 1.5);
    }
}
