//! Recording: what a sound card's input hears, kept until it stops, then a sound.

use std::sync::{Arc, Mutex};

/// What is recorded so far: the samples as they came (the channels interleaved), and the loudest
/// since it was last asked.
pub struct Tape {
    samples: Vec<f32>,
    channels: usize,
    peak: f32,
}

impl Tape {
    pub fn new(channels: usize) -> Self {
        // (a minute's room at once: growing it is done in the sound card's own time)
        Tape { samples: Vec::with_capacity(48000 * 60 * channels.max(1)), channels: channels.max(1), peak: 0.0 }
    }

    pub fn take<T: Copy>(&mut self, data: &[T])
    where
        f32: cpal::FromSample<T>,
    {
        use cpal::Sample;
        for &s in data {
            let v = f32::from_sample(s);
            self.peak = self.peak.max(v.abs());
            self.samples.push(v);
        }
    }

    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels
    }

    /// The loudest sample since it was last asked (0 to 1, more when the input clips).
    pub fn peak(&mut self) -> f32 {
        std::mem::take(&mut self.peak)
    }

    /// Its two sides: the first two channels (a mono input gives both).
    pub fn sides(&self) -> (Vec<f32>, Vec<f32>) {
        let c = self.channels;
        self.samples.chunks_exact(c).map(|f| (f[0], if c > 1 { f[1] } else { f[0] })).unzip()
    }
}

/// The sound card inputs there are, those in use too.
pub fn input_names() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let mut names: Vec<String> =
        cpal::default_host().input_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default();
    for n in crate::platform::inputs_in_use() {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    names
}

/// An input, by name, or the system's.
fn input_device(name: Option<&str>) -> Result<cpal::Device, String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    match name {
        None => host.default_input_device().ok_or_else(|| "there is no sound card input".to_string()),
        Some(n) => host.input_devices().map_err(|e| e.to_string())?.find(|d| d.name().map(|x| x == n).unwrap_or(false)).ok_or_else(|| {
            if crate::platform::inputs_in_use().iter().any(|x| x == n) {
                format!("`{n}` is in use already: the system's default can be shared")
            } else {
                format!("there is no input `{n}`")
            }
        }),
    }
}

/// Of what an input can give at `rate`, the best to listen to: 8-bit samples last (a quiet voice is
/// silence in them), one or two channels first, then the finest samples.
fn best(configs: impl Iterator<Item = cpal::SupportedStreamConfigRange>, rate: u32) -> Option<cpal::SupportedStreamConfig> {
    use cpal::SampleFormat as F;
    let coarse = |f: F| match f {
        F::F32 | F::F64 => Some(0),
        F::I32 => Some(1),
        F::I16 | F::U16 => Some(2),
        F::I8 | F::U8 => Some(3),
        _ => None, // (not read here)
    };
    configs
        .filter(|c| c.min_sample_rate().0 <= rate && rate <= c.max_sample_rate().0)
        .filter_map(|c| coarse(c.sample_format()).map(|k| (k, c)))
        .min_by_key(|(k, c)| (*k == 3, c.channels().abs_diff(2).min(c.channels().abs_diff(1)), *k))
        .map(|(_, c)| c.with_sample_rate(cpal::SampleRate(rate)))
}

/// What an input gives, at another rate: each of its frames (two sides) in, the output's frames
/// out, the line between two of its own read where each falls.
pub struct Resampler {
    /// Its samples for one of the output's.
    step: f64,
    /// Where the next output frame falls, from the last input frame.
    at: f64,
    last: [f32; 2],
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Resampler { step: from as f64 / to.max(1) as f64, at: 1.0, last: [0.0; 2] }
    }

    pub fn take(&mut self, frame: [f32; 2], mut out: impl FnMut([f32; 2])) {
        while self.at <= 1.0 {
            let t = self.at as f32;
            out([self.last[0] + (frame[0] - self.last[0]) * t, self.last[1] + (frame[1] - self.last[1]) * t]);
            self.at += self.step;
        }
        self.at -= 1.0;
        self.last = frame;
    }
}

/// The input heard live (into an instrument that takes sound, as the keys play one that plays
/// notes): its frames put in a ring at the output's rate as they come; nothing kept.
pub struct Listening {
    pub ring: Arc<crate::player::Ring>,
    /// How much is kept in the ring before it is taken from.
    pub cushion: usize,
    pub name: String,
    // (as the recorder's: it stays on the thread that made it)
    _stream: cpal::Stream,
}

impl Listening {
    /// Starts listening to an input, by name, or the system's, for an output at `rate`, its own
    /// buffer about as short as the delay chosen asks.
    pub fn start(name: Option<&str>, rate: u32, delay_ms: u32) -> Result<Listening, String> {
        use cpal::traits::{DeviceTrait, StreamTrait};
        let device = input_device(name)?;
        let device_name = device.name().unwrap_or_else(|_| "the input".into());
        // (at the output's rate if it can; one or two channels if it can)
        let at_rate = device.supported_input_configs().ok().and_then(|configs| best(configs, rate));
        let supported = match at_rate {
            Some(c) => c,
            None => device.default_input_config().map_err(|e| format!("{device_name} cannot be heard: {e}"))?,
        };
        let format = supported.sample_format();
        let range = match supported.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } => Some((*min, *max)),
            cpal::SupportedBufferSize::Unknown => None,
        };
        let mut config: cpal::StreamConfig = supported.into();
        let (from, channels) = (config.sample_rate.0, config.channels as usize);
        let ring = Arc::new(crate::player::Ring::new(rate as usize / 2));

        fn build<T: cpal::SizedSample + Send + 'static>(
            device: &cpal::Device,
            config: &cpal::StreamConfig,
            channels: usize,
            mut resampler: Resampler,
            ring: Arc<crate::player::Ring>,
        ) -> Result<cpal::Stream, cpal::BuildStreamError>
        where
            f32: cpal::FromSample<T>,
        {
            use cpal::Sample;
            device.build_input_stream(
                config,
                move |data: &[T], _: &cpal::InputCallbackInfo| {
                    for f in data.chunks_exact(channels.max(1)) {
                        let l = f32::from_sample(f[0]);
                        let r = if channels > 1 { f32::from_sample(f[1]) } else { l };
                        // (a full ring: the player is not taking; what comes is let go)
                        resampler.take([l, r], |frame| {
                            ring.push(frame);
                        });
                    }
                },
                |e| eprintln!("sound card input: {e}"),
                None,
            )
        }
        use cpal::SampleFormat as F;
        let open = |config: &cpal::StreamConfig| {
            let (q, r) = (Resampler::new(from, rate), ring.clone());
            match format {
                F::F32 => build::<f32>(&device, config, channels, q, r),
                F::F64 => build::<f64>(&device, config, channels, q, r),
                F::I16 => build::<i16>(&device, config, channels, q, r),
                F::I32 => build::<i32>(&device, config, channels, q, r),
                F::U16 => build::<u16>(&device, config, channels, q, r),
                F::U8 => build::<u8>(&device, config, channels, q, r),
                F::I8 => build::<i8>(&device, config, channels, q, r),
                other => Err(cpal::BuildStreamError::BackendSpecific {
                    err: cpal::BackendSpecificError {
                        description: format!("it gives samples as {other}, which PlainDAW does not read yet"),
                    },
                }),
            }
        };
        let (_, buffer) = crate::player::halves(delay_ms, from);
        config.buffer_size = cpal::BufferSize::Fixed(range.map_or(buffer, |(lo, hi)| buffer.clamp(lo, hi)));
        // (its buffer's half kept in the ring; a twentieth of a second with the system's buffer)
        let (stream, cushion) = match open(&config) {
            Ok(s) => (s, (buffer as usize / 2).max(crate::engine::BLOCK * 2)),
            Err(_) => {
                config.buffer_size = cpal::BufferSize::Default;
                (open(&config).map_err(|e| format!("{device_name} cannot be heard: {e}"))?, rate as usize / 20)
            }
        };
        stream.play().map_err(|e| format!("{device_name} cannot be heard: {e}"))?;
        Ok(Listening { ring, cushion, name: device_name, _stream: stream })
    }
}

/// An input tried out: listened to for its level only, nothing heard or kept.
pub struct Trial {
    listening: Listening,
    since: std::time::Instant,
    level: f32,
    loudest: f32,
}

impl Trial {
    /// Starts trying an input, by name, or the system's.
    pub fn start(name: Option<&str>) -> Result<Trial, String> {
        let listening = Listening::start(name, crate::engine::DEFAULT_RATE, crate::player::DEFAULT_DELAY)?;
        Ok(Trial { listening, since: std::time::Instant::now(), level: 0.0, loudest: 0.0 })
    }

    /// The level now: the loudest since it was last asked, falling back slowly.
    pub fn level(&mut self) -> f32 {
        let mut peak = 0.0f32;
        while let Some([l, r]) = self.listening.ring.pop() {
            peak = peak.max(l.abs()).max(r.abs());
        }
        self.loudest = self.loudest.max(peak);
        self.level = peak.max(self.level * 0.85);
        self.level
    }

    /// Whether nothing has come for a while but silence (below -66 dB), or nothing at all.
    pub fn silent(&self) -> bool {
        self.loudest < 0.0005 && self.since.elapsed().as_secs_f32() > 1.5
    }
}

/// A recording going on: the input's sound kept on a tape.
pub struct Recorder {
    tape: Arc<Mutex<Tape>>,
    pub rate: u32,
    pub name: String,
    // (cpal's stream is not Send on every system: the recorder stays on the thread that made it)
    _stream: cpal::Stream,
}

impl Recorder {
    /// Starts recording from an input, by name, or the system's.
    pub fn start(name: Option<&str>) -> Result<Recorder, String> {
        use cpal::traits::{DeviceTrait, StreamTrait};
        let device = input_device(name)?;
        let device_name = device.name().unwrap_or_else(|_| "the input".into());
        let supported = device.default_input_config().map_err(|e| format!("{device_name} cannot record: {e}"))?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let tape = Arc::new(Mutex::new(Tape::new(config.channels as usize)));

        fn build<T: cpal::SizedSample + Send + 'static>(
            device: &cpal::Device,
            config: &cpal::StreamConfig,
            tape: Arc<Mutex<Tape>>,
        ) -> Result<cpal::Stream, cpal::BuildStreamError>
        where
            f32: cpal::FromSample<T>,
        {
            device.build_input_stream(
                config,
                move |data: &[T], _: &cpal::InputCallbackInfo| {
                    if let Ok(mut t) = tape.lock() {
                        t.take(data);
                    }
                },
                |e| eprintln!("sound card input: {e}"),
                None,
            )
        }
        use cpal::SampleFormat as F;
        let t = tape.clone();
        let stream = match format {
            F::F32 => build::<f32>(&device, &config, t),
            F::F64 => build::<f64>(&device, &config, t),
            F::I16 => build::<i16>(&device, &config, t),
            F::I32 => build::<i32>(&device, &config, t),
            F::U16 => build::<u16>(&device, &config, t),
            F::U8 => build::<u8>(&device, &config, t),
            F::I8 => build::<i8>(&device, &config, t),
            other => return Err(format!("{device_name} gives samples as {other}, which PlainDAW does not read yet")),
        }
        .map_err(|e| format!("{device_name} cannot record: {e}"))?;
        stream.play().map_err(|e| format!("{device_name} cannot record: {e}"))?;
        Ok(Recorder { tape, rate: config.sample_rate.0, name: device_name, _stream: stream })
    }

    pub fn seconds(&self) -> f64 {
        self.tape.lock().map(|t| t.frames()).unwrap_or(0) as f64 / self.rate as f64
    }

    /// The loudest since it was last asked.
    pub fn level(&self) -> f32 {
        self.tape.lock().map(|mut t| t.peak()).unwrap_or(0.0)
    }

    /// Stops: what was recorded, its two sides and its rate.
    pub fn stop(self) -> (Vec<f32>, Vec<f32>, u32) {
        let rate = self.rate;
        drop(self._stream);
        let (l, r) = self.tape.lock().map(|t| t.sides()).unwrap_or_default();
        (l, r, rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resampler_gives_the_same_at_the_same_rate_and_the_line_between_at_another() {
        let mut same = Resampler::new(48000, 48000);
        let mut got = Vec::new();
        for i in 0..4 {
            same.take([i as f32, -(i as f32)], |f| got.push(f));
        }
        assert_eq!(got, vec![[0.0, -0.0], [1.0, -1.0], [2.0, -2.0], [3.0, -3.0]]);
        // (from 24 kHz to 48: one between each two)
        let mut up = Resampler::new(24000, 48000);
        let mut got = Vec::new();
        for i in 0..3 {
            up.take([i as f32 * 2.0; 2], |f| got.push(f[0]));
        }
        assert_eq!(got, vec![0.0, 1.0, 2.0, 3.0, 4.0]);
        // (44.1 kHz to 48: as many as the rates say, about)
        let mut odd = Resampler::new(44100, 48000);
        let mut n = 0;
        for _ in 0..44100 {
            odd.take([0.5; 2], |_| n += 1);
        }
        assert!((47999..=48001).contains(&n), "{n}");
    }

    #[test]
    fn an_input_is_not_listened_to_in_8_bits_when_it_can_give_more() {
        use cpal::{SampleFormat as F, SampleRate, SupportedBufferSize, SupportedStreamConfigRange};
        let can = |channels, format| {
            SupportedStreamConfigRange::new(channels, SampleRate(8000), SampleRate(96000), SupportedBufferSize::Unknown, format)
        };
        let of = |all: Vec<SupportedStreamConfigRange>| best(all.into_iter(), 48000).map(|c| (c.channels(), c.sample_format()));
        // (in the order Linux lists them)
        let all = [F::I8, F::U8, F::I16, F::I32, F::F32].into_iter().flat_map(|f| [1, 2, 4].map(|c| can(c, f))).collect();
        assert_eq!(of(all), Some((1, F::F32)));
        assert_eq!(of(vec![can(2, F::U8), can(4, F::I16)]), Some((4, F::I16)));
        assert_eq!(of(vec![can(2, F::U8)]), Some((2, F::U8)));
        assert_eq!(of(vec![can(2, F::U64)]), None);
        assert!(best([can(2, F::F32)].into_iter(), 192000).is_none());
    }

    #[test]
    fn a_tape_keeps_two_sides_of_any_input() {
        let mut t = Tape::new(3);
        t.take(&[0.5f32, -0.25, 0.9, 0.1, 0.2, 0.3]);
        assert_eq!(t.frames(), 2);
        assert_eq!(t.sides(), (vec![0.5, 0.1], vec![-0.25, 0.2]));
        assert_eq!(t.peak(), 0.9);
        assert_eq!(t.peak(), 0.0);
        let mut m = Tape::new(1);
        m.take(&[i16::MAX, i16::MIN]);
        let (l, r) = m.sides();
        assert!((l[0] - 1.0).abs() < 1e-4 && (l[1] + 1.0).abs() < 1e-4 && l == r);
    }
}
