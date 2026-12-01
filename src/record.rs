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

/// The sound card inputs there are.
pub fn input_names() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    cpal::default_host().input_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default()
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
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = match name {
            None => host.default_input_device().ok_or("there is no sound card input to record from")?,
            Some(n) => host
                .input_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.name().map(|x| x == n).unwrap_or(false))
                .ok_or_else(|| format!("there is no input `{n}`"))?,
        };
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
