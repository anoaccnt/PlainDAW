//! Runs compiled instrument code: one context (registers and state objects) a sample at a time.

use super::compile::{slot, Channel, FilterMode, Instr, Program, F1, F2, F3};
use super::parser::BinOp;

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

/// A state-variable filter (the trapezoidal form): stable at every setting.
#[derive(Debug, Clone, Copy, Default)]
pub struct Svf {
    ic1: f64,
    ic2: f64,
}

impl Svf {
    fn run(&mut self, mode: FilterMode, x: f64, cutoff: f64, q: f64, rate: f64) -> f64 {
        let cutoff = if cutoff.is_finite() { cutoff.clamp(1.0, 0.49 * rate) } else { 1000.0 };
        let q = if q.is_finite() { q.max(0.05) } else { 0.7 };
        let g = (std::f64::consts::PI * cutoff / rate).tan();
        let k = 1.0 / q;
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

fn wrap(x: f64) -> f64 {
    x - x.floor()
}

pub fn run(code: &[Instr], ctx: &mut Ctx, takes: &[Take], rate: f64) {
    let mut pc = 0usize;
    while pc < code.len() {
        let r = &mut ctx.regs;
        match code[pc] {
            Instr::Copy { d, s } => r[d as usize] = r[s as usize],
            Instr::Neg { d, a } => r[d as usize] = -r[a as usize],
            Instr::Not { d, a } => r[d as usize] = if r[a as usize] == 0.0 { 1.0 } else { 0.0 },
            Instr::Bin { op, d, a, b } => {
                let (x, y) = (r[a as usize], r[b as usize]);
                let truth = |c: bool| if c { 1.0 } else { 0.0 };
                r[d as usize] = match op {
                    BinOp::Add => x + y,
                    BinOp::Sub => x - y,
                    BinOp::Mul => x * y,
                    BinOp::Div => x / y,
                    BinOp::Mod => {
                        if y == 0.0 {
                            0.0
                        } else {
                            x - y * (x / y).floor()
                        }
                    }
                    BinOp::Lt => truth(x < y),
                    BinOp::Le => truth(x <= y),
                    BinOp::Gt => truth(x > y),
                    BinOp::Ge => truth(x >= y),
                    BinOp::Eq => truth(x == y),
                    BinOp::Ne => truth(x != y),
                    BinOp::And => truth(x != 0.0 && y != 0.0),
                    BinOp::Or => truth(x != 0.0 || y != 0.0),
                };
            }
            Instr::F1 { f, d, a } => {
                let x = r[a as usize];
                r[d as usize] = match f {
                    F1::Sin => x.sin(),
                    F1::Cos => x.cos(),
                    F1::Tan => x.tan(),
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
                };
            }
            Instr::F2 { f, d, a, b } => {
                let (x, y) = (r[a as usize], r[b as usize]);
                r[d as usize] = match f {
                    F2::Min => x.min(y),
                    F2::Max => x.max(y),
                    F2::Pow => x.powf(y),
                    F2::Atan2 => x.atan2(y),
                    F2::Mod => {
                        if y == 0.0 {
                            0.0
                        } else {
                            x - y * (x / y).floor()
                        }
                    }
                };
            }
            Instr::F3 { f, d, a, b, c } => {
                let (x, y, z) = (r[a as usize], r[b as usize], r[c as usize]);
                r[d as usize] = match f {
                    F3::Clamp => x.max(y).min(z),
                    F3::Mix => x + (y - x) * z,
                };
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
            Instr::Filter { mode, d, o, x, f, q } => {
                let (xv, fv, qv) = (r[x as usize], r[f as usize], r[q as usize]);
                let v = ctx.filters[o as usize].run(mode, xv, fv, qv, rate);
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
    use crate::lang::compile::{compile_block, Kind};
    use crate::lang::parser::parse_node;

    fn process(src: &str, samples: usize) -> Vec<f64> {
        let n = parse_node(src).unwrap();
        let p = compile_block(Kind::Process, n.process.as_ref().unwrap(), &n.knobs, &[], "t").unwrap();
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
        let p = compile_block(Kind::Process, n.process.as_ref().unwrap(), &[], &[], "t").unwrap();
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
    fn noise_is_the_same_every_time() {
        let a = process("process {\n out = noise()\n}", 100);
        let b = process("process {\n out = noise()\n}", 100);
        assert_eq!(a, b);
        assert!(a.iter().all(|v| (-1.0..1.0).contains(v)));
        assert!(a.iter().any(|v| *v > 0.5) && a.iter().any(|v| *v < -0.5));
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
