//! The fast Fourier transform, for instrument code that works on a window of samples at once
//! (`fft(re, im)` and `ifft(re, im)` on two arrays). What is built on it (windows, overlap,
//! spectral freeze, pitch shifting, convolution) is written in the language.

use std::f64::consts::TAU;

/// A complex number, as (re, im).
pub type C = (f64, f64);

/// The fast Fourier transform of a power-of-two size, its twiddles worked out once.
#[derive(Debug, Clone)]
pub struct Fft {
    n: usize,
    twiddles: Vec<C>,
    rev: Vec<usize>,
}

impl Fft {
    /// How many points it transforms.
    pub fn size(&self) -> usize {
        self.n
    }

    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 2);
        let bits = n.trailing_zeros();
        let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let twiddles = (0..n / 2).map(|k| ((TAU * k as f64 / n as f64).cos(), -(TAU * k as f64 / n as f64).sin())).collect();
        Fft { n, twiddles, rev }
    }

    /// In place: forward, or inverse (scaled by 1/n) when `inverse`.
    pub fn run(&self, data: &mut [C], inverse: bool) {
        let n = self.n;
        for (i, &j) in self.rev.iter().enumerate() {
            if j > i {
                data.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (wr, wi) = self.twiddles[k * step];
                    let wi = if inverse { -wi } else { wi };
                    let (ar, ai) = data[start + k];
                    let (br, bi) = data[start + k + len / 2];
                    let (tr, ti) = (br * wr - bi * wi, br * wi + bi * wr);
                    data[start + k] = (ar + tr, ai + ti);
                    data[start + k + len / 2] = (ar - tr, ai - ti);
                }
            }
            len *= 2;
        }
        if inverse {
            let s = 1.0 / n as f64;
            data.iter_mut().for_each(|c| *c = (c.0 * s, c.1 * s));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fft_goes_and_comes_back() {
        let fft = Fft::new(64);
        let x: Vec<C> = (0..64).map(|i| ((i as f64 * 0.37).sin(), (i as f64 * 0.11).cos())).collect();
        let mut y = x.clone();
        fft.run(&mut y, false);
        // A bin is the sum over the samples, turned.
        let k = 5;
        let want = x.iter().enumerate().fold((0.0, 0.0), |s, (i, c)| {
            let a = -TAU * (k * i) as f64 / 64.0;
            (s.0 + c.0 * a.cos() - c.1 * a.sin(), s.1 + c.0 * a.sin() + c.1 * a.cos())
        });
        assert!((y[k].0 - want.0).abs() < 1e-9 && (y[k].1 - want.1).abs() < 1e-9);
        fft.run(&mut y, true);
        assert!(x.iter().zip(&y).all(|(a, b)| (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12));
    }
}
