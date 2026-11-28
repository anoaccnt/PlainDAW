//! Renders a project: every node heard, a sample at a time, in stereo.

use crate::error::Diag;
use crate::lang::compile::{knob_base, slot, Instr, Kind};
use crate::lang::vm::{self, Ctx};
use crate::node::NodeDef;
use crate::project::Project;
use crate::score::Shape;
use crate::timeline::{build, Action, Start, Timed, Timeline};

pub const DEFAULT_RATE: u32 = 48000;
/// After the music ends, sound goes on (an echo, a release) until it is silent, at most this long.
pub const DEFAULT_TAIL: f64 = 10.0;
const SILENT: f64 = 1e-5; // -100 dB
const VOICE_SILENT: f64 = 1e-4; // -80 dB: a released voice this quiet for 50 ms is done

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub start: Start,
    /// Hear one node's own sound instead of the song's output.
    pub tap: Option<String>,
    pub rate: u32,
    pub tail: f64,
}

impl Default for Request {
    fn default() -> Self {
        Request { start: Start::default(), tap: None, rate: DEFAULT_RATE, tail: DEFAULT_TAIL }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub rate: u32,
    /// Where the music ends (the pattern's length); what follows is its tail.
    pub end_frame: u64,
    pub warnings: Vec<String>,
}

impl Rendered {
    pub fn seconds(&self) -> f64 {
        self.left.len() as f64 / self.rate as f64
    }
}

struct Voice {
    ctx: Ctx,
    active: bool,
    note: u64,
    started: u64,
    gate: bool,
    quiet: u32,
}

struct Ramp {
    from: f64,
    to: f64,
    start: u64,
    frames: u64,
    shape: Shape,
}

struct NodeRun<'p> {
    def: &'p NodeDef,
    lanes: Vec<Ctx>,
    voices: Vec<Voice>,
    knobs: Vec<f64>,
    ramps: Vec<Option<Ramp>>,
    actions: &'p [Timed],
    next: usize,
    inputs: Vec<usize>,
    out: [f64; 2],
    seed: u64,
    serial: u64,
    invalid_from: Option<u64>,
}

fn name_seed(name: &str) -> u64 {
    // FNV-1a: the same name, the same noise.
    name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn shaped(shape: Shape, from: f64, to: f64, t: f64) -> f64 {
    match shape {
        Shape::Linear => from + (to - from) * t,
        Shape::Smooth => from + (to - from) * t * t * (3.0 - 2.0 * t),
        Shape::Exp if from > 0.0 && to > 0.0 => from * (to / from).powf(t),
        Shape::Exp => from + (to - from) * t,
    }
}

impl<'p> NodeRun<'p> {
    fn new(def: &'p NodeDef, actions: &'p [Timed], rate: f64) -> Self {
        let seed = name_seed(&def.name);
        let lanes = match &def.process {
            Some(p) => (0..2)
                .map(|lane| {
                    let mut ctx = Ctx::new(p, rate, seed ^ (lane as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    ctx.regs[slot::LANE as usize] = lane as f64;
                    ctx
                })
                .collect(),
            None => Vec::new(),
        };
        let voices = match &def.voice {
            Some(v) => (0..def.voices)
                .map(|_| Voice { ctx: Ctx::new(v, rate, 1), active: false, note: 0, started: 0, gate: false, quiet: 0 })
                .collect(),
            None => Vec::new(),
        };
        let knobs: Vec<f64> = def.knobs.iter().map(|k| k.default).collect();
        let mut node = NodeRun {
            def,
            lanes,
            voices,
            ramps: knobs.iter().map(|_| None).collect(),
            knobs,
            actions,
            next: 0,
            inputs: Vec::new(),
            out: [0.0; 2],
            seed,
            serial: 0,
            invalid_from: None,
        };
        if let Some(p) = &def.process {
            for lane in 0..node.lanes.len() {
                node.write_knobs_to_lane(lane);
                run_code(&p.init, &mut node.lanes[lane], def, rate);
            }
        }
        node
    }

    fn write_knobs_to_lane(&mut self, lane: usize) {
        let base = knob_base(Kind::Process) as usize;
        let regs = &mut self.lanes[lane].regs;
        regs[base..base + self.knobs.len()].copy_from_slice(&self.knobs);
    }

    fn note_on(&mut self, frame: u64, id: u64, pitch: f64, vel: f64, from: f64, rate: f64) {
        let def = self.def;
        let Some(prog) = &def.voice else { return };
        // A free voice, else the one that has sounded longest.
        let i = match self.voices.iter().position(|v| !v.active) {
            Some(i) => i,
            None => (0..self.voices.len()).min_by_key(|&i| (self.voices[i].started, i)).unwrap(),
        };
        self.serial += 1;
        let seed = self.seed ^ self.serial.wrapping_mul(0xD1B5_4A32_D192_ED03);
        let base = knob_base(Kind::Voice) as usize;
        let voice = &mut self.voices[i];
        voice.ctx.restart(prog, rate, seed);
        let r = &mut voice.ctx.regs;
        r[slot::PITCH as usize] = pitch;
        r[slot::FREQ as usize] = 440.0 * ((pitch - 69.0) / 12.0).exp2();
        r[slot::VEL as usize] = vel;
        r[slot::GATE as usize] = 1.0;
        r[slot::AGE as usize] = 0.0;
        r[slot::FROM as usize] = from;
        r[base..base + self.knobs.len()].copy_from_slice(&self.knobs);
        run_code(&prog.init, &mut voice.ctx, def, rate);
        voice.active = true;
        voice.note = id;
        voice.started = frame;
        voice.gate = true;
        voice.quiet = 0;
    }

    fn apply(&mut self, frame: u64, rate: f64) {
        while self.next < self.actions.len() && self.actions[self.next].frame <= frame {
            match self.actions[self.next].action.clone() {
                Action::NoteOn { id, pitch, vel, from } => self.note_on(frame, id, pitch, vel, from, rate),
                Action::NoteOff { id } => {
                    if let Some(v) = self.voices.iter_mut().find(|v| v.active && v.note == id) {
                        v.gate = false;
                    }
                }
                Action::Set { knob, value } => {
                    self.knobs[knob] = value;
                    self.ramps[knob] = None;
                }
                Action::Ramp { knob, from, to, frames, shape } => {
                    let from = from.unwrap_or(self.knobs[knob]);
                    self.ramps[knob] = Some(Ramp { from, to, start: frame, frames, shape });
                }
            }
            self.next += 1;
        }
        for (k, ramp) in self.ramps.iter_mut().enumerate() {
            if let Some(r) = ramp {
                let t = ((frame - r.start) as f64 / r.frames as f64).min(1.0);
                self.knobs[k] = shaped(r.shape, r.from, r.to, t);
                if t >= 1.0 {
                    *ramp = None;
                }
            }
        }
    }

    fn step(&mut self, frame: u64, input: [f64; 2], rate: f64) {
        self.apply(frame, rate);
        let def = self.def;
        let mut voices = [0.0f64; 2];
        if let Some(prog) = &def.voice {
            let base = knob_base(Kind::Voice) as usize;
            let quiet_limit = (0.05 * rate) as u32;
            for v in self.voices.iter_mut().filter(|v| v.active) {
                let r = &mut v.ctx.regs;
                r[slot::GATE as usize] = if v.gate { 1.0 } else { 0.0 };
                r[slot::AGE as usize] = (frame - v.started) as f64 / rate;
                r[slot::OUT as usize] = 0.0;
                r[slot::PAN as usize] = 0.0;
                r[slot::OUTL as usize] = 0.0;
                r[slot::OUTR as usize] = 0.0;
                r[base..base + self.knobs.len()].copy_from_slice(&self.knobs);
                run_code(&prog.code, &mut v.ctx, def, rate);
                let r = &v.ctx.regs;
                let (l, rr) = if prog.stereo {
                    (r[slot::OUTL as usize], r[slot::OUTR as usize])
                } else {
                    let out = r[slot::OUT as usize];
                    let pan = r[slot::PAN as usize].clamp(-1.0, 1.0);
                    (out * (1.0 - pan).min(1.0), out * (1.0 + pan).min(1.0))
                };
                voices[0] += l;
                voices[1] += rr;
                if v.ctx.ended {
                    v.active = false;
                } else if !v.gate {
                    if v.ctx.envs_done() {
                        v.active = false;
                    } else if l.abs() < VOICE_SILENT && rr.abs() < VOICE_SILENT {
                        v.quiet += 1;
                        if v.quiet > quiet_limit {
                            v.active = false;
                        }
                    } else {
                        v.quiet = 0;
                    }
                }
            }
        }
        let out = match &def.process {
            Some(prog) => {
                let mut out = [0.0; 2];
                for lane in 0..2 {
                    self.write_knobs_to_lane(lane);
                    let r = &mut self.lanes[lane].regs;
                    r[slot::IN as usize] = input[lane];
                    r[slot::INL as usize] = input[0];
                    r[slot::INR as usize] = input[1];
                    r[slot::VOICES as usize] = voices[lane];
                    r[slot::POUT as usize] = 0.0;
                    run_code(&prog.code, &mut self.lanes[lane], def, rate);
                    out[lane] = self.lanes[lane].regs[slot::POUT as usize];
                }
                out
            }
            None => voices,
        };
        // Numbers that are not numbers (a division by zero, a filter blown up) never go further.
        for lane in 0..2 {
            self.out[lane] = if out[lane].is_finite() {
                out[lane]
            } else {
                self.invalid_from.get_or_insert(frame);
                0.0
            };
        }
    }
}

fn run_code(code: &[Instr], ctx: &mut Ctx, def: &NodeDef, rate: f64) {
    vm::run(code, ctx, &def.take_data, rate);
}

pub fn render(project: &Project, req: &Request) -> Result<Rendered, Diag> {
    let rate = req.rate as f64;
    let timeline: Timeline = build(project, &req.start, rate)?;
    // Which nodes run, in order: one node for a single note, else what is heard at the output
    // (or at the node listened to).
    let names: Vec<String> = match (&req.start, &req.tap) {
        (Start::Note { node, .. }, _) => vec![node.clone()],
        (_, Some(tap)) => {
            if !project.nodes.contains_key(tap) {
                return Err(Diag::new(format!("there is no node `{tap}`.{}", crate::error::did_you_mean(tap, project.names()))));
            }
            project.order(Some(tap)).map_err(|c| Diag::new(format!("sound goes round in a circle: {}", c.join(" -> "))))?
        }
        _ => project.order(None).map_err(|c| Diag::new(format!("sound goes round in a circle: {}", c.join(" -> "))))?,
    };
    static NONE: [Timed; 0] = [];
    let mut runs: Vec<NodeRun> = names
        .iter()
        .map(|n| NodeRun::new(&project.nodes[n], timeline.actions.get(n).map(|a| a.as_slice()).unwrap_or(&NONE), rate))
        .collect();
    for i in 0..runs.len() {
        let inputs: Vec<usize> = project.inputs(&names[i]).iter().filter_map(|f| names.iter().position(|n| n == f)).collect();
        runs[i].inputs = inputs;
    }
    let heard: Vec<usize> = match (&req.start, &req.tap) {
        (Start::Note { .. }, _) => vec![0],
        (_, Some(tap)) => vec![names.iter().position(|n| n == tap).unwrap()],
        _ => project.inputs(crate::project::OUT).iter().filter_map(|f| names.iter().position(|n| n == f)).collect(),
    };
    let end = timeline.end_frame;
    let tail = (req.tail.max(0.0) * rate) as u64;
    let quiet_needed = (0.2 * rate) as u64;
    let mut left = Vec::with_capacity(end as usize);
    let mut right = Vec::with_capacity(end as usize);
    let mut quiet = 0u64;
    let mut frame = 0u64;
    loop {
        for i in 0..runs.len() {
            let mut input = [0.0; 2];
            for &k in &runs[i].inputs.clone() {
                input[0] += runs[k].out[0];
                input[1] += runs[k].out[1];
            }
            runs[i].step(frame, input, rate);
        }
        let (mut l, mut r) = (0.0, 0.0);
        for &h in &heard {
            l += runs[h].out[0];
            r += runs[h].out[1];
        }
        left.push(l as f32);
        right.push(r as f32);
        frame += 1;
        if frame >= end {
            quiet = if l.abs() < SILENT && r.abs() < SILENT { quiet + 1 } else { 0 };
            if quiet >= quiet_needed || frame >= end + tail {
                break;
            }
        }
    }
    // The silence that ended the tail is not kept (a little of it is, so a fade ends cleanly).
    let keep = (frame - quiet + (0.05 * rate) as u64).max(end).min(frame) as usize;
    left.truncate(keep);
    right.truncate(keep);
    let mut warnings = Vec::new();
    for r in &runs {
        let sounding = r.voices.iter().filter(|v| v.active).count();
        if sounding > 0 && frame >= end + tail {
            warnings.push(format!(
                "{sounding} voice{} of `{}` {} still sounding when the render stopped, {} s after the music: a voice ends with \
                 `end`, when its `env`s finish, or after 50 ms of silence once its note is over",
                if sounding == 1 { "" } else { "s" },
                r.def.name,
                if sounding == 1 { "was" } else { "were" },
                req.tail
            ));
        }
        if let Some(f) = r.invalid_from {
            warnings.push(format!(
                "`{}` made numbers that are not numbers (a division by zero?) from {:.3} s: they were replaced by silence",
                r.def.name,
                f as f64 / rate
            ));
        }
    }
    Ok(Rendered { left, right, rate: req.rate, end_frame: end, warnings })
}
