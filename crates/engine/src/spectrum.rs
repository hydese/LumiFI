//! The live spectrum the equalizer draws behind its curve, as in FL Studio: the audio thread
//! copies what it plays into a small ring (only while someone is looking), and the window turns
//! the latest 4096 samples into bands with an FFT a few dozen times a second.

use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Samples kept for analysis: about 85 ms at 48 kHz.
pub const WINDOW: usize = 4096;

/// What the audio thread writes and the window reads, without locks: each slot is an `f32`
/// stored as bits. A read may mix two callbacks' worth of samples; for a picture that is fine.
pub struct Scope {
    on: AtomicBool,
    rate: AtomicU32,
    next: AtomicUsize,
    samples: Box<[AtomicU32]>,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            on: AtomicBool::new(false),
            rate: AtomicU32::new(48_000),
            next: AtomicUsize::new(0),
            samples: (0..WINDOW).map(|_| AtomicU32::new(0)).collect(),
        }
    }
}

impl Scope {
    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate, Ordering::Relaxed);
    }

    /// Audio thread: adds one frame (its channels averaged).
    pub fn push(&self, frame: &[f32]) {
        let mono = frame.iter().sum::<f32>() / frame.len().max(1) as f32;
        let at = self.next.fetch_add(1, Ordering::Relaxed) % WINDOW;
        self.samples[at].store(mono.to_bits(), Ordering::Relaxed);
    }

    /// The latest `WINDOW` samples, oldest first, and their sample rate.
    pub fn snapshot(&self) -> (Vec<f32>, u32) {
        let start = self.next.load(Ordering::Relaxed) % WINDOW;
        let samples = (0..WINDOW)
            .map(|i| f32::from_bits(self.samples[(start + i) % WINDOW].load(Ordering::Relaxed)))
            .collect();
        (samples, self.rate.load(Ordering::Relaxed))
    }
}

/// In-place radix-2 FFT of `re`/`im` (length a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * PI / len as f32;
        let (wr, wi) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let a = start + k;
                let b = a + len / 2;
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
}

/// `bands` levels in dB (about −90 to 0) on a log scale from 20 Hz to 20 kHz.
pub fn bands(samples: &[f32], rate: u32, bands: usize) -> Vec<f32> {
    let n = samples.len().next_power_of_two().min(samples.len().max(2));
    let mut re: Vec<f32> = samples[..n]
        .iter()
        .enumerate()
        // Hann window, so a pure tone stays a narrow peak.
        .map(|(i, s)| s * (0.5 - 0.5 * (2.0 * PI * i as f32 / (n - 1) as f32).cos()))
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let bin_hz = rate as f32 / n as f32;
    let power: Vec<f32> = (0..n / 2)
        // Scaled so a full-scale sine reads 0 dB (the Hann window halves the amplitude).
        .map(|k| (re[k] * re[k] + im[k] * im[k]) / (n as f32 * n as f32) * 16.0)
        .collect();
    let (lo, hi) = (20f32.log10(), 20_000f32.log10());
    (0..bands)
        .map(|b| {
            let f0 = 10f32.powf(lo + (hi - lo) * b as f32 / bands as f32);
            let f1 = 10f32.powf(lo + (hi - lo) * (b + 1) as f32 / bands as f32);
            let k0 = ((f0 / bin_hz) as usize).min(power.len() - 1);
            let k1 = ((f1 / bin_hz).ceil() as usize).clamp(k0 + 1, power.len());
            // The strongest bin in the band: low bands span less than one bin and would
            // otherwise flicker between bins.
            let peak = power[k0..k1].iter().copied().fold(0.0f32, f32::max);
            10.0 * (peak + 1e-12).log10()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lands_in_its_band() {
        let rate = 48_000;
        let samples: Vec<f32> = (0..WINDOW)
            .map(|i| (2.0 * PI * 1000.0 * i as f32 / rate as f32).sin() * 0.5)
            .collect();
        let levels = bands(&samples, rate, 60);
        let loudest = levels
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap();
        // 1 kHz sits at log(1000/20)/log(1000) ≈ 57% of the way across.
        let expected = (60.0 * (1000f32 / 20.0).log10() / 3.0) as usize;
        assert!(loudest.abs_diff(expected) <= 1, "{loudest} vs {expected}");
        assert!(levels[loudest] > -12.0, "a half-scale sine is about −6 dB");
        assert!(levels[5] < -60.0, "nothing at 30 Hz");
    }
}
