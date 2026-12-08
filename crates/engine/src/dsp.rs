//! Signal processing: the equalizer, the resampler and ReplayGain. Nothing here runs unless it
//! is needed: with the equalizer off, no resampling and ReplayGain off, samples pass untouched.

use std::f64::consts::PI;

use crate::output::MAX_CHANNELS;

// Equalizer ---------------------------------------------------------------------------------

/// Centre frequencies of the ten bands, in hertz.
pub const EQ_BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
/// How far a band can go up or down, in decibels.
pub const EQ_RANGE_DB: f32 = 12.0;

/// Where the bass boost shelf turns, in hertz.
pub const BASS_BOOST_HZ: f32 = 105.0;
/// The most the bass boost can add, in decibels.
pub const BASS_BOOST_MAX_DB: f32 = 12.0;
/// The output gain's range, in decibels.
pub const GAIN_RANGE_DB: (f32, f32) = (-12.0, 6.0);

/// How many filters the advanced (parametric) view can have.
pub const MAX_FILTERS: usize = 10;

/// The shape of one parametric filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterKind {
    #[default]
    Peak,
    LowShelf,
    HighShelf,
}

/// One filter of the advanced view: shape, centre (or corner) frequency, gain and width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamFilter {
    pub kind: FilterKind,
    pub frequency: f32,
    pub gain: f32,
    pub q: f32,
}

impl Default for ParamFilter {
    fn default() -> Self {
        Self {
            kind: FilterKind::Peak,
            frequency: 1_000.0,
            gain: 0.0,
            q: 1.0,
        }
    }
}

impl ParamFilter {
    fn biquad(&self, sample_rate: f32) -> Biquad {
        let frequency = self.frequency.clamp(10.0, sample_rate * 0.49);
        let q = self.q.clamp(0.1, 20.0);
        match self.kind {
            FilterKind::Peak => Biquad::peaking(frequency, self.gain, q, sample_rate),
            FilterKind::LowShelf => Biquad::shelf(frequency, self.gain, q, sample_rate, false),
            FilterKind::HighShelf => Biquad::shelf(frequency, self.gain, q, sample_rate, true),
        }
    }
}

/// What the user set: on or off, the simple view's bands or the advanced view's filters, the
/// bass boost and the output gain, all in decibels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqSettings {
    pub enabled: bool,
    pub gains: [f32; 10],
    /// A low shelf under ~100 Hz; 0 is off.
    pub bass_boost: f32,
    /// Added after everything, on top of the automatic preamp.
    pub gain_db: f32,
    /// Use the parametric filters instead of the ten bands.
    pub advanced: bool,
    pub filters: [ParamFilter; MAX_FILTERS],
    pub filter_count: usize,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            gains: [0.0; 10],
            bass_boost: 0.0,
            gain_db: 0.0,
            advanced: false,
            filters: [ParamFilter::default(); MAX_FILTERS],
            filter_count: 0,
        }
    }
}

impl EqSettings {
    /// True when the equalizer would change the sound.
    pub fn is_active(&self) -> bool {
        self.enabled && (!self.filters(48_000.0).is_empty() || self.gain_db.abs() > 0.01)
    }

    /// The advanced view's filters in use.
    pub fn param_filters(&self) -> &[ParamFilter] {
        &self.filters[..self.filter_count.min(MAX_FILTERS)]
    }

    /// The filters for a stream at `sample_rate`.
    fn filters(&self, sample_rate: f32) -> Vec<Biquad> {
        let mut filters: Vec<Biquad> = if self.advanced {
            self.param_filters()
                .iter()
                .filter(|f| f.gain.abs() > 0.01 && f.frequency < sample_rate / 2.0)
                .map(|f| f.biquad(sample_rate))
                .collect()
        } else {
            EQ_BANDS
                .iter()
                .zip(self.gains)
                .filter(|(band, gain)| gain.abs() > 0.01 && **band < sample_rate / 2.0)
                .map(|(band, gain)| Biquad::peaking(*band, gain, EQ_Q, sample_rate))
                .collect()
        };
        if self.bass_boost > 0.01 {
            filters.push(Biquad::low_shelf(
                BASS_BOOST_HZ,
                self.bass_boost.min(BASS_BOOST_MAX_DB),
                sample_rate,
            ));
        }
        filters
    }

    /// The response of the filters alone at `frequency`, in decibels.
    pub fn curve_db(&self, frequency: f32, sample_rate: f32) -> f32 {
        self.filters(sample_rate)
            .iter()
            .map(|f| f.magnitude_db(frequency, sample_rate))
            .sum()
    }

    /// The automatic preamp: down by the highest point of the curve, so no boost can clip.
    pub fn preamp_db(&self) -> f32 {
        let filters = self.filters(48_000.0);
        if filters.is_empty() {
            return 0.0;
        }
        let peak = (0..=200)
            .map(|i| {
                let f = 20.0 * 1000f32.powf(i as f32 / 200.0);
                filters
                    .iter()
                    .map(|c| c.magnitude_db(f, 48_000.0))
                    .sum::<f32>()
            })
            .fold(0.0_f32, f32::max);
        -peak
    }

    /// Preamp and output gain together, in decibels.
    pub fn level_db(&self) -> f32 {
        self.preamp_db() + self.gain_db
    }

    /// The combined response at `frequency`, in decibels (preamp and gain included).
    pub fn response_db(&self, frequency: f32, sample_rate: f32) -> f32 {
        self.level_db() + self.curve_db(frequency, sample_rate)
    }
}

/// One octave wide, the usual width for a ten-band graphic equalizer.
const EQ_Q: f32 = 1.41;

/// A second-order filter (RBJ cookbook), transposed direct form II.
#[derive(Debug, Clone, Copy, Default)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Biquad {
    pub fn peaking(frequency: f32, gain_db: f32, q: f32, sample_rate: f32) -> Self {
        let a = 10f64.powf(f64::from(gain_db) / 40.0);
        let w0 = 2.0 * PI * f64::from(frequency) / f64::from(sample_rate);
        let alpha = w0.sin() / (2.0 * f64::from(q));
        let cos = w0.cos();
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    /// A low or high shelf with quality `q` (RBJ cookbook; AutoEq's shelves use Q too).
    pub fn shelf(frequency: f32, gain_db: f32, q: f32, sample_rate: f32, high: bool) -> Self {
        let a = 10f64.powf(f64::from(gain_db) / 40.0);
        let w0 = 2.0 * PI * f64::from(frequency) / f64::from(sample_rate);
        let cos = w0.cos();
        let alpha = w0.sin() / (2.0 * f64::from(q));
        let sq = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = if high {
            (
                a * ((a + 1.0) + (a - 1.0) * cos + sq),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - sq),
                (a + 1.0) - (a - 1.0) * cos + sq,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - sq,
            )
        } else {
            (
                a * ((a + 1.0) - (a - 1.0) * cos + sq),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - sq),
                (a + 1.0) + (a - 1.0) * cos + sq,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - sq,
            )
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    /// A filter that leaves the sound as it is.
    pub const IDENTITY: Biquad = Biquad {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// A low shelf with slope 1 (RBJ cookbook).
    pub fn low_shelf(frequency: f32, gain_db: f32, sample_rate: f32) -> Self {
        let a = 10f64.powf(f64::from(gain_db) / 40.0);
        let w0 = 2.0 * PI * f64::from(frequency) / f64::from(sample_rate);
        let cos = w0.cos();
        let alpha = w0.sin() / 2.0 * std::f64::consts::SQRT_2;
        let sq = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos + sq;
        Self {
            b0: a * ((a + 1.0) - (a - 1.0) * cos + sq) / a0,
            b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cos) / a0,
            b2: a * ((a + 1.0) - (a - 1.0) * cos - sq) / a0,
            a1: -2.0 * ((a - 1.0) + (a + 1.0) * cos) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cos - sq) / a0,
        }
    }

    fn magnitude_db(&self, frequency: f32, sample_rate: f32) -> f32 {
        let w = 2.0 * PI * f64::from(frequency) / f64::from(sample_rate);
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = -(self.b1 * s1 + self.b2 * s2);
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = -(self.a1 * s1 + self.a2 * s2);
        let num = num_re * num_re + num_im * num_im;
        let den = den_re * den_re + den_im * den_im;
        (10.0 * (num / den).log10()) as f32
    }
}

/// Filter slots in the running equalizer: every band or filter, plus the bass boost.
const SLOTS: usize = MAX_FILTERS + 1;
/// How quickly a change is reached: about 30 ms to get most of the way there.
const GLIDE: f64 = 0.0015;

/// The running state of the equalizer for one stream: a fixed chain of filter slots per
/// channel. A new setting is not applied at once: every slot glides from its current
/// coefficients to the new ones over a few tens of milliseconds, and the filters keep their
/// state, so moving a slider while the music plays never clicks or crackles.
pub struct Equalizer {
    channels: usize,
    current: [Biquad; SLOTS],
    target: [Biquad; SLOTS],
    /// Two state values per slot and channel.
    state: Vec<[f64; 2]>,
    level: f64,
    target_level: f64,
    /// The chain does something (or is still gliding back to nothing).
    active: bool,
    sample_rate: f32,
}

impl Equalizer {
    pub fn new(settings: &EqSettings, channels: usize, sample_rate: u32) -> Self {
        let mut eq = Self {
            channels,
            current: [Biquad::IDENTITY; SLOTS],
            target: [Biquad::IDENTITY; SLOTS],
            state: vec![[0.0; 2]; SLOTS * channels],
            level: 1.0,
            target_level: 1.0,
            active: false,
            sample_rate: sample_rate as f32,
        };
        eq.retarget(settings);
        eq.current = eq.target;
        eq.level = eq.target_level;
        eq.active = !(eq.target.iter().all(Biquad::is_identity) && (eq.level - 1.0).abs() < 1e-9);
        eq
    }

    /// Takes a new setting, reached gradually.
    pub fn retarget(&mut self, settings: &EqSettings) {
        let mut target = [Biquad::IDENTITY; SLOTS];
        let mut level = 1.0;
        if settings.is_active() {
            for (slot, filter) in target.iter_mut().zip(settings.filters(self.sample_rate)) {
                *slot = filter;
            }
            level = 10f64.powf(f64::from(settings.level_db()) / 20.0);
        }
        self.target = target;
        self.target_level = level;
        self.active = true;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    fn settled(&self) -> bool {
        (self.level - self.target_level).abs() < 1e-6
            && self
                .current
                .iter()
                .zip(&self.target)
                .all(|(c, t)| c.close_to(t))
    }

    /// Processes one interleaved frame in place.
    pub fn process_frame(&mut self, frame: &mut [f32]) {
        if !self.active {
            return;
        }
        // Glide towards the target.
        for (c, t) in self.current.iter_mut().zip(&self.target) {
            c.approach(t, GLIDE);
        }
        self.level += (self.target_level - self.level) * GLIDE;
        for (channel, sample) in frame.iter_mut().enumerate().take(self.channels) {
            let mut x = f64::from(*sample) * self.level;
            for (k, f) in self.current.iter().enumerate() {
                if f.is_identity() {
                    continue;
                }
                let s = &mut self.state[k * self.channels + channel];
                let y = f.b0 * x + s[0];
                s[0] = f.b1 * x - f.a1 * y + s[1];
                s[1] = f.b2 * x - f.a2 * y;
                x = y;
            }
            *sample = x as f32;
        }
        // Nothing left to do: stop spending time on it.
        if self.settled()
            && (self.level - 1.0).abs() < 1e-9
            && self.target.iter().all(Biquad::is_identity)
        {
            self.current = self.target;
            self.level = 1.0;
            self.active = false;
            self.state.iter_mut().for_each(|s| *s = [0.0; 2]);
        }
    }
}

impl Biquad {
    fn is_identity(&self) -> bool {
        self.close_to(&Biquad::IDENTITY)
    }

    fn close_to(&self, other: &Biquad) -> bool {
        (self.b0 - other.b0).abs() < 1e-7
            && (self.b1 - other.b1).abs() < 1e-7
            && (self.b2 - other.b2).abs() < 1e-7
            && (self.a1 - other.a1).abs() < 1e-7
            && (self.a2 - other.a2).abs() < 1e-7
    }

    fn approach(&mut self, target: &Biquad, step: f64) {
        if self.close_to(target) {
            *self = *target;
            return;
        }
        self.b0 += (target.b0 - self.b0) * step;
        self.b1 += (target.b1 - self.b1) * step;
        self.b2 += (target.b2 - self.b2) * step;
        self.a1 += (target.a1 - self.a1) * step;
        self.a2 += (target.a2 - self.a2) * step;
    }
}

// Resampler ---------------------------------------------------------------------------------

/// Taps on each side of the interpolation point.
const HALF_TAPS: usize = 24;
/// How finely the filter is tabulated between two input samples.
const PHASES: usize = 256;

/// A windowed-sinc resampler for a fixed pair of rates. It is used only when the output
/// cannot run at the track's own rate; then it converts with a steep low-pass, far cleaner than
/// the linear interpolation of most system mixers.
pub struct Resampler {
    channels: usize,
    /// Input samples per output sample.
    step: f64,
    /// Position of the next output sample, in input samples from the start of `history`.
    position: f64,
    /// Input not yet fully used, interleaved; starts with `HALF_TAPS` frames of silence.
    history: Vec<f32>,
    /// The filter, tabulated: `PHASES + 1` rows of `2 * HALF_TAPS` taps.
    table: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32, channels: usize) -> Self {
        let step = f64::from(from) / f64::from(to);
        // Below both Nyquist frequencies, with a little room for the transition band.
        let cutoff = 0.95 * (f64::from(to) / f64::from(from)).min(1.0);
        let taps = 2 * HALF_TAPS;
        let mut table = vec![0.0f32; (PHASES + 1) * taps];
        let beta = 8.6;
        let bessel = |x: f64| {
            // Modified Bessel function of the first kind, order zero.
            let mut sum = 1.0;
            let mut term = 1.0;
            let mut k = 1.0;
            while term > 1e-12 * sum {
                term *= (x / (2.0 * k)).powi(2);
                sum += term;
                k += 1.0;
            }
            sum
        };
        let norm = bessel(beta);
        for phase in 0..=PHASES {
            let frac = phase as f64 / PHASES as f64;
            for t in 0..taps {
                // Distance from the interpolation point to tap `t`.
                let x = t as f64 - (HALF_TAPS as f64 - 1.0) - frac;
                let sinc = if x.abs() < 1e-9 {
                    cutoff
                } else {
                    (PI * cutoff * x).sin() / (PI * x)
                };
                let r = x / HALF_TAPS as f64;
                let window = if r.abs() >= 1.0 {
                    0.0
                } else {
                    bessel(beta * (1.0 - r * r).sqrt()) / norm
                };
                table[phase * taps + t] = (sinc * window) as f32;
            }
        }
        Self {
            channels,
            step,
            position: HALF_TAPS as f64,
            history: vec![0.0; HALF_TAPS * channels],
            table,
        }
    }

    /// Converts interleaved `input`, appending to `output`.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        let ch = self.channels;
        self.history.extend_from_slice(input);
        let frames = self.history.len() / ch;
        let taps = 2 * HALF_TAPS;
        // An output sample needs HALF_TAPS frames of input after it.
        while self.position + (HALF_TAPS as f64) < frames as f64 {
            let base = self.position.floor() as usize;
            let frac = self.position - base as f64;
            let phase = frac * PHASES as f64;
            let p0 = phase.floor() as usize;
            let blend = (phase - p0 as f64) as f32;
            let row0 = &self.table[p0 * taps..(p0 + 1) * taps];
            let row1 = &self.table[(p0 + 1) * taps..(p0 + 2) * taps];
            let first = base + 1 - HALF_TAPS;
            for c in 0..ch {
                let mut acc = 0.0f32;
                for t in 0..taps {
                    let coefficient = row0[t] + (row1[t] - row0[t]) * blend;
                    acc += self.history[(first + t) * ch + c] * coefficient;
                }
                output.push(acc);
            }
            self.position += self.step;
        }
        // Keep only what future output samples still need.
        let keep_from = (self.position.floor() as usize).saturating_sub(HALF_TAPS);
        if keep_from > 0 {
            self.history.drain(..keep_from * ch);
            self.position -= keep_from as f64;
        }
    }
}

// Speed -------------------------------------------------------------------------------------

/// Plays a hair faster or slower (a jam catching up with the others). Works on the audio thread,
/// frame by frame; at normal speed the samples pass untouched, and it goes in and out of the
/// change without a click.
pub struct Varispeed {
    /// The four frames around the point played: it lies between the second and the third.
    around: [[f32; MAX_CHANNELS]; 4],
    /// The last frame played.
    last: [f32; MAX_CHANNELS],
    frac: f64,
    speed: f64,
    active: bool,
    /// Frames of `around` still to play as they are, back at normal speed.
    tail: usize,
}

impl Default for Varispeed {
    fn default() -> Self {
        Self {
            around: [[0.0; MAX_CHANNELS]; 4],
            last: [0.0; MAX_CHANNELS],
            frac: 0.0,
            speed: 1.0,
            active: false,
            tail: 0,
        }
    }
}

impl Varispeed {
    /// Fills `out` (one frame) at `speed`, taking frames from `pop` (false: none ready). Returns
    /// how many it took, or `None` when there were none.
    pub fn frame(
        &mut self,
        speed: f64,
        out: &mut [f32],
        mut pop: impl FnMut(&mut [f32]) -> bool,
    ) -> Option<u64> {
        let ch = out.len();
        let mut taken = 0;
        if self.tail > 0 {
            out.copy_from_slice(&self.around[4 - self.tail][..ch]);
            self.tail -= 1;
            self.last[..ch].copy_from_slice(out);
            return Some(0);
        }
        if !self.active {
            if speed == 1.0 {
                if !pop(out) {
                    return None;
                }
                self.last[..ch].copy_from_slice(out);
                return Some(1);
            }
            self.around[0] = self.last;
            for i in 1..4 {
                if !pop(&mut self.around[i][..ch]) {
                    // The end: what was taken goes out as it is.
                    let got = i - 1;
                    if got == 0 {
                        return None;
                    }
                    self.around.copy_within(1..=got, 4 - got);
                    self.tail = got;
                    out.copy_from_slice(&self.around[4 - got][..ch]);
                    self.last[..ch].copy_from_slice(out);
                    self.tail -= 1;
                    return Some(got as u64);
                }
                taken += 1;
            }
            self.active = true;
            self.frac = 0.0;
        }
        let t = self.frac as f32;
        for (c, sample) in out.iter_mut().enumerate() {
            // A cubic through the four frames (Catmull-Rom).
            let [a, b, d, e] = self.around.map(|f| f[c]);
            *sample = b + 0.5
                * t
                * (d - a + t * (2.0 * a - 5.0 * b + 4.0 * d - e + t * (3.0 * (b - d) + e - a)));
        }
        self.last[..ch].copy_from_slice(out);
        if speed != 1.0 {
            self.speed = speed;
        }
        self.frac += self.speed;
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            self.around.copy_within(1.., 0);
            if !pop(&mut self.around[3][..ch]) {
                // The end: the two frames left go out as they are.
                self.around.copy_within(1..3, 2);
                self.active = false;
                self.tail = 2;
                return Some(taken);
            }
            taken += 1;
        }
        // Back to normal speed as soon as the point falls on a frame (a few ms).
        if speed == 1.0 && self.frac <= (self.speed - 1.0).abs() + 1e-6 {
            self.active = false;
            self.tail = 3;
        }
        Some(taken)
    }
}

// ReplayGain --------------------------------------------------------------------------------

/// Which ReplayGain value to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReplayGain {
    #[default]
    Off,
    Track,
    Album,
}

/// The ReplayGain values written in a file's tags.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GainTags {
    pub track_gain: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain: Option<f32>,
    pub album_peak: Option<f32>,
}

/// "-6.54 dB" → -6.54; "0.987" → 0.987.
pub fn parse_gain_value(text: &str) -> Option<f32> {
    let text = text.trim();
    let number = text
        .strip_suffix("dB")
        .or_else(|| text.strip_suffix("db"))
        .unwrap_or(text)
        .trim()
        .replace(',', ".");
    number.parse().ok()
}

impl GainTags {
    /// The linear gain to apply, never so much that the peak would clip.
    pub fn factor(&self, mode: ReplayGain) -> f32 {
        let (gain, peak) = match mode {
            ReplayGain::Off => return 1.0,
            ReplayGain::Track => (
                self.track_gain.or(self.album_gain),
                self.track_peak.or(self.album_peak),
            ),
            ReplayGain::Album => (
                self.album_gain.or(self.track_gain),
                self.album_peak.or(self.track_peak),
            ),
        };
        let Some(gain) = gain else {
            return 1.0;
        };
        let factor = 10f32.powf(gain / 20.0);
        match peak {
            Some(peak) if peak > 0.0 => factor.min(1.0 / peak),
            _ => factor,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, freq: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn a_change_of_speed_takes_the_right_frames_without_clicks() {
        for speed in [0.995, 1.005] {
            let mut v = Varispeed::default();
            let mut n = 0u32;
            let mut pop = |f: &mut [f32]| {
                f.fill((n as f32 * 0.05).sin());
                n += 1;
                true
            };
            let (mut out, mut previous) = ([0.0f32; 2], 0.0f32);
            let mut taken = 0;
            for i in 0..48_000 {
                // Normal, then nudged for half a second, then normal again.
                let now = if (12_000..36_000).contains(&i) {
                    speed
                } else {
                    1.0
                };
                taken += v.frame(now, &mut out, &mut pop).unwrap();
                assert!((out[0] - previous).abs() < 0.055, "a click at {i}");
                previous = out[0];
            }
            let expected = 48_000.0 + 24_000.0 * (speed - 1.0);
            assert!(
                (taken as f64 - expected).abs() < 6.0,
                "{taken} for {expected}"
            );
        }
    }

    #[test]
    fn at_normal_speed_nothing_changes_and_the_end_is_heard() {
        let mut left = vec![0.4f32, 0.3, 0.2, 0.1];
        let mut v = Varispeed::default();
        let mut out = [0.0f32; 1];
        let mut pop = |f: &mut [f32]| left.pop().map(|x| f.fill(x)).is_some();
        assert_eq!(v.frame(1.0, &mut out, &mut pop), Some(1));
        assert_eq!(out, [0.1]);
        // Nudged with three frames left: they all come out, then silence.
        let mut heard = 0;
        while v.frame(1.005, &mut out, &mut pop).is_some() {
            heard += 1;
            assert!(heard < 10);
        }
        assert_eq!(heard, 3);
    }

    #[test]
    fn flat_or_disabled_equalizer_leaves_samples_untouched() {
        let mut eq = Equalizer::new(&EqSettings::default(), 2, 44_100);
        let mut frame = [0.25, -0.5];
        eq.process_frame(&mut frame);
        assert_eq!(frame, [0.25, -0.5]);
        let flat = EqSettings {
            enabled: true,
            ..EqSettings::default()
        };
        assert!(!Equalizer::new(&flat, 2, 44_100).is_active());
    }

    #[test]
    fn a_band_boosts_its_frequency_and_the_preamp_prevents_clipping() {
        let mut settings = EqSettings {
            enabled: true,
            ..EqSettings::default()
        };
        settings.gains[5] = 6.0; // 1 kHz
        assert!((settings.preamp_db() + 6.0).abs() < 0.05);
        // At the band the boost and the preamp cancel out; far away only the preamp is left.
        assert!(settings.response_db(1_000.0, 48_000.0).abs() < 0.3);
        assert!((settings.response_db(60.0, 48_000.0) + 6.0).abs() < 0.3);
        let mut eq = Equalizer::new(&settings, 1, 48_000);
        let mut tone = sine(48_000, 1_000.0, 48_000);
        for sample in &mut tone {
            let mut frame = [*sample];
            eq.process_frame(&mut frame);
            *sample = frame[0];
        }
        let level = rms(&tone[24_000..]);
        assert!(
            (level - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.03,
            "{level}"
        );
    }

    #[test]
    fn changes_glide_without_jumps() {
        let mut settings = EqSettings {
            enabled: true,
            ..EqSettings::default()
        };
        settings.gains[3] = 9.0;
        let mut eq = Equalizer::new(&EqSettings::default(), 1, 48_000);
        let tone = sine(48_000, 250.0, 9_600);
        let mut out = Vec::new();
        for (i, sample) in tone.iter().enumerate() {
            if i == 2_400 {
                eq.retarget(&settings);
            }
            let mut frame = [*sample];
            eq.process_frame(&mut frame);
            out.push(frame[0]);
        }
        // No sample-to-sample jump bigger than the tone itself makes.
        let max_step = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        let tone_step = 2.0 * std::f32::consts::PI * 250.0 / 48_000.0;
        assert!(max_step < tone_step * 1.6, "{max_step}");
    }

    #[test]
    fn parametric_filters_shape_the_curve() {
        let mut settings = EqSettings {
            enabled: true,
            advanced: true,
            filter_count: 2,
            ..EqSettings::default()
        };
        settings.filters[0] = ParamFilter {
            kind: FilterKind::LowShelf,
            frequency: 105.0,
            gain: 6.0,
            q: 0.7,
        };
        settings.filters[1] = ParamFilter {
            kind: FilterKind::HighShelf,
            frequency: 8_000.0,
            gain: -4.0,
            q: 0.7,
        };
        assert!((settings.curve_db(30.0, 48_000.0) - 6.0).abs() < 0.6);
        assert!((settings.curve_db(18_000.0, 48_000.0) + 4.0).abs() < 0.6);
        assert!(settings.curve_db(1_000.0, 48_000.0).abs() < 0.5);
    }

    #[test]
    fn bass_boost_lifts_the_lows_and_gain_moves_everything() {
        let settings = EqSettings {
            enabled: true,
            bass_boost: 6.0,
            ..EqSettings::default()
        };
        assert!((settings.curve_db(30.0, 48_000.0) - 6.0).abs() < 0.5);
        assert!(settings.curve_db(2_000.0, 48_000.0).abs() < 0.2);
        // Normalised: the boosted lows sit at 0 dB, the rest goes down.
        assert!(settings.response_db(30.0, 48_000.0).abs() < 0.5);
        let louder = EqSettings {
            gain_db: 3.0,
            ..settings
        };
        assert!(
            (louder.response_db(2_000.0, 48_000.0) - settings.response_db(2_000.0, 48_000.0) - 3.0)
                .abs()
                < 0.01
        );
        assert!(louder.is_active());
    }

    #[test]
    fn resampler_keeps_a_tone_and_converts_the_length() {
        let input = sine(44_100, 1_000.0, 44_100);
        let mut resampler = Resampler::new(44_100, 48_000, 1);
        let mut out = Vec::new();
        for chunk in input.chunks(1_000) {
            resampler.process(chunk, &mut out);
        }
        let expected = 48_000.0;
        assert!((out.len() as f32 - expected).abs() < 100.0, "{}", out.len());
        let level = rms(&out[4_800..40_000]);
        assert!(
            (level - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01,
            "{level}"
        );
        // Same frequency: count zero crossings over one second of output.
        let crossings = out[..48_000 - 100]
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        assert!((crossings as i32 - 1_000).abs() <= 3, "{crossings}");
    }

    #[test]
    fn replaygain_reads_tags_and_avoids_clipping() {
        assert_eq!(parse_gain_value("-6.54 dB"), Some(-6.54));
        assert_eq!(parse_gain_value(" +2,5 dB"), Some(2.5));
        assert_eq!(parse_gain_value("0.988"), Some(0.988));
        let tags = GainTags {
            track_gain: Some(-6.0),
            track_peak: Some(0.9),
            album_gain: Some(6.0),
            album_peak: Some(0.9),
        };
        assert_eq!(tags.factor(ReplayGain::Off), 1.0);
        assert!((tags.factor(ReplayGain::Track) - 0.501).abs() < 0.01);
        // +6 dB would push a 0.9 peak over 1: limited to 1 / 0.9.
        assert!((tags.factor(ReplayGain::Album) - 1.111).abs() < 0.01);
    }
}
