//! Renders a project: every node heard, in stereo, a block of samples at a time.
//!
//! A [`Song`] is a project ready to sound: it renders the next block, jumps to a beat (the knobs
//! taking the values the commands before it gave them), and says where it is. [`render`] plays
//! one from the start into a buffer; the player plays one through the sound card. Every node makes
//! a sample before any makes the next; a wire that closes a circle brings the sample before. The
//! samples are the same whatever the block size.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::error::{did_you_mean, Diag};
use crate::lang::compile::{expr_base, knob_base, side_base, slot, Channel, Kind, Program};
use crate::lang::vm::{self, Ctx};
use crate::node::NodeDef;
use crate::project::{Project, OUT};
use crate::score::Shape;
use crate::timeline::{build, Action, Start, TempoMap, Timed};

pub const DEFAULT_RATE: u32 = 48000;
/// After the music ends, sound goes on (an echo, a release) until it is silent, at most this long.
pub const DEFAULT_TAIL: f64 = 10.0;
/// The most samples one block renders.
pub const BLOCK: usize = 64;
const SILENT: f64 = 1e-5; // -100 dB
const VOICE_SILENT: f64 = 1e-4; // -80 dB: a released voice this quiet for 50 ms is done

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub start: Start,
    /// Hear one node's own sound instead of the song's output.
    pub tap: Option<String>,
    pub rate: u32,
    pub tail: f64,
    /// Interpret every node's code, not the code compiled to native code (the same sound, slower:
    /// for comparing the two).
    pub interpret: bool,
}

impl Default for Request {
    fn default() -> Self {
        Request { start: Start::default(), tap: None, rate: DEFAULT_RATE, tail: DEFAULT_TAIL, interpret: false }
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
    /// Beats and seconds, for saying where something is (120 bpm throughout for a sound that came
    /// from a file).
    pub tempo: TempoMap,
}

impl Rendered {
    pub fn seconds(&self) -> f64 {
        self.left.len() as f64 / self.rate as f64
    }

    /// A sound with no song behind it (read from a file, or made by a test).
    pub fn sound(left: Vec<f32>, right: Vec<f32>, rate: u32) -> Self {
        let end = left.len() as u64;
        Rendered { left, right, rate, end_frame: end, warnings: Vec::new(), tempo: TempoMap::new(&[]) }
    }

    pub fn beat_at(&self, frame: usize) -> f64 {
        self.tempo.beat(frame as f64 / self.rate as f64)
    }

    pub fn frame_at(&self, beat: f64) -> usize {
        (self.tempo.seconds(beat.max(0.0)) * self.rate as f64).round() as usize
    }
}

/// A note's own values: its bend in semitones, then the node's `expression`s; with their ramps.
#[derive(Clone)]
struct NoteValues {
    values: Vec<f64>,
    ramps: Vec<Option<Ramp>>,
}

impl NoteValues {
    fn new(starts: &[f64]) -> Self {
        NoteValues { values: starts.to_vec(), ramps: vec![None; starts.len()] }
    }

    /// A command to the note, at `frame`: at once when `frames` is 0, else a ramp from `from` (or
    /// from where the value is).
    fn command(&mut self, index: usize, from: Option<f64>, to: f64, frames: u64, shape: Shape, frame: u64) {
        if frames == 0 {
            self.values[index] = to;
            self.ramps[index] = None;
        } else {
            let from = from.unwrap_or(match self.ramps[index] {
                Some(r) => r.at(frame).0,
                None => self.values[index],
            });
            self.ramps[index] = Some(Ramp { from, to, start: frame, frames, shape });
        }
    }

    /// The ramps moved on to `frame`: whether any value moved.
    fn advance(&mut self, frame: u64) -> bool {
        let mut moved = false;
        for (value, ramp) in self.values.iter_mut().zip(self.ramps.iter_mut()) {
            if let Some(r) = *ramp {
                let (v, done) = r.at(frame);
                *value = v;
                if done {
                    *ramp = None;
                }
                moved = true;
            }
        }
        moved
    }

    /// Into a voice's registers: its pitch and frequency (the note's own, bent), its expressions.
    fn write(&self, regs: &mut [f64], pitch: f64, knobs: usize) {
        let p = pitch + self.values[0];
        regs[slot::PITCH as usize] = p;
        regs[slot::FREQ as usize] = 440.0 * ((p - 69.0) / 12.0).exp2();
        let base = expr_base(knobs) as usize;
        regs[base..base + self.values.len() - 1].copy_from_slice(&self.values[1..]);
    }
}

/// A note the node holds, from its start to its end: what its sound code reads (`note_…`).
struct Held {
    id: u64,
    pitch: f64,
    vel: f64,
    from: f64,
    started: u64,
    values: NoteValues,
}

/// A note a jump landed in the middle of, to start at the next sample.
struct Chased {
    id: u64,
    pitch: f64,
    vel: f64,
    from: f64,
    values: NoteValues,
}

struct Voice {
    ctx: Ctx,
    active: bool,
    note: u64,
    /// Its note's own pitch, and its own values.
    pitch: f64,
    values: NoteValues,
    /// When it started, on the song's own clock (which goes on through jumps).
    started: u64,
    /// When its note began: when it started, or when a note took it over (`legato`).
    since: u64,
    /// When its note was let go (a note starting right then still takes it over, with `legato`).
    released: Option<u64>,
    gate: bool,
    quiet: u32,
}

#[derive(Clone, Copy)]
struct Ramp {
    from: f64,
    to: f64,
    start: u64,
    frames: u64,
    shape: Shape,
}

impl Ramp {
    fn at(&self, frame: u64) -> (f64, bool) {
        let t = (frame.saturating_sub(self.start) as f64 / self.frames as f64).min(1.0);
        (shaped(self.shape, self.from, self.to, t), t >= 1.0)
    }
}

struct NodeRun {
    def: Arc<NodeDef>,
    lanes: Vec<Ctx>,
    voices: Vec<Voice>,
    knobs: Vec<f64>,
    /// What each knob starts at: as its code says, or as the window turned it since.
    starts: Vec<f64>,
    /// Notes played live (the computer's keys), to start (pitch, velocity) or end at the next
    /// sample.
    live: Vec<(u64, Option<(f64, f64)>)>,
    ramps: Vec<Option<Ramp>>,
    actions: Vec<Timed>,
    next: usize,
    inputs: Vec<usize>,
    /// For each side input, in the order the node declares them: the nodes that feed it.
    sides: Vec<Vec<usize>>,
    /// The pitch of the last note it was given (a voice's `prev`).
    last_pitch: Option<f64>,
    seed: u64,
    serial: u64,
    invalid_from: Option<u64>,
    /// Where a loop first did not end (and was stopped).
    runaway_from: Option<u64>,
    /// Its code run compiled to native code (else interpreted: the reference, for comparing).
    native: bool,
    /// Notes to start at the next sample: those a jump landed in the middle of.
    chased: Vec<Chased>,
    /// The recordings sent into its input now (`feed`).
    feeding: Vec<Feeding>,
    /// The notes it holds now, oldest first.
    held: Vec<Held>,
    /// What a note's own values start at: no bend, then the `expression`s' starting values.
    value_starts: Vec<f64>,
    /// What the code reads of each knob: its value, or, for one whose value is in beats, that
    /// many beats in seconds (held inside the knob's range).
    heard: Vec<f64>,
    /// For a knob whose value is in beats: how long a beat lasts now, in seconds.
    beat: Vec<Option<f64>>,
    /// Where a knob given in beats first came past an end of its range: the knob, and when.
    past_end: Option<(usize, u64, f64)>,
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

/// A program's `init` or its code, native unless `native` is off (the interpreter, for comparing).
fn run_code(prog: &Program, init: bool, native: bool, ctx: &mut Ctx, def: &NodeDef, rate: f64) {
    vm::exec(prog, init, native, ctx, &def.sound_data, rate);
}

impl NodeRun {
    fn new(def: Arc<NodeDef>, actions: Vec<Timed>, rate: f64) -> Self {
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
                .map(|_| Voice {
                    ctx: Ctx::new(v, rate, 1),
                    active: false,
                    note: 0,
                    pitch: 0.0,
                    values: NoteValues::new(&[0.0]),
                    started: 0,
                    since: 0,
                    released: None,
                    gate: false,
                    quiet: 0,
                })
                .collect(),
            None => Vec::new(),
        };
        let knobs: Vec<f64> = def.knobs.iter().map(|k| k.default).collect();
        let mut node = NodeRun {
            ramps: vec![None; knobs.len()],
            heard: knobs.clone(),
            beat: vec![None; knobs.len()],
            past_end: None,
            starts: knobs.clone(),
            live: Vec::new(),
            knobs,
            lanes,
            voices,
            actions,
            next: 0,
            inputs: Vec::new(),
            sides: Vec::new(),
            last_pitch: None,
            seed,
            serial: 0,
            invalid_from: None,
            runaway_from: None,
            native: true,
            chased: Vec::new(),
            feeding: Vec::new(),
            held: Vec::new(),
            value_starts: std::iter::once(0.0).chain(def.exprs.iter().map(|e| e.default)).collect(),
            def,
        };
        let def = node.def.clone();
        if let Some(p) = &def.process {
            for lane in 0..node.lanes.len() {
                node.write_knobs_to_lane(lane);
                run_code(p, true, node.native, &mut node.lanes[lane], &def, rate);
            }
        }
        node
    }

    fn write_knobs_to_lane(&mut self, lane: usize) {
        let base = knob_base(Kind::Process) as usize;
        let regs = &mut self.lanes[lane].regs;
        regs[base..base + self.heard.len()].copy_from_slice(&self.heard);
    }

    /// What the code hears of the knobs, worked out again (at `frame`).
    fn hear(&mut self, frame: u64) {
        for k in 0..self.knobs.len() {
            self.heard[k] = match self.beat[k] {
                None => self.knobs[k],
                Some(beat) => {
                    let (v, knob) = (self.knobs[k] * beat, &self.def.knobs[k]);
                    if !(knob.min..=knob.max).contains(&v) && self.past_end.is_none() {
                        self.past_end = Some((k, frame, v));
                    }
                    v.clamp(knob.min, knob.max)
                }
            };
        }
    }

    /// A command gives knob `k` a value in beats (`beat`, how long a beat lasts then) or not: what
    /// it holds (and a ramp under way) is turned into the new unit, so it goes on from what it was.
    fn unit(&mut self, k: usize, beat: Option<f64>) {
        if self.beat[k] != beat {
            let r = self.beat[k].unwrap_or(1.0) / beat.unwrap_or(1.0);
            self.knobs[k] *= r;
            if let Some(ramp) = &mut self.ramps[k] {
                ramp.from *= r;
                ramp.to *= r;
            }
            self.beat[k] = beat;
        }
    }

    /// The tempo changed: the knobs in beats keep their beats, so their seconds change.
    fn retempo(&mut self, beat: f64) {
        self.beat.iter_mut().flatten().for_each(|b| *b = beat);
    }

    /// Ready to go on from `frame`: knobs as the commands before it left them (a ramp under way
    /// goes on), the notes held until now let go, the notes that would be sounding at `frame`
    /// started there (with `from` how far into them it is), the next command the first at
    /// `frame` or after.
    fn chase(&mut self, frame: u64, rate: f64) {
        self.chased.clear();
        self.feeding.clear();
        self.held.clear();
        for k in 0..self.knobs.len() {
            self.knobs[k] = self.starts[k];
            self.ramps[k] = None;
            self.beat[k] = None;
        }
        let mut next = 0;
        self.last_pitch = None;
        while next < self.actions.len() && self.actions[next].frame < frame {
            let at = self.actions[next].frame;
            match self.actions[next].action {
                Action::Set { knob, value, beat } => {
                    self.unit(knob, beat);
                    self.knobs[knob] = value;
                    self.ramps[knob] = None;
                    self.hear(at);
                }
                Action::Tempo { beat } => {
                    self.retempo(beat);
                    self.hear(at);
                }
                Action::Ramp { knob, from, to, frames, shape, beat } => {
                    self.unit(knob, beat);
                    let from = from.unwrap_or_else(|| match self.ramps[knob] {
                        Some(r) => r.at(at).0,
                        None => self.knobs[knob],
                    });
                    self.ramps[knob] = Some(Ramp { from, to, start: at, frames, shape });
                    self.hear(at);
                }
                Action::NoteOn { id, pitch, vel, from } => {
                    let into = (frame - at) as f64 / rate;
                    let values = NoteValues::new(&self.value_starts);
                    self.chased.push(Chased { id, pitch, vel, from: from + into, values });
                    self.last_pitch = Some(pitch);
                }
                Action::NoteOff { id } => self.chased.retain(|c| c.id != id),
                // (one under way goes on where it would be: its place is the time since it began)
                Action::Feed { ref sound, from, until, vel } => {
                    self.feeding.push(Feeding { sound: sound.clone(), start: at, from, until, vel });
                }
                Action::NoteValue { id, index, from, to, frames, shape } => {
                    if let Some(c) = self.chased.iter_mut().find(|c| c.id == id) {
                        c.values.command(index, from, to, frames, shape, at);
                    }
                }
            }
            next += 1;
        }
        // (a note that ends right where it lands is over, not to be started again)
        for a in self.actions[next..].iter().take_while(|a| a.frame == frame) {
            if let Action::NoteOff { id } = a.action {
                self.chased.retain(|c| c.id != id);
            }
        }
        for c in &mut self.chased {
            c.values.advance(frame);
        }
        self.feeding.retain(|f| f.goes_on(frame, rate));
        for k in 0..self.knobs.len() {
            if let Some(r) = self.ramps[k] {
                let (value, done) = r.at(frame);
                self.knobs[k] = value;
                if done {
                    self.ramps[k] = None;
                }
            }
        }
        self.hear(frame);
        self.next = next;
        for v in self.voices.iter_mut() {
            v.gate = false;
        }
    }

    /// A note starts (or, with `legato`, takes the held one's voice over): the voice it went to.
    fn note_on(&mut self, now: u64, id: u64, pitch: f64, vel: f64, from: f64, rate: f64) -> Option<usize> {
        let def = self.def.clone();
        let prog = def.voice.as_ref()?;
        let knobs = self.knobs.len();
        let prev = self.last_pitch.unwrap_or(pitch);
        self.last_pitch = Some(pitch);
        // Legato: a note that comes while one is held (or just as it ends) takes its voice over, its
        // state going on.
        if def.legato {
            if let Some(i) = self.voices.iter().position(|v| v.active && (v.gate || v.released == Some(now))) {
                let voice = &mut self.voices[i];
                voice.pitch = pitch;
                voice.values = NoteValues::new(&self.value_starts);
                let r = &mut voice.ctx.regs;
                r[slot::PREV as usize] = r[slot::PITCH as usize];
                voice.values.write(r, pitch, knobs);
                r[slot::VEL as usize] = vel;
                r[slot::LEGATO as usize] = 1.0;
                r[slot::SINCE as usize] = 0.0;
                voice.note = id;
                voice.since = now;
                voice.gate = true;
                voice.released = None;
                voice.quiet = 0;
                return Some(i);
            }
        }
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
        voice.pitch = pitch;
        voice.values = NoteValues::new(&self.value_starts);
        let r = &mut voice.ctx.regs;
        voice.values.write(r, pitch, knobs);
        r[slot::VEL as usize] = vel;
        r[slot::GATE as usize] = 1.0;
        r[slot::AGE as usize] = 0.0;
        r[slot::FROM as usize] = from;
        r[slot::PREV as usize] = prev;
        r[slot::SINCE as usize] = 0.0;
        r[slot::LEGATO as usize] = 0.0;
        r[base..base + self.heard.len()].copy_from_slice(&self.heard);
        run_code(prog, true, self.native, &mut voice.ctx, &def, rate);
        voice.active = true;
        voice.note = id;
        voice.started = now;
        voice.since = now;
        voice.released = None;
        voice.gate = true;
        voice.quiet = 0;
        Some(i)
    }

    fn apply(&mut self, frame: u64, now: u64, rate: f64) {
        for (id, note) in std::mem::take(&mut self.live) {
            match note {
                Some((pitch, vel)) => {
                    let values = NoteValues::new(&self.value_starts);
                    self.held.push(Held { id, pitch, vel, from: 0.0, started: now, values });
                    self.note_on(now, id, pitch, vel, 0.0, rate);
                }
                None => {
                    self.held.retain(|h| h.id != id);
                    if let Some(v) = self.voices.iter_mut().find(|v| v.active && v.note == id) {
                        v.gate = false;
                        v.released = Some(now);
                    }
                }
            }
        }
        if !self.chased.is_empty() {
            let knobs = self.knobs.len();
            for c in std::mem::take(&mut self.chased) {
                if self.def.plays_notes() {
                    let values = c.values.clone();
                    self.held.push(Held { id: c.id, pitch: c.pitch, vel: c.vel, from: c.from, started: now, values });
                }
                if let Some(i) = self.note_on(now, c.id, c.pitch, c.vel, c.from, rate) {
                    let v = &mut self.voices[i];
                    v.values = c.values;
                    v.values.write(&mut v.ctx.regs, v.pitch, knobs);
                }
            }
        }
        while self.next < self.actions.len() && self.actions[self.next].frame <= frame {
            match self.actions[self.next].action {
                Action::NoteOn { id, pitch, vel, from } => {
                    let values = NoteValues::new(&self.value_starts);
                    self.held.push(Held { id, pitch, vel, from, started: now, values });
                    self.note_on(now, id, pitch, vel, from, rate);
                }
                Action::NoteValue { id, index, from, to, frames, shape } => {
                    if let Some(h) = self.held.iter_mut().find(|h| h.id == id) {
                        h.values.command(index, from, to, frames, shape, frame);
                    }
                    let knobs = self.knobs.len();
                    if let Some(v) = self.voices.iter_mut().find(|v| v.active && v.note == id) {
                        v.values.command(index, from, to, frames, shape, frame);
                        v.values.advance(frame);
                        v.values.write(&mut v.ctx.regs, v.pitch, knobs);
                    }
                }
                Action::NoteOff { id } => {
                    self.held.retain(|h| h.id != id);
                    if let Some(v) = self.voices.iter_mut().find(|v| v.active && v.note == id) {
                        v.gate = false;
                        v.released = Some(now);
                    }
                }
                Action::Set { knob, value, beat } => {
                    self.unit(knob, beat);
                    self.knobs[knob] = value;
                    self.ramps[knob] = None;
                    self.hear(frame);
                }
                Action::Tempo { beat } => {
                    self.retempo(beat);
                    self.hear(frame);
                }
                Action::Ramp { knob, from, to, frames, shape, beat } => {
                    self.unit(knob, beat);
                    let from = from.unwrap_or(self.knobs[knob]);
                    self.ramps[knob] = Some(Ramp { from, to, start: frame, frames, shape });
                    self.hear(frame);
                }
                Action::Feed { ref sound, from, until, vel } => {
                    self.feeding.push(Feeding { sound: sound.clone(), start: frame, from, until, vel });
                }
            }
            self.next += 1;
        }
        for k in 0..self.knobs.len() {
            if let Some(r) = self.ramps[k] {
                let (value, done) = r.at(frame);
                self.knobs[k] = value;
                if done {
                    self.ramps[k] = None;
                }
            }
        }
        self.hear(frame);
    }

    /// One sample at timeline `frame` (on the song's clock `now`), from `input` (and its side
    /// inputs, each `[left, right]`).
    fn sample(&mut self, frame: u64, now: u64, mut input: [f64; 2], sides: &[[f64; 2]], rate: f64) -> [f64; 2] {
        let def = self.def.clone();
        let quiet_limit = (0.05 * rate) as u32;
        self.apply(frame, now, rate);
        if !self.feeding.is_empty() {
            for f in &self.feeding {
                let t = f.from + (frame - f.start) as f64 / rate;
                input[0] += f.sound.read(Channel::Left, t) * f.vel;
                input[1] += f.sound.read(Channel::Right, t) * f.vel;
            }
            self.feeding.retain(|f| f.goes_on(frame + 1, rate));
        }
        let mut voices = [0.0f64; 2];
        if let Some(prog) = &def.voice {
            let base = knob_base(Kind::Voice) as usize;
            let knobs = self.knobs.len();
            for v in self.voices.iter_mut().filter(|v| v.active) {
                if v.values.advance(frame) {
                    v.values.write(&mut v.ctx.regs, v.pitch, knobs);
                }
                let r = &mut v.ctx.regs;
                r[slot::GATE as usize] = if v.gate { 1.0 } else { 0.0 };
                r[slot::AGE as usize] = (now - v.started) as f64 / rate;
                r[slot::SINCE as usize] = (now - v.since) as f64 / rate;
                r[slot::OUT as usize] = 0.0;
                r[slot::PAN as usize] = 0.0;
                r[slot::OUTL as usize] = 0.0;
                r[slot::OUTR as usize] = 0.0;
                r[base..base + self.heard.len()].copy_from_slice(&self.heard);
                run_code(prog, false, self.native, &mut v.ctx, &def, rate);
                if v.ctx.runaway {
                    self.runaway_from.get_or_insert(frame);
                    v.active = false;
                }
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
        let base = side_base(def.knobs.len()) as usize;
        // The notes held, as the sound code reads them (`note_…`).
        if def.process.is_some() && def.plays_notes() {
            let lanes = if def.process.as_ref().is_some_and(|p| p.stereo) { 1 } else { self.lanes.len() };
            for h in self.held.iter_mut() {
                h.values.advance(frame);
            }
            for lane in &mut self.lanes[..lanes] {
                lane.notes.resize_with(self.held.len(), Default::default);
                for (n, h) in lane.notes.iter_mut().zip(&self.held) {
                    n.id = h.id as f64;
                    n.pitch = h.pitch + h.values.values[0];
                    n.vel = h.vel;
                    n.age = (now - h.started) as f64 / rate;
                    n.from = h.from;
                    n.values.clone_from(&h.values.values);
                }
            }
        }
        let sample = match &def.process {
            // Sound code that sets `outl`/`outr`: once a sample, for both sides.
            Some(prog) if prog.stereo => {
                self.write_knobs_to_lane(0);
                let r = &mut self.lanes[0].regs;
                r[slot::INL as usize] = input[0];
                r[slot::INR as usize] = input[1];
                r[slot::VOICESL as usize] = voices[0];
                r[slot::VOICESR as usize] = voices[1];
                r[slot::POUTL as usize] = 0.0;
                r[slot::POUTR as usize] = 0.0;
                for (k, side) in sides.iter().enumerate() {
                    r[base + 3 * k + 1] = side[0];
                    r[base + 3 * k + 2] = side[1];
                }
                run_code(prog, false, self.native, &mut self.lanes[0], &def, rate);
                if self.lanes[0].runaway {
                    self.runaway_from.get_or_insert(frame);
                }
                let r = &self.lanes[0].regs;
                [r[slot::POUTL as usize], r[slot::POUTR as usize]]
            }
            Some(prog) => {
                let mut s = [0.0; 2];
                for (lane, out) in s.iter_mut().enumerate() {
                    self.write_knobs_to_lane(lane);
                    let r = &mut self.lanes[lane].regs;
                    r[slot::IN as usize] = input[lane];
                    r[slot::INL as usize] = input[0];
                    r[slot::INR as usize] = input[1];
                    r[slot::VOICES as usize] = voices[lane];
                    r[slot::VOICESL as usize] = voices[0];
                    r[slot::VOICESR as usize] = voices[1];
                    r[slot::POUT as usize] = 0.0;
                    for (k, side) in sides.iter().enumerate() {
                        r[base + 3 * k] = side[lane];
                        r[base + 3 * k + 1] = side[0];
                        r[base + 3 * k + 2] = side[1];
                    }
                    run_code(prog, false, self.native, &mut self.lanes[lane], &def, rate);
                    if self.lanes[lane].runaway {
                        self.runaway_from.get_or_insert(frame);
                    }
                    *out = self.lanes[lane].regs[slot::POUT as usize];
                }
                s
            }
            None => voices,
        };
        // Numbers that are not numbers (a division by zero, a filter blown up) never go further.
        let mut out = [0.0; 2];
        for lane in 0..2 {
            out[lane] = if sample[lane].is_finite() {
                sample[lane]
            } else {
                self.invalid_from.get_or_insert(frame);
                0.0
            };
        }
        out
    }

    fn sounding(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }
}

/// A project ready to sound, from some beat on.
/// A recording going into a node's input (`feed`): where it began on the timeline, from how far
/// into it, until when, how loud.
#[derive(Debug, Clone)]
struct Feeding {
    sound: Arc<vm::Sound>,
    start: u64,
    from: f64,
    until: Option<u64>,
    vel: f64,
}

impl Feeding {
    /// Whether it still sounds at `frame` (before its end, and before `until`).
    fn goes_on(&self, frame: u64, rate: f64) -> bool {
        frame >= self.start && self.until.is_none_or(|u| frame < u) && self.from + (frame - self.start) as f64 / rate < self.sound.seconds()
    }
}

pub struct Song {
    rate: f64,
    runs: Vec<NodeRun>,
    heard: Vec<usize>,
    outs: Vec<[Vec<f64>; 2]>,
    /// Each node's last sample of the block before: what a wire closing a circle brings at the
    /// first sample of a block.
    last: Vec<[f64; 2]>,
    /// The side inputs of the node being rendered, summed.
    side_in: Vec<[f64; 2]>,
    /// Where it is on the timeline, in samples.
    pos: u64,
    /// Samples it has rendered: its own clock, which goes on through jumps.
    clock: u64,
    end: u64,
    end_beat: f64,
    tempo: TempoMap,
    /// Time spent rendering each node.
    cpu: Vec<Duration>,
    /// Every sample timed (to measure), or one in 16 (playing).
    time_all: bool,
    /// Sound from outside (the sound card's input, played live) for the next block: into which
    /// node, and its two sides. Renders are never fed.
    fed: Option<(usize, usize)>,
    fed_sides: Box<[[f64; BLOCK]; 2]>,
}

impl Song {
    pub fn new(project: &Project, start: &Start, tap: Option<&str>, rate: u32) -> Result<Song, Diag> {
        let rate_f = rate as f64;
        let mut timeline = build(project, start, rate_f)?;
        // Which nodes run, in order: one node for a single note, else what is heard at the output
        // (or at the node listened to).
        let names: Vec<String> = match (start, tap) {
            (Start::Note { node, .. }, _) => vec![node.clone()],
            (_, Some(tap)) => {
                if !project.nodes.contains_key(tap) {
                    return Err(Diag::new(format!("there is no node `{tap}`.{}", did_you_mean(tap, project.names()))));
                }
                project.order(Some(tap))
            }
            _ => project.order(None),
        };
        let mut runs: Vec<NodeRun> =
            names.iter().map(|n| NodeRun::new(project.nodes[n].clone(), timeline.actions.remove(n).unwrap_or_default(), rate_f)).collect();
        let at = |list: Vec<String>| -> Vec<usize> { list.iter().filter_map(|f| names.iter().position(|n| n == f)).collect() };
        for (i, run) in runs.iter_mut().enumerate() {
            run.inputs = at(project.inputs(&names[i]));
            run.sides = run.def.sides.iter().map(|side| at(project.side_inputs(&names[i], side))).collect();
        }
        let most_sides = runs.iter().map(|r| r.sides.len()).max().unwrap_or(0);
        let heard: Vec<usize> = match (start, tap) {
            (Start::Note { .. }, _) => vec![0],
            (_, Some(tap)) => vec![names.iter().position(|n| n == tap).unwrap()],
            _ => project.inputs(OUT).iter().filter_map(|f| names.iter().position(|n| n == f)).collect(),
        };
        let n = runs.len();
        Ok(Song {
            rate: rate_f,
            runs,
            heard,
            outs: (0..n).map(|_| [vec![0.0; BLOCK], vec![0.0; BLOCK]]).collect(),
            last: vec![[0.0; 2]; n],
            side_in: vec![[0.0; 2]; most_sides],
            pos: 0,
            clock: 0,
            end: timeline.end_frame,
            end_beat: timeline.end_beat,
            tempo: timeline.tempo,
            cpu: vec![Duration::ZERO; n],
            time_all: false,
            fed: None,
            fed_sides: Box::new([[0.0; BLOCK]; 2]),
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// Where the music ends (its pattern's length), in samples.
    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn end_beat(&self) -> f64 {
        self.end_beat
    }

    pub fn position(&self) -> u64 {
        self.pos
    }

    pub fn frame_at(&self, beat: f64) -> u64 {
        (self.tempo.seconds(beat.max(0.0)) * self.rate).round() as u64
    }

    pub fn beat_at(&self, frame: u64) -> f64 {
        self.tempo.beat(frame as f64 / self.rate)
    }

    /// A knob turned (in the window): it starts at `value` from now on, and has it now (until a
    /// command moves it). False when there is no such node or knob.
    pub fn turn(&mut self, node: &str, knob: &str, value: f64) -> bool {
        let pos = self.pos;
        let Some(run) = self.runs.iter_mut().find(|r| r.def.name == node) else { return false };
        let Some(k) = run.def.knob(knob) else { return false };
        let value = value.clamp(run.def.knobs[k].min, run.def.knobs[k].max);
        run.starts[k] = value;
        run.knobs[k] = value;
        run.ramps[k] = None;
        run.beat[k] = None;
        run.hear(pos);
        true
    }

    /// A note played live, on `node` (one that plays notes): started (pitch, velocity) or, with
    /// none, ended, at the next sample. `id` is the caller's, apart from the commands' notes.
    pub fn live(&mut self, node: &str, id: u64, note: Option<(f64, f64)>) -> bool {
        let Some(run) = self.runs.iter_mut().find(|r| r.def.name == node && r.def.plays_notes()) else { return false };
        run.live.push((id, note));
        true
    }

    /// Sound from outside (the sound card's input, played live) into `node`, one that takes sound,
    /// added to what the graph brings it over the next block (at most a block of it).
    pub fn feed(&mut self, node: &str, left: &[f32], right: &[f32]) -> bool {
        let Some(i) = self.runs.iter().position(|r| r.def.name == node && r.def.takes_audio()) else { return false };
        let n = left.len().min(right.len()).min(BLOCK);
        for j in 0..n {
            self.fed_sides[0][j] = left[j] as f64;
            self.fed_sides[1][j] = right[j] as f64;
        }
        self.fed = Some((i, n));
        true
    }

    /// The song with none of its commands, going on for ever: only what is played live sounds
    /// (through the whole graph).
    pub fn live_only(mut self) -> Song {
        for r in &mut self.runs {
            r.actions.clear();
            r.next = 0;
        }
        self.end = u64::MAX / 4;
        self
    }

    /// A node's knobs as its code hears them now (in their range).
    pub fn knob_values(&self, node: &str) -> Option<Vec<f64>> {
        self.runs.iter().find(|r| r.def.name == node).map(|r| r.heard.clone())
    }

    /// Every node's code interpreted from now on (the reference), not run compiled.
    pub fn interpret(&mut self) {
        for r in &mut self.runs {
            r.native = false;
        }
    }

    /// Go on from another place: what sounds goes on sounding (let go), knobs are chased.
    pub fn seek(&mut self, frame: u64) {
        for run in &mut self.runs {
            run.chase(frame, self.rate);
        }
        self.pos = frame;
    }

    /// The next `left.len()` samples (at most [`BLOCK`]). Every node makes a sample before any
    /// makes the next: a node hears what those before it in the order made at this sample, and
    /// what those after it made at the sample before (a wire closing a circle). So the sound is
    /// the same, to the bit, whatever the size of the blocks.
    pub fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len()).min(BLOCK);
        let rate = self.rate;
        for j in 0..n {
            for i in 0..self.runs.len() {
                // What node `k` made: at this sample if it comes before node `i`, else at the one before.
                let (outs, last) = (&self.outs, &self.last);
                let heard = |k: usize| -> [f64; 2] {
                    if k < i {
                        [outs[k][0][j], outs[k][1][j]]
                    } else if j > 0 {
                        [outs[k][0][j - 1], outs[k][1][j - 1]]
                    } else {
                        last[k]
                    }
                };
                let mut input = [0.0; 2];
                for &k in &self.runs[i].inputs {
                    let v = heard(k);
                    input[0] += v[0];
                    input[1] += v[1];
                }
                if let Some((to, len)) = self.fed {
                    if to == i && j < len {
                        input[0] += self.fed_sides[0][j];
                        input[1] += self.fed_sides[1][j];
                    }
                }
                let sides = self.runs[i].sides.len();
                for s in 0..sides {
                    let mut sum = [0.0; 2];
                    for &k in &self.runs[i].sides[s] {
                        let v = heard(k);
                        sum[0] += v[0];
                        sum[1] += v[1];
                    }
                    self.side_in[s] = sum;
                }
                // To measure, every sample is timed. Playing, one in 16 is (timing every one would
                // cost more than some nodes), at a place in each 16 picked at random, so work done
                // every so many samples is timed as often as the rest.
                let now = self.clock + j as u64;
                let timed = self.time_all || (now & 15) == spread(now >> 4) & 15;
                let started = timed.then(Instant::now);
                let s = self.runs[i].sample(self.pos + j as u64, now, input, &self.side_in[..sides], rate);
                if let Some(t) = started {
                    self.cpu[i] += if self.time_all { t.elapsed() } else { t.elapsed() * 16 };
                }
                self.outs[i][0][j] = s[0];
                self.outs[i][1][j] = s[1];
            }
        }
        for (i, last) in self.last.iter_mut().enumerate() {
            *last = [self.outs[i][0][n - 1], self.outs[i][1][n - 1]];
        }
        for j in 0..n {
            let (mut l, mut r) = (0.0, 0.0);
            for &h in &self.heard {
                l += self.outs[h][0][j];
                r += self.outs[h][1][j];
            }
            left[j] = l as f32;
            right[j] = r as f32;
        }
        self.fed = None;
        self.pos += n as u64;
        self.clock += n as u64;
    }

    /// How many voices are sounding.
    pub fn sounding(&self) -> usize {
        self.runs.iter().map(|r| r.sounding()).sum()
    }

    /// Each node's share of the rendering time so far, the largest first.
    pub fn cpu_shares(&self) -> Vec<(String, f64)> {
        let total: f64 = self.cpu.iter().map(|d| d.as_secs_f64()).sum();
        let mut shares: Vec<(String, f64)> = self
            .runs
            .iter()
            .zip(&self.cpu)
            .map(|(r, d)| (r.def.name.clone(), if total > 0.0 { d.as_secs_f64() / total } else { 0.0 }))
            .collect();
        shares.sort_by(|a, b| b.1.total_cmp(&a.1));
        shares
    }

    /// What went wrong while it played: invalid numbers, and the voices still sounding when a
    /// render stopped `stopped_early` seconds after the music.
    pub fn warnings(&self, stopped_early: Option<f64>) -> Vec<String> {
        let mut warnings = Vec::new();
        for r in &self.runs {
            if let (Some(tail), n @ 1..) = (stopped_early, r.sounding()) {
                warnings.push(format!(
                    "{n} voice{} of `{}` {} still sounding when the render stopped, {tail} s after the music: a voice ends with \
                     `end`, when its `env`s finish, or after 50 ms of silence once its note is over",
                    if n == 1 { "" } else { "s" },
                    r.def.name,
                    if n == 1 { "was" } else { "were" },
                ));
            }
            if let Some(f) = r.runaway_from {
                warnings.push(format!(
                    "`{}` ran a loop that did not end (more than {} passes in one sample) at {:.3} s: it was stopped there, and that code ran no more (a voice ended; the sound code went silent)",
                    r.def.name,
                    crate::lang::vm::MOST_LOOP_PASSES,
                    f as f64 / self.rate
                ));
            }
            if let Some((k, f, v)) = r.past_end {
                let knob = &r.def.knobs[k];
                warnings.push(format!(
                    "`{}.{}`, given in beats, came to {v} s at {:.3} s: past its range ({} .. {}), it was held at the end",
                    r.def.name,
                    knob.name,
                    f as f64 / self.rate,
                    knob.min,
                    knob.max
                ));
            }
            if let Some(f) = r.invalid_from {
                warnings.push(format!(
                    "`{}` made numbers that are not numbers (a division by zero?) from {:.3} s: they were replaced by silence",
                    r.def.name,
                    f as f64 / self.rate
                ));
            }
        }
        warnings
    }
}

/// A number that looks random, the same for the same `x` (SplitMix64's mixing).
fn spread(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Plays a project from its start into a buffer, until the music and its tail are over.
pub fn render(project: &Project, req: &Request) -> Result<Rendered, Diag> {
    rendered(project, req, false).map(|(r, _)| r)
}

/// What rendering took, as a share of the time the sound lasts: in all, and for each node (the
/// largest first). Below 1 it can play live; the lower, the more room for the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Cost {
    pub total: f64,
    pub nodes: Vec<(String, f64)>,
}

/// Renders, and says what each node cost, every sample timed.
pub fn render_with_cost(project: &Project, req: &Request) -> Result<(Rendered, Cost), Diag> {
    rendered(project, req, true)
}

fn rendered(project: &Project, req: &Request, time_all: bool) -> Result<(Rendered, Cost), Diag> {
    let started = Instant::now();
    let mut song = Song::new(project, &req.start, req.tap.as_deref(), req.rate)?;
    song.time_all = time_all;
    if req.interpret {
        song.interpret();
    }
    let rate = req.rate as f64;
    let end = song.end();
    let tail = (req.tail.max(0.0) * rate) as u64;
    let quiet_needed = (0.2 * rate) as u64;
    let (mut left, mut right) = (Vec::with_capacity(end as usize), Vec::with_capacity(end as usize));
    let (mut bl, mut br) = ([0f32; BLOCK], [0f32; BLOCK]);
    let mut quiet = 0u64;
    let mut frame = 0u64;
    'blocks: loop {
        song.render_block(&mut bl, &mut br);
        for j in 0..BLOCK {
            left.push(bl[j]);
            right.push(br[j]);
            frame += 1;
            if frame >= end {
                quiet = if (bl[j] as f64).abs() < SILENT && (br[j] as f64).abs() < SILENT { quiet + 1 } else { 0 };
                if quiet >= quiet_needed || frame >= end + tail {
                    break 'blocks;
                }
            }
        }
    }
    // The silence that ended the tail is not kept (a little of it is, so a fade ends cleanly).
    let keep = (frame - quiet + (0.05 * rate) as u64).max(end).min(frame) as usize;
    left.truncate(keep);
    right.truncate(keep);
    let warnings = song.warnings((frame >= end + tail).then_some(req.tail));
    let lasts = (frame as f64 / rate).max(1e-9);
    let cost = Cost {
        total: started.elapsed().as_secs_f64() / lasts,
        nodes: song.cpu.iter().zip(&song.runs).map(|(d, r)| (r.def.name.clone(), d.as_secs_f64() / lasts)).collect(),
    };
    let mut cost = cost;
    cost.nodes.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok((Rendered { left, right, rate: req.rate, end_frame: end, warnings, tempo: song.tempo.clone() }, cost))
}
