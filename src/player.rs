//! Plays a song through the sound card, live.
//!
//! A render thread renders blocks into a ring; the sound card's callback only takes samples from
//! it (it never waits, never allocates). How far ahead it renders (the ring's lead) is the delay
//! between something played and its sound: a tenth of a second while nothing is played live, safe
//! from hiccups; the delay chosen (Menu → Sound) while the keys can play, the sound card's own
//! buffer then about as short (a lead never shorter than what the sound card takes at once, and
//! half again: some take 10 ms or more each time, whatever they were asked for). Before the ring, a guard keeps live sound below full
//! scale: renders are what the files say, the speakers are protected. A new version of the song
//! can take over at the same beat, faded in over 20 ms.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::engine::{Song, BLOCK};

/// A ring of stereo samples between one producer and one consumer. The producer fills it up to
/// its lead, not further: that much is rendered ahead of what is heard.
pub struct Ring {
    slots: Box<[UnsafeCell<[f32; 2]>]>,
    written: AtomicUsize,
    read: AtomicUsize,
    lead: AtomicUsize,
    /// The most the consumer has taken at once of late (falling slowly).
    asked: AtomicUsize,
}

// One thread writes and one reads; each slot is handed over by the counters (release/acquire).
unsafe impl Sync for Ring {}

impl Ring {
    pub fn new(capacity: usize) -> Self {
        Ring {
            slots: (0..capacity.max(1)).map(|_| UnsafeCell::new([0.0; 2])).collect(),
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
            lead: AtomicUsize::new(capacity.max(1)),
            asked: AtomicUsize::new(0),
        }
    }

    /// How many samples ahead the producer renders: the whole ring at first. Never less than half
    /// again what the consumer takes at once of late, or each time it takes it would find too few.
    pub fn lead(&self) -> usize {
        let asked = self.asked.load(Ordering::Relaxed);
        self.lead.load(Ordering::Relaxed).max(asked + asked / 2 + BLOCK).min(self.slots.len())
    }

    /// For the consumer: it takes `frames` now, at once. The most it took of late is kept, falling
    /// by a 64th each time (one big take, as a sound card's first, is soon forgotten).
    pub fn asking(&self, frames: usize) {
        let was = self.asked.load(Ordering::Relaxed);
        self.asked.store(frames.max(was - was / 64), Ordering::Relaxed);
    }

    /// Another lead (at most the ring). A shorter one is reached as the samples already in it are
    /// heard; nothing is skipped.
    pub fn set_lead(&self, frames: usize) {
        self.lead.store(frames.clamp(BLOCK, self.slots.len()), Ordering::Relaxed);
    }

    /// Whether the producer has rendered as far ahead as it should, for now.
    pub fn ahead(&self) -> bool {
        self.len() + BLOCK > self.lead()
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn len(&self) -> usize {
        self.written.load(Ordering::Acquire) - self.read.load(Ordering::Acquire)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// For the producer only. False when full.
    pub fn push(&self, frame: [f32; 2]) -> bool {
        let w = self.written.load(Ordering::Relaxed);
        if w - self.read.load(Ordering::Acquire) == self.slots.len() {
            return false;
        }
        unsafe { *self.slots[w % self.slots.len()].get() = frame };
        self.written.store(w + 1, Ordering::Release);
        true
    }

    /// For the consumer only.
    pub fn pop(&self) -> Option<[f32; 2]> {
        let r = self.read.load(Ordering::Relaxed);
        if r == self.written.load(Ordering::Acquire) {
            return None;
        }
        let frame = unsafe { *self.slots[r % self.slots.len()].get() };
        self.read.store(r + 1, Ordering::Release);
        Some(frame)
    }
}

/// Live sound kept below full scale: a limiter that acts at once and lets go over 100 ms. It
/// changes nothing while the sound stays below its ceiling.
pub struct Guard {
    gain: f64,
    recover: f64,
    /// Samples it turned down.
    pub acted: u64,
}

pub const CEILING: f64 = 0.98;

impl Guard {
    pub fn new(rate: u32) -> Self {
        Guard { gain: 1.0, recover: (-1.0 / (0.1 * rate as f64)).exp(), acted: 0 }
    }

    pub fn process(&mut self, l: &mut f32, r: &mut f32) {
        let (a, b) = (if l.is_finite() { *l as f64 } else { 0.0 }, if r.is_finite() { *r as f64 } else { 0.0 });
        let peak = a.abs().max(b.abs());
        let need = if peak > CEILING { CEILING / peak } else { 1.0 };
        self.gain = (1.0 - (1.0 - self.gain) * self.recover).min(need);
        if self.gain >= 1.0 - 1e-9 {
            self.gain = 1.0;
            *l = a as f32;
            *r = b as f32;
            return;
        }
        self.acted += 1;
        *l = (a * self.gain) as f32;
        *r = (b * self.gain) as f32;
    }
}

/// Where the sound goes.
pub enum OutputKind {
    /// The sound card: the system's default, or a device by name.
    Device(Option<String>),
    /// Nowhere. `paced` takes samples as fast as a sound card would; `record` keeps them (tests).
    Null { paced: bool, record: Option<Arc<Mutex<Vec<f32>>>> },
}

pub struct Output {
    pub name: String,
    pub rate: u32,
    pub ring: Arc<Ring>,
    /// The ring's lead while something can be played live (the delay chosen, as samples).
    pub live_lead: usize,
    /// Times the sound card asked for samples the ring did not have.
    pub underruns: Arc<AtomicU64>,
    _keep: Box<dyn std::any::Any>,
    stop: Arc<AtomicBool>,
}

impl Drop for Output {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// About a tenth of a second between rendering and hearing, at most.
fn ring_for(rate: u32) -> Arc<Ring> {
    Arc::new(Ring::new((rate as usize / 10).max(BLOCK * 4)))
}

/// The delays there are to choose from, between a key pressed and its sound (ms, about): the
/// shorter, the more a slow computer or a heavy song may crackle.
pub const DELAYS: [u32; 4] = [10, 20, 50, 100];
pub const DEFAULT_DELAY: u32 = 20;

/// A delay's two halves, as samples: how far ahead the player renders while something can be
/// played live, and the sound card's own buffer.
pub fn halves(delay_ms: u32, rate: u32) -> (usize, u32) {
    let half = (rate as u64 * delay_ms.clamp(4, 200) as u64 / 2000) as usize;
    (half.max(BLOCK * 2), (half as u32).max(BLOCK as u32 * 2))
}

pub fn device_names() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    cpal::default_host().output_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default()
}

/// The output, with the delay the program has by default.
pub fn open(kind: OutputKind, null_rate: u32) -> Result<Output, String> {
    open_with(kind, null_rate, DEFAULT_DELAY)
}

/// The output, with a delay (ms, about) between a key pressed and its sound while playing live.
pub fn open_with(kind: OutputKind, null_rate: u32, delay_ms: u32) -> Result<Output, String> {
    let underruns = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    match kind {
        OutputKind::Null { paced, record } => {
            let ring = ring_for(null_rate);
            let live_lead = halves(delay_ms, null_rate).0;
            let (r, u, s) = (ring.clone(), underruns.clone(), stop.clone());
            let block = Duration::from_secs_f64(BLOCK as f64 / null_rate as f64);
            let thread = std::thread::spawn(move || {
                let mut started = false;
                while !s.load(Ordering::Relaxed) {
                    let mut short = false;
                    for _ in 0..BLOCK {
                        match r.pop() {
                            Some(f) => {
                                started = true;
                                if let Some(rec) = &record {
                                    rec.lock().unwrap().extend_from_slice(&f);
                                }
                            }
                            None => short = true,
                        }
                    }
                    if paced {
                        if short && started {
                            u.fetch_add(1, Ordering::Relaxed);
                        }
                        std::thread::sleep(block);
                    } else if short {
                        std::thread::yield_now();
                    }
                }
            });
            Ok(Output { name: "nowhere (null)".into(), rate: null_rate, ring, live_lead, underruns, _keep: Box::new(Some(thread)), stop })
        }
        OutputKind::Device(name) => open_device(name, delay_ms, underruns, stop),
    }
}

fn open_device(name: Option<String>, delay_ms: u32, underruns: Arc<AtomicU64>, stop: Arc<AtomicBool>) -> Result<Output, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = match &name {
        None => host.default_output_device().ok_or("there is no sound card to play on (`plaindaw play --null` plays nowhere)")?,
        Some(n) => host
            .output_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.name().map(|x| &x == n).unwrap_or(false))
            .ok_or_else(|| format!("there is no output `{n}`; there are: {}", device_names().join(", ")))?,
    };
    let device_name = device.name().unwrap_or_else(|_| "the sound card".into());
    let supported = device.default_output_config().map_err(|e| format!("{device_name} cannot play: {e}"))?;
    let format = supported.sample_format();
    let range = match supported.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => Some((*min, *max)),
        cpal::SupportedBufferSize::Unknown => None,
    };
    let mut config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate.0;
    let ring = ring_for(rate);
    let (live_lead, buffer) = halves(delay_ms, rate);
    let channels = config.channels as usize;

    fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        channels: usize,
        ring: Arc<Ring>,
        underruns: Arc<AtomicU64>,
    ) -> Result<cpal::Stream, cpal::BuildStreamError> {
        let mut started = false;
        device.build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                ring.asking(data.len() / channels.max(1));
                let mut short = false;
                for frame in data.chunks_mut(channels) {
                    let [l, r] = match ring.pop() {
                        Some(f) => {
                            started = true;
                            f
                        }
                        None => {
                            short = true;
                            [0.0, 0.0]
                        }
                    };
                    for (c, s) in frame.iter_mut().enumerate() {
                        let v = match (channels, c) {
                            (1, _) => 0.5 * (l + r),
                            (_, 0) => l,
                            (_, 1) => r,
                            _ => 0.0,
                        };
                        *s = T::from_sample(v);
                    }
                }
                if short && started {
                    underruns.fetch_add(1, Ordering::Relaxed);
                }
            },
            |e| eprintln!("sound card: {e}"),
            None,
        )
    }
    use cpal::SampleFormat as F;
    let open = |config: &cpal::StreamConfig| {
        let (r, u) = (ring.clone(), underruns.clone());
        match format {
            F::F32 => build::<f32>(&device, config, channels, r, u),
            F::F64 => build::<f64>(&device, config, channels, r, u),
            F::I16 => build::<i16>(&device, config, channels, r, u),
            F::I32 => build::<i32>(&device, config, channels, r, u),
            F::U16 => build::<u16>(&device, config, channels, r, u),
            F::U8 => build::<u8>(&device, config, channels, r, u),
            F::I8 => build::<i8>(&device, config, channels, r, u),
            other => Err(cpal::BuildStreamError::BackendSpecific {
                err: cpal::BackendSpecificError { description: format!("it takes samples as {other}, which PlainDAW does not write yet") },
            }),
        }
    };
    // The sound card's buffer about as short as the delay asks (the system's own, if it will not).
    config.buffer_size = cpal::BufferSize::Fixed(range.map_or(buffer, |(lo, hi)| buffer.clamp(lo, hi)));
    let stream = match open(&config) {
        Ok(s) => s,
        Err(_) => {
            config.buffer_size = cpal::BufferSize::Default;
            open(&config).map_err(|e| format!("{device_name} cannot play: {e}"))?
        }
    };
    stream.play().map_err(|e| format!("{device_name} cannot play: {e}"))?;
    Ok(Output { name: device_name, rate, ring, live_lead, underruns, _keep: Box::new(StreamHolder(stream)), stop })
}

// (cpal's stream is not Send on every system; it stays on the thread that opened it)
struct StreamHolder(#[allow(dead_code)] cpal::Stream);

/// Which part plays: from a beat, to a beat (or the end), in a loop or once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub from: f64,
    pub to: Option<f64>,
    pub looping: bool,
}

pub enum Control {
    /// A new version of the song takes over at the beat being played.
    Swap(Box<Song>),
    /// A knob turned in the window: heard at once, and where the song starts from now on.
    Turn {
        node: String,
        knob: String,
        value: f64,
    },
    /// A note played live (the computer's keys): started (pitch, velocity), or ended.
    Live {
        node: String,
        id: u64,
        note: Option<(f64, f64)>,
    },
    /// The sound card's input played live into a node that takes sound, or (none) no longer.
    Input(Option<LiveInput>),
    Stop,
}

/// Sound coming in live (the sound card's input), for a node that takes sound: a ring its
/// callback fills, and how much it keeps in it before it is taken from (against the jitter of
/// two sound cards' clocks).
#[derive(Clone)]
pub struct LiveInput {
    pub node: String,
    pub ring: Arc<Ring>,
    pub cushion: usize,
}

/// Takes the next `n` samples of the input into `l` and `r` (silence while it is filling up
/// again), dropping what has piled up beyond a few cushions (its clock a little faster). Whether
/// it gave any.
fn take_input(input: &LiveInput, primed: &mut bool, l: &mut [f32], r: &mut [f32]) -> bool {
    let have = input.ring.len();
    if have > input.cushion * 4 {
        for _ in 0..have - input.cushion {
            input.ring.pop();
        }
    }
    if !*primed && input.ring.len() >= input.cushion {
        *primed = true;
    }
    l.fill(0.0);
    r.fill(0.0);
    if !*primed {
        return false;
    }
    for j in 0..l.len() {
        match input.ring.pop() {
            Some([a, b]) => (l[j], r[j]) = (a, b),
            None => {
                *primed = false;
                break;
            }
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The song is over (once, not looping) and has been heard to its end.
    Ended,
    /// The guard has turned the sound down: in all, this many samples.
    Guarded(u64),
    /// The sound broke up this many times in all; the nodes that take the most time.
    Underruns(u64, Vec<(String, f64)>),
}

pub struct Player {
    /// Apart from every other player (to tell whether the input was given to this one).
    pub id: u64,
    control: Sender<Control>,
    pub events: Receiver<Event>,
    beat: Arc<AtomicU64>,
    /// A node whose knobs the window shows, and their values as its code hears them now.
    watched: Arc<Mutex<(String, Vec<f64>)>>,
    thread: Option<JoinHandle<()>>,
}

const FADE: usize = 960; // 20 ms at 48 kHz

impl Player {
    pub fn start(mut song: Song, range: Range, out: &Output) -> Player {
        let (control, commands) = channel::<Control>();
        let (tell, events) = channel::<Event>();
        let beat = Arc::new(AtomicU64::new(range.from.to_bits()));
        let (ring, underruns, beat_out) = (out.ring.clone(), out.underruns.clone(), beat.clone());
        let watched = Arc::new(Mutex::new((String::new(), Vec::new())));
        let watching = watched.clone();
        let thread = std::thread::spawn(move || {
            let bounds = |s: &Song| (s.frame_at(range.from), range.to.map(|b| s.frame_at(b)).unwrap_or(s.end()).max(1));
            let (mut lo, mut hi) = bounds(&song);
            song.seek(lo);
            let rate = song.rate();
            let mut guard = Guard::new(rate);
            let mut old: Option<(Box<Song>, usize)> = None;
            let (mut l, mut r, mut ol, mut or) = ([0f32; BLOCK], [0f32; BLOCK], [0f32; BLOCK], [0f32; BLOCK]);
            let (tail, quiet_needed) = (10 * rate as u64, rate as u64 / 5);
            let mut quiet = 0u64;
            let (mut input, mut primed, mut il, mut ir) = (None::<LiveInput>, false, [0f32; BLOCK], [0f32; BLOCK]);
            let (mut told_guard, mut told_underruns, mut since_told) = (0u64, 0u64, 0u64);
            let mut last_told: Option<std::time::Instant> = None; // (at most every 3 s: news, not a flood)
            loop {
                match commands.try_recv() {
                    Ok(Control::Swap(mut new)) => {
                        let at = new.frame_at(song.beat_at(song.position()));
                        new.seek(at);
                        (lo, hi) = bounds(&new);
                        let previous = std::mem::replace(&mut song, *new);
                        old = Some((Box::new(previous), FADE));
                        quiet = 0;
                    }
                    Ok(Control::Turn { node, knob, value }) => {
                        song.turn(&node, &knob, value);
                        continue;
                    }
                    Ok(Control::Live { node, id, note }) => {
                        song.live(&node, id, note);
                        continue;
                    }
                    Ok(Control::Input(i)) => {
                        (input, primed) = (i, false);
                        continue;
                    }
                    Ok(Control::Stop) | Err(TryRecvError::Disconnected) => return,
                    Err(TryRecvError::Empty) => {}
                }
                if ring.ahead() {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                let mut n = BLOCK;
                if range.looping {
                    let left = hi.saturating_sub(song.position());
                    if left == 0 {
                        song.seek(lo);
                        continue;
                    }
                    n = n.min(left as usize);
                }
                if let Some(i) = &input {
                    if take_input(i, &mut primed, &mut il[..n], &mut ir[..n]) {
                        song.feed(&i.node, &il[..n], &ir[..n]);
                    }
                }
                song.render_block(&mut l[..n], &mut r[..n]);
                if let Some((o, remaining)) = &mut old {
                    o.render_block(&mut ol[..n], &mut or[..n]);
                    for j in 0..n {
                        let t = 1.0 - (remaining.saturating_sub(j) as f32 / FADE as f32);
                        l[j] = l[j] * t + ol[j] * (1.0 - t);
                        r[j] = r[j] * t + or[j] * (1.0 - t);
                    }
                    *remaining = remaining.saturating_sub(n);
                    if *remaining == 0 {
                        old = None;
                    }
                }
                for j in 0..n {
                    guard.process(&mut l[j], &mut r[j]);
                    ring.push([l[j], r[j]]);
                }
                // (the playhead waits at the end while what still sounds there rings out)
                beat_out.store(song.beat_at(song.position().min(hi)).to_bits(), Ordering::Relaxed);
                if let Ok(mut w) = watching.try_lock() {
                    if !w.0.is_empty() {
                        w.1 = song.knob_values(&w.0).unwrap_or_default();
                    }
                }
                since_told += n as u64;
                if since_told >= rate as u64 / 2 && last_told.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
                    since_told = 0;
                    if guard.acted > told_guard {
                        told_guard = guard.acted;
                        let _ = tell.send(Event::Guarded(told_guard));
                    }
                    let u = underruns.load(Ordering::Relaxed);
                    if u > told_underruns {
                        told_underruns = u;
                        let _ = tell.send(Event::Underruns(u, song.cpu_shares().into_iter().take(3).collect()));
                    }
                    if told_guard > 0 || told_underruns > 0 {
                        last_told = Some(std::time::Instant::now());
                    }
                }
                if !range.looping && song.position() >= hi {
                    let silent = (0..n).all(|j| l[j].abs() < 1e-5 && r[j].abs() < 1e-5);
                    quiet = if silent { quiet + n as u64 } else { 0 };
                    if quiet >= quiet_needed || song.position() >= hi + tail {
                        while !ring.is_empty() {
                            if matches!(commands.try_recv(), Ok(Control::Stop) | Err(TryRecvError::Disconnected)) {
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        let _ = tell.send(Event::Ended);
                        return;
                    }
                }
            }
        });
        static PLAYERS: AtomicU64 = AtomicU64::new(0);
        Player { id: PLAYERS.fetch_add(1, Ordering::Relaxed), control, events, beat, watched, thread: Some(thread) }
    }

    /// A knob turned: heard at once (until a command moves it), and the song starts with it.
    pub fn turn(&self, node: &str, knob: &str, value: f64) {
        let _ = self.control.send(Control::Turn { node: node.into(), knob: knob.into(), value });
    }

    /// A note played live on `node`: started (pitch, velocity), or (none) ended.
    pub fn live(&self, node: &str, id: u64, note: Option<(f64, f64)>) {
        let _ = self.control.send(Control::Live { node: node.into(), id, note });
    }

    /// The sound card's input played live into a node that takes sound, or (none) no longer.
    pub fn input(&self, input: Option<LiveInput>) {
        let _ = self.control.send(Control::Input(input));
    }

    /// The knobs of `node` as its code hears them now (asked for from now on; none the first time).
    pub fn knobs(&self, node: &str) -> Option<Vec<f64>> {
        let mut w = self.watched.lock().ok()?;
        if w.0 != node {
            *w = (node.to_string(), Vec::new());
        }
        (!w.1.is_empty()).then(|| w.1.clone())
    }

    /// The beat being rendered (heard the ring's lead later).
    pub fn beat(&self) -> f64 {
        f64::from_bits(self.beat.load(Ordering::Relaxed))
    }

    pub fn swap(&self, song: Song) {
        let _ = self.control.send(Control::Swap(Box::new(song)));
    }

    pub fn is_playing(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.control.send(Control::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Plays one sound (a sound file, heard before it is used) once, at the output's rate, through the
/// same guard. One producer at a time: the song's player is stopped before. It plays until its
/// last sample has been heard, and says where it is.
pub struct SoundPlayer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    ring: Arc<Ring>,
    /// The sound's samples sent to the output so far (an f64's bits), and how many of them one of
    /// the output's makes.
    sent: Arc<AtomicU64>,
    step: f64,
    /// The furthest it has said it is (an f64's bits): it never says less after.
    said: AtomicU64,
}

impl SoundPlayer {
    pub fn start(left: Vec<f32>, right: Vec<f32>, rate: u32, out: &Output) -> SoundPlayer {
        let stop = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(AtomicU64::new(0f64.to_bits()));
        let step = rate as f64 / out.rate as f64;
        let (ring, s, out_rate, told) = (out.ring.clone(), stop.clone(), out.rate, sent.clone());
        let thread = std::thread::spawn(move || {
            let mut guard = Guard::new(out_rate);
            let mut pos = 0.0f64;
            let at = |side: &[f32], p: f64| {
                let i = p.floor() as usize;
                let f = (p - i as f64) as f32;
                let a = side.get(i).copied().unwrap_or(0.0);
                a + (side.get(i + 1).copied().unwrap_or(0.0) - a) * f
            };
            while pos < left.len() as f64 && !s.load(Ordering::Relaxed) {
                if ring.ahead() {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                // (up to its end, not past it)
                for _ in 0..BLOCK {
                    if pos >= left.len() as f64 {
                        break;
                    }
                    let (mut l, mut r) = (at(&left, pos), at(&right, pos));
                    guard.process(&mut l, &mut r);
                    ring.push([l, r]);
                    pos += step;
                }
                told.store(pos.min(left.len() as f64).to_bits(), Ordering::Relaxed);
            }
            // (until what is sent has been heard)
            while !ring.is_empty() && !s.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        SoundPlayer { stop, thread: Some(thread), ring: out.ring.clone(), sent, step, said: AtomicU64::new(0f64.to_bits()) }
    }

    pub fn is_playing(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Where it is: the sound's samples heard (those sent, less those still on their way). Never
    /// back (while a block goes into the ring, the samples sent are counted only after).
    pub fn heard(&self) -> f64 {
        let now = (f64::from_bits(self.sent.load(Ordering::Relaxed)) - self.ring.len() as f64 * self.step).max(0.0);
        // (a positive f64's bits are in its order)
        f64::from_bits(self.said.fetch_max(now.to_bits(), Ordering::Relaxed).max(now.to_bits()))
    }
}

impl Drop for SoundPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What a project's files are now (names, sizes, times), to see when one changes. The renders
/// the program writes into the folder (`render.wav`) do not count.
pub fn signature(folder: &std::path::Path) -> u64 {
    fn walk(dir: &std::path::Path, depth: usize, out: &mut Vec<(String, u64, u128)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "target" {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                if depth < 4 {
                    walk(&path, depth + 1, out);
                }
                continue;
            }
            let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("");
            if !(name == "graph" || ext == "node" || ext == "lib" || ext == "pat" || (ext == "wav" && name != "render.wav")) {
                continue;
            }
            let time = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            out.push((path.to_string_lossy().to_string(), meta.len(), time));
        }
    }
    let mut files = Vec::new();
    walk(folder, 0, &mut files);
    files.sort();
    files.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, (p, len, t)| {
        let h = p.bytes().fold(h, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
        (h ^ len ^ (*t as u64) ^ ((*t >> 64) as u64)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_gives_back_what_it_was_given_in_order() {
        let ring = Ring::new(4);
        assert!(ring.is_empty() && ring.pop().is_none());
        for i in 0..4 {
            assert!(ring.push([i as f32, -(i as f32)]));
        }
        assert!(!ring.push([9.0, 9.0])); // full
        assert_eq!(ring.pop(), Some([0.0, -0.0]));
        assert!(ring.push([4.0, -4.0]));
        let rest: Vec<f32> = std::iter::from_fn(|| ring.pop()).map(|f| f[0]).collect();
        assert_eq!(rest, vec![1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn a_ring_is_filled_only_as_far_ahead_as_its_lead() {
        let ring = Ring::new(BLOCK * 10);
        assert_eq!(ring.lead(), BLOCK * 10);
        ring.set_lead(BLOCK * 3);
        let mut blocks = 0;
        while !ring.ahead() {
            for _ in 0..BLOCK {
                ring.push([0.0; 2]);
            }
            blocks += 1;
        }
        assert_eq!(blocks, 3);
        // (shorter than a block, or longer than the ring: held to them)
        ring.set_lead(1);
        assert_eq!(ring.lead(), BLOCK);
        ring.set_lead(usize::MAX);
        assert_eq!(ring.lead(), BLOCK * 10);
    }

    /// Rings played by a sound card that takes `at_once` samples each time (as often as it would
    /// at 48 kHz), the lead asked for 480 (20 ms): how many times it found too few, of 40.
    fn short_takes(at_once: usize) -> usize {
        let ring = Arc::new(Ring::new(4800));
        ring.set_lead(480);
        let stop = Arc::new(AtomicBool::new(false));
        let (r, s) = (ring.clone(), stop.clone());
        let producer = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                if r.ahead() {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                for _ in 0..BLOCK {
                    r.push([0.5; 2]);
                }
            }
        });
        std::thread::sleep(Duration::from_millis(30));
        let mut short = 0;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_secs_f64(at_once as f64 / 48000.0));
            ring.asking(at_once);
            short += (0..at_once).filter(|_| ring.pop().is_none()).count().min(1);
        }
        stop.store(true, Ordering::Relaxed);
        producer.join().unwrap();
        short
    }

    #[test]
    fn a_sound_card_that_takes_more_at_once_than_the_lead_still_finds_enough() {
        // (the first take, before the ring knows, may be short; none after)
        assert!(short_takes(480) <= 1);
        assert!(short_takes(1200) <= 1);
        let ring = Ring::new(4800);
        ring.set_lead(480);
        ring.asking(1200);
        assert_eq!(ring.lead(), 1200 + 600 + BLOCK);
        // (forgotten slowly, once it takes less)
        for _ in 0..200 {
            ring.asking(120);
        }
        assert_eq!(ring.lead(), 480);
    }

    #[test]
    fn a_delay_is_split_between_the_lead_and_the_sound_cards_buffer() {
        assert_eq!(halves(20, 48000), (480, 480));
        assert_eq!(halves(100, 48000), (2400, 2400));
        // (never less than two blocks each)
        assert_eq!(halves(1, 48000), (BLOCK * 2, BLOCK as u32 * 2));
    }

    #[test]
    fn a_ring_between_two_threads() {
        let ring = Arc::new(Ring::new(64));
        let r = ring.clone();
        let reader = std::thread::spawn(move || {
            let mut got = Vec::new();
            while got.len() < 100_000 {
                match r.pop() {
                    Some(f) => got.push(f[0]),
                    None => std::thread::yield_now(),
                }
            }
            got
        });
        let mut i = 0;
        while i < 100_000 {
            if ring.push([i as f32, 0.0]) {
                i += 1;
            } else {
                std::thread::yield_now();
            }
        }
        let got = reader.join().unwrap();
        assert!(got.iter().enumerate().all(|(i, v)| *v == i as f32));
    }

    #[test]
    fn the_guard_keeps_loud_sound_down_and_leaves_the_rest_alone() {
        let mut g = Guard::new(48000);
        for i in 0..48000 {
            let x = (i as f32 * 0.05).sin() * 0.5;
            let (mut l, mut r) = (x, -x);
            g.process(&mut l, &mut r);
            assert_eq!((l, r), (x, -x));
        }
        assert_eq!(g.acted, 0);
        let mut peak: f32 = 0.0;
        for i in 0..48000 {
            let x = (i as f32 * 0.05).sin() * 3.0;
            let (mut l, mut r) = (x, x);
            g.process(&mut l, &mut r);
            peak = peak.max(l.abs());
        }
        assert!(peak <= CEILING as f32 + 1e-6, "{peak}");
        assert!(g.acted > 0);
        let (mut l, mut r) = (f32::NAN, f32::INFINITY);
        g.process(&mut l, &mut r);
        assert_eq!((l, r), (0.0, 0.0));
    }
}
