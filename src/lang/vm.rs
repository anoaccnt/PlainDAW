//! Runs compiled instrument code: one context (registers and state objects) a sample at a time.

use super::compile::{bin, f1, f2, f3, slot, Channel, FilterMode, Instr, Program};

/// Recorded sound, as an instrument reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Take {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub rate: f64,
}

impl Take {
    pub fn seconds(&self) -> f64 {
        self.left.len() as f64 / self.rate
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
}

impl Svf {
    fn run(&mut self, mode: FilterMode, x: f64, cutoff: f64, q: f64, db: f64, rate: f64) -> f64 {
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
        let a3 = g * a2;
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

/// One run of a block: a voice, or one side of the sound code.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub regs: Vec<f64>,
    pub delays: Vec<DelayLine>,
    pub filters: Vec<Svf>,
    pub envs: Vec<Adsr>,
    rng: u64,
    pub ended: bool,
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

    fn noise(&mut self) -> f64 {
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

/// The place an index names in an array `len` long: past the end it comes round again (-1 is the
/// last); a value that is not a number is the first.
#[inline]
fn place(i: f64, len: u32) -> usize {
    if i.is_finite() {
        (i.floor() as i64).rem_euclid(len as i64) as usize
    } else {
        0
    }
}

pub fn run(code: &[Instr], ctx: &mut Ctx, takes: &[Take], rate: f64) {
    let mut pc = 0usize;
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
                let samples = r[t as usize] * rate;
                let v = ctx.delays[o as usize].read(if samples.is_finite() { samples } else { 1.0 });
                ctx.regs[d as usize] = v;
            }
            Instr::DelayWrite { o, x } => {
                let v = r[x as usize];
                ctx.delays[o as usize].push(v);
            }
            Instr::Filter { mode, d, o, x, f, q, g } => {
                let (xv, fv, qv, gv) = (r[x as usize], r[f as usize], r[q as usize], r[g as usize]);
                let v = ctx.filters[o as usize].run(mode, xv, fv, qv, gv, rate);
                ctx.regs[d as usize] = v;
            }
            Instr::Adsr { d, o, a, dc, s, r: rr } => {
                let gate = r[slot::GATE as usize] > 0.0;
                let (av, dv, sv, rv) = (r[a as usize], r[dc as usize], r[s as usize], r[rr as usize]);
                let v = ctx.envs[o as usize].run(gate, av, dv, sv, rv, rate);
                ctx.regs[d as usize] = v;
            }
            Instr::EnvDone { d, o } => {
                let v = if ctx.envs[o as usize].done() { 1.0 } else { 0.0 };
                ctx.regs[d as usize] = v;
            }
            Instr::Take { ch, d, t, at } => r[d as usize] = takes[t as usize].read(ch, r[at as usize]),
            Instr::TakeLen { d, t } => r[d as usize] = takes[t as usize].seconds(),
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
        let decls = Decls { knobs: &n.knobs, exprs: &n.exprs, takes: &[], sides: &n.sides, fns: &n.fns };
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
        let decls = Decls { knobs: &[], exprs: &[], takes: &[], sides: &[], fns: &[] };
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
            let decls = Decls { knobs: &[], exprs: &[], takes: &[], sides: &[], fns: &[] };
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
        // Each place of `var x[n] = noise()` gets its own.
        let out = process("process {\n var x[2] = noise()\n out = x[0] - x[1]\n}", 1);
        assert_ne!(out[0], 0.0);
        // A function with a body: its `let`s, then what it gives.
        let out = process("fn f(x) {\n let y = x * 2\n let z = y + 1\n z * z\n}\nprocess {\n var n = 0\n n += 1\n out = f(n)\n}", 2);
        assert_eq!(out, vec![9.0, 25.0]);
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
    fn takes_are_read_between_samples() {
        let t = Take { left: vec![0.0, 1.0, 0.0], right: vec![0.0, -1.0, 0.0], rate: 2.0 };
        assert_eq!(t.read(Channel::Left, 0.25), 0.5);
        assert_eq!(t.read(Channel::Right, 0.5), -1.0);
        assert_eq!(t.read(Channel::Mono, 0.5), 0.0);
        assert_eq!(t.read(Channel::Left, 5.0), 0.0);
        assert_eq!(t.seconds(), 1.5);
    }
}
