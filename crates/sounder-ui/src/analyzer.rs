//! The analysis of the spectrum analyzer device: two spectra with averages and the highest levels,
//! and the levels of the last seconds for a spectrogram.
//!
//! The analyzer takes the stereo frames of the engine and makes one FFT for both sides each
//! [`HOP_SECONDS`]. All memory has a fixed size. The curves are powers: only a picture makes
//! levels in dB from them.

use std::sync::atomic::{AtomicU64, Ordering};

use sounder_dsp::SmallLevel;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::spectrogram::LogRows;

/// The time between two analyses in seconds at 48 kHz: 1024 frames.
pub const HOP_SECONDS: f32 = 1_024.0 / 48_000.0;

/// The places over the frequency of a line of the spectrogram: from 20 Hz to 20 kHz.
pub const LINE_PLACES: usize = 512;

/// The lines that the spectrogram keeps: about 8.5 s.
pub const LINES: usize = 400;

/// The lowest level in dB. Silence shows this level.
pub const FLOOR_DB: f32 = -120.0;

/// The fall speed of the peaks in dB for each second.
const FALL_DB_PER_SECOND: f32 = 48.0;

/// The power under which a frame counts as silence (-100 dB).
const SILENT_POWER: f32 = 1e-10;

/// The two signals that an analyzer shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signals {
    /// The mean of both sides, and nothing.
    Sum,
    /// The left and the right side.
    Sides,
    /// The half of the sum and the half of the difference of the sides.
    MidSide,
}

/// The values that the analysis depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setup {
    /// The sample rate in Hz.
    pub rate: f32,
    /// The frames of one FFT at 48 kHz: a power of two. High sample rates take more.
    pub size: usize,
    /// The two signals.
    pub signals: Signals,
    /// The time of the average in seconds, or `None` for peaks that fall slowly.
    pub average: Option<f32>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            rate: 48_000.0,
            size: 2_048,
            signals: Signals::Sum,
            average: None,
        }
    }
}

impl Setup {
    /// How many times more frames the sample rate needs for the same width of a band.
    fn factor(&self) -> usize {
        ((self.rate / 48_000.0).round() as usize)
            .max(1)
            .next_power_of_two()
    }

    /// The frames of one FFT.
    fn frames(&self) -> usize {
        self.size * self.factor()
    }

    /// The frames between two analyses.
    fn hop(&self) -> usize {
        1_024 * self.factor()
    }
}

/// The spectrum of one signal: the power of each frequency band from 0 Hz to the Nyquist
/// frequency. A full-scale sine has the power 1.
#[derive(Debug, Clone, Default)]
pub struct Curve {
    powers: Vec<f32>,
    /// The width of a band in Hz.
    band_hz: f32,
}

/// Give a power in dB, at least [`FLOOR_DB`].
fn db_of(power: f32) -> f32 {
    (10.0 * power.max(1e-12).log10()).max(FLOOR_DB)
}

impl Curve {
    fn new(bands: usize, band_hz: f32) -> Self {
        Self {
            powers: vec![0.0; bands],
            band_hz,
        }
    }

    /// Give the level in dB at a frequency in Hz: the highest one from `hz` to `hz * width`. Between
    /// two bands it gives a level between theirs.
    pub fn level_at(&self, hz: f32, width: f32) -> f32 {
        if self.powers.len() < 2 {
            return FLOOR_DB;
        }
        let last = self.powers.len() - 1;
        let place = (hz / self.band_hz).clamp(0.0, last as f32);
        let end = (place * width.max(1.0)).min(last as f32);
        let (first, final_band) = (place.ceil() as usize, end.floor() as usize);
        if first <= final_band {
            let bands = &self.powers[first..=final_band];
            return db_of(bands.iter().fold(0.0, |high: f32, power| high.max(*power)));
        }
        let low = (place as usize).min(last - 1);
        let part = place - low as f32;
        let [a, b] = [self.powers[low], self.powers[low + 1]].map(db_of);
        a + (b - a) * part
    }

    /// Give the frequency in Hz and the level in dB of the highest peak over 20 Hz, or `None` for
    /// silence. The frequency is exact to a part of a band.
    pub fn peak(&self) -> Option<(f32, f32)> {
        let from = (20.0 / self.band_hz).ceil() as usize;
        let bands = self.powers.iter().enumerate().skip(from.max(1));
        let (band, power) = bands.max_by(|a, b| a.1.total_cmp(b.1))?;
        if *power < SILENT_POWER || band + 1 >= self.powers.len() {
            return None;
        }
        let [a, b, c] = [band - 1, band, band + 1].map(|band| db_of(self.powers[band]));
        let curve = a - 2.0 * b + c;
        let shift = if curve < -1e-6 {
            (0.5 * (a - c) / curve).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let db = b - 0.25 * (a - c) * shift;
        Some(((band as f32 + shift) * self.band_hz, db))
    }

    /// Take the higher power of each band.
    fn hold(&mut self, other: &Self) {
        for (power, other) in self.powers.iter_mut().zip(&other.powers) {
            *power = power.max(*other);
        }
    }
}

/// The analyzer of the frames of one device. See the module documentation.
#[derive(Debug, Clone)]
pub struct Analyzer {
    id: u64,
    setup: Setup,
    /// The last frames, the oldest one at `next`.
    frames: Vec<[f32; 2]>,
    next: usize,
    /// The frames until the next analysis.
    wait: usize,
    window: Vec<f32>,
    fft: Fft,
    /// The memory of the FFT.
    work: [Vec<f32>; 2],
    curves: [Curve; 2],
    held: [Curve; 2],
    rows: LogRows,
    /// The higher power of both signals now, and its places on a line.
    loudest: Vec<f32>,
    places: Vec<f32>,
    /// The levels of the last lines: line `n` is at `n % LINES`.
    lines: Vec<SmallLevel>,
    count: u64,
    /// The number of analyses since the last sound.
    silent: usize,
    /// Tells if the picture stands still.
    pub is_frozen: bool,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new(Setup::default())
    }
}

impl Analyzer {
    /// Make an analyzer without a sound.
    pub fn new(setup: Setup) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let size = setup.frames();
        let band_hz = setup.rate / size as f32;
        let curves = || [(); 2].map(|()| Curve::new(size / 2 + 1, band_hz));
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            setup,
            frames: vec![[0.0; 2]; size],
            next: 0,
            wait: setup.hop(),
            window: hann(size),
            fft: Fft::new(size),
            work: [vec![0.0; size], vec![0.0; size]],
            curves: curves(),
            held: curves(),
            rows: LogRows::new(f64::from(setup.rate), size, LINE_PLACES),
            loudest: vec![0.0; size / 2 + 1],
            places: vec![0.0; LINE_PLACES],
            lines: vec![SmallLevel::SILENCE; LINES * LINE_PLACES],
            count: 0,
            silent: usize::MAX,
            is_frozen: false,
        }
    }

    /// Take new values. The spectrogram stays if the sample rate does. Other signals or another
    /// length start the curves again.
    pub fn set_up(&mut self, setup: Setup) {
        let old = self.setup;
        if (old.rate, old.size) != (setup.rate, setup.size) {
            let mut new = Self::new(setup);
            if old.rate == setup.rate {
                std::mem::swap(&mut new.lines, &mut self.lines);
                (new.id, new.count, new.silent) = (self.id, self.count, self.silent);
            }
            new.is_frozen = self.is_frozen;
            *self = new;
        } else if old.signals != setup.signals {
            for curve in self.curves.iter_mut().chain(&mut self.held) {
                curve.powers.fill(0.0);
            }
        }
        self.setup = setup;
    }

    /// The values of now.
    pub fn setup(&self) -> Setup {
        self.setup
    }

    /// Add new frames and analyze them. A frozen analyzer drops them.
    pub fn push(&mut self, frames: &[[f32; 2]]) {
        if self.is_frozen {
            return;
        }
        let mut rest = frames;
        while !rest.is_empty() {
            let run = self.wait.min(self.frames.len() - self.next).min(rest.len());
            let (now, later) = rest.split_at(run);
            self.frames[self.next..self.next + run].copy_from_slice(now);
            self.next = (self.next + run) % self.frames.len();
            self.wait -= run;
            if self.wait == 0 {
                self.wait = self.setup.hop();
                self.analyze();
            }
            rest = later;
        }
    }

    /// Analyze the last frames.
    fn analyze(&mut self) {
        let [re, im] = &mut self.work;
        let (newer, older) = self.frames.split_at(self.next);
        let mut energy = 0.0;
        for (n, frame) in older.iter().chain(newer).enumerate() {
            re[n] = frame[0] * self.window[n];
            im[n] = frame[1] * self.window[n];
            energy += re[n] * re[n] + im[n] * im[n];
        }
        let size = self.frames.len();
        if energy <= SILENT_POWER * size as f32 {
            self.silent = self.silent.saturating_add(1);
        } else {
            self.silent = 0;
        }
        self.fft.forward(re, im);
        // The Hann window has the mean 0.5: a full-scale sine gives |X| = N / 4. The two sides
        // come out of the one FFT with a factor of 2, and the mean of them with one more.
        let (sides, mean) = ((2.0 / size as f32).powi(2), (1.0 / size as f32).powi(2));
        let seconds = self.setup.hop() as f32 / self.setup.rate;
        let keep = match self.setup.average {
            Some(average) => (-seconds / average).exp(),
            None => 10.0_f32.powf(-FALL_DB_PER_SECOND * seconds / 10.0),
        };
        let [first, second] = &mut self.curves;
        for band in 0..first.powers.len() {
            let other = (size - band) % size;
            let (a, b) = ((re[band], im[band]), (re[other], im[other]));
            // The left side is the even part, the right side the odd one.
            let left = (a.0 + b.0, a.1 - b.1);
            let right = (a.1 + b.1, b.0 - a.0);
            let power = |x: (f32, f32)| x.0 * x.0 + x.1 * x.1;
            let middle = || mean * power((left.0 + right.0, left.1 + right.1));
            let now = match self.setup.signals {
                Signals::Sum => [middle(), 0.0],
                Signals::Sides => [sides * power(left), sides * power(right)],
                Signals::MidSide => [middle(), mean * power((left.0 - right.0, left.1 - right.1))],
            };
            self.loudest[band] = now[0].max(now[1]);
            for (shown, now) in [&mut first.powers[band], &mut second.powers[band]]
                .into_iter()
                .zip(now)
            {
                *shown = if self.setup.average.is_some() {
                    now + (*shown - now) * keep
                } else {
                    now.max(*shown * keep)
                };
            }
        }
        for (held, curve) in self.held.iter_mut().zip(&self.curves) {
            held.hold(curve);
        }
        self.rows.fill(&self.loudest, &mut self.places);
        let line = (self.count % LINES as u64) as usize * LINE_PLACES;
        let levels = &mut self.lines[line..line + LINE_PLACES];
        for (level, power) in levels.iter_mut().zip(&self.places) {
            *level = SmallLevel::of_peak(power.sqrt());
        }
        self.count += 1;
    }

    /// The spectra of both signals. The second one of [`Signals::Sum`] is silent.
    pub fn curves(&self) -> &[Curve; 2] {
        &self.curves
    }

    /// The highest levels of both spectra since [`Self::clear_held`].
    pub fn held(&self) -> &[Curve; 2] {
        &self.held
    }

    /// Start the highest levels again.
    pub fn clear_held(&mut self) {
        self.held.clone_from(&self.curves);
    }

    /// The number of this spectrogram: a picture of another one starts again.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The time between two lines of the spectrogram in seconds.
    pub fn line_seconds(&self) -> f32 {
        self.setup.hop() as f32 / self.setup.rate
    }

    /// The number of lines of the spectrogram since the start.
    pub fn line_count(&self) -> u64 {
        self.count
    }

    /// Give the levels of line `line` of the spectrogram, from 20 Hz to 20 kHz. Only the last
    /// [`LINES`] lines are there: an older one gives a newer one.
    pub fn line(&self, line: u64) -> &[SmallLevel] {
        let start = (line % LINES as u64) as usize * LINE_PLACES;
        &self.lines[start..start + LINE_PLACES]
    }

    /// Tell if the picture changes with the next frames: a sound was there a short time ago, or it
    /// is still in the spectrogram.
    pub fn moves(&self, has_lines: bool) -> bool {
        // The time in which a slow average or a peak falls out of the picture.
        let falls = (self.setup.average.unwrap_or(0.0) * 14.0).max(2.5) / HOP_SECONDS;
        let limit = if has_lines {
            LINES.max(falls as usize)
        } else {
            falls as usize
        };
        !self.is_frozen && self.silent < limit
    }
}

#[cfg(test)]
mod tests;
