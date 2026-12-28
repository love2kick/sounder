//! The pictures of a file over its frequencies and its loudness.

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::spectrogram::full_scale_db;

use super::bands::{HOP, STEP_SECONDS, lufs, spectrum_pass};
use super::plot::{
    Axis, Frame, LEGEND_WIDTH, Legend, STRIP_GAP, note_names, panel_columns, plot_frame,
};
use super::{FFT_SIZE, Hearing, LOCATOR, LOG_BINS, SCALE, stereo};
use crate::mcp::pictures::{self, Canvas, GRID, Rgb, TEXT};

/// The dB range of the colors of the spectrogram.
const SPECTROGRAM_RANGE_DB: f32 = 80.0;

/// The difference in dB that has the full color in a difference picture.
pub(super) const DIFFERENCE_RANGE_DB: f32 = 12.0;

/// The frequency range of the low-end picture in Hz, on a linear axis.
pub(super) const LOW_VIEW_HZ: (f64, f64) = (20.0, 300.0);

/// The dB range of the colors of the low-end picture.
const LOW_RANGE_DB: f32 = 60.0;

/// The bin width of the low-end spectrum in Hz at most: about a semitone
/// at 100 Hz, with frames of about 170 ms.
const LOW_BIN_HZ: f64 = 6.0;

/// The loudness at the bottom of the loudness picture, in LUFS.
pub(super) const LOUDNESS_FLOOR: f64 = -48.0;

/// The power of the mid signal in the low bins of frames of
/// [`LOW_BIN_HZ`] or less: one frame for each frame of the spectrogram,
/// with the same center.
struct LowFrames {
    /// The FFT size.
    size: usize,
    /// The width of one bin in Hz.
    bin_hz: f64,
    /// The power of the bins from 0 to above [`LOW_VIEW_HZ`] of each frame.
    frames: Vec<Vec<f32>>,
}

impl LowFrames {
    /// Make the low frames of a stereo signal with `count` frames.
    fn new(left: &[f32], right: &[f32], rate: f64, count: usize) -> Self {
        let size = ((rate / LOW_BIN_HZ).ceil() as usize).next_power_of_two();
        let bin_hz = rate / size as f64;
        let bins = ((LOW_VIEW_HZ.1 / bin_hz).ceil() as usize + 2).min(size / 2);
        let (fft, window) = (Fft::new(size), hann(size));
        let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
        let frames = (0..count)
            .map(|k| {
                // The same center as frame `k` of the spectrogram.
                let start = (k * HOP + FFT_SIZE / 2) as i64 - (size / 2) as i64;
                for (i, (r, w)) in re.iter_mut().zip(&window).enumerate() {
                    let at = start + i as i64;
                    let x = usize::try_from(at)
                        .ok()
                        .and_then(|at| Some((left.get(at)? + right.get(at)?) / 2.0))
                        .unwrap_or(0.0);
                    *r = x * w;
                }
                im.fill(0.0);
                fft.forward(&mut re, &mut im);
                (0..bins).map(|b| re[b] * re[b] + im[b] * im[b]).collect()
            })
            .collect();
        Self {
            size,
            bin_hz,
            frames,
        }
    }

    /// Give the highest power at `hz` in the frames from `a` to `b`, between
    /// the two nearest bins.
    fn power(&self, a: usize, b: usize, hz: f64) -> f32 {
        let Some(last) = self.frames.len().checked_sub(1) else {
            return 0.0;
        };
        let position = hz / self.bin_hz;
        let k = position.floor() as usize;
        let w = (position - k as f64) as f32;
        self.frames[a.min(last)..b.clamp(a.min(last) + 1, last + 1)]
            .iter()
            .fold(0.0_f32, |m, f| {
                let at = |i: usize| f.get(i).copied().unwrap_or(0.0);
                m.max(at(k) * (1.0 - w) + at(k + 1) * w)
            })
    }
}

/// A small spectrogram of one stem for [`Hearing::stem_panel`]: the
/// highest power of each log row in each column of the panel.
#[derive(Debug, Clone)]
pub struct Strip(Vec<[f32; LOG_BINS]>);

impl Strip {
    /// Make the strip of a stem for a stem panel `width` pixels wide on the
    /// time axis of `mix` (the hearing of the mix).
    ///
    /// A stem file can be shorter than the mix (it ends with the sound of
    /// its track): the columns follow the frames of the mix, not of the
    /// stem, so the stem does not stretch over the panel (D100).
    pub fn new(buffer: &AudioBuffer, width: usize, mix: &Hearing) -> Self {
        let (left, right) = stereo(buffer);
        let frames = spectrum_pass(left, right, f64::from(buffer.sample_rate()), &[]).frames;
        let columns = panel_columns(width).1.max(1) as usize;
        let total = mix.frames.len().max(1);
        let count = frames.len();
        Self(
            (0..columns)
                .map(|c| {
                    let a = c * total / columns;
                    let b = ((c + 1) * total / columns).max(a + 1);
                    frames[a.min(count)..b.min(count)].iter().fold(
                        [0.0_f32; LOG_BINS],
                        |mut m, f| {
                            for (m, p) in m.iter_mut().zip(f) {
                                *m = m.max(*p);
                            }
                            m
                        },
                    )
                })
                .collect(),
        )
    }

    /// Give the power of the loudest cell.
    fn top(&self) -> f32 {
        self.0.iter().flatten().fold(0.0_f32, |m, p| m.max(*p))
    }
}

impl Hearing {
    /// Draw the spectrogram: time to the right, frequency up on a log axis,
    /// the level as a color (bright is loud) with its dB scale, the bar
    /// lines, the bar numbers and the locators.
    pub fn spectrogram(&self, width: usize, height: usize, title: &str) -> Canvas {
        self.spectrogram_at(width, height, title, self.top_db())
    }

    /// Give the level of the loudest cell of the spectrogram in dB.
    pub fn top_db(&self) -> f32 {
        self.frames
            .iter()
            .flat_map(|f| f.iter())
            .fold(0.0_f32, |m, p| m.max(*p))
            .max(1e-30)
            .log10()
            * 10.0
    }

    /// Draw the spectrogram like [`Self::spectrogram`] with `top_db` at the
    /// top of the color range: spectrograms with one top compare by color.
    pub fn spectrogram_at(&self, width: usize, height: usize, title: &str, top_db: f32) -> Canvas {
        let floor_db = top_db - SPECTROGRAM_RANGE_DB;
        let legend = Legend::Level {
            top_db: top_db - full_scale_db(FFT_SIZE),
            range_db: SPECTROGRAM_RANGE_DB,
        };
        self.frequency_plot(width, height, title, Axis::Log, legend, |a, b, v| {
            let bin = ((v * LOG_BINS as f64) as usize).min(LOG_BINS - 1);
            let db = 10.0 * self.power(a, b, bin).max(1e-30).log10();
            pictures::heat((db - floor_db) / SPECTROGRAM_RANGE_DB)
        })
    }

    /// Draw the low end of `buffer` (the buffer of this hearing): 20 to
    /// 300 Hz on a linear axis with finer bins than the spectrogram, the
    /// note names of the bass range and a dB scale. A kick is a short
    /// vertical mark on each hit, a bass a horizontal line on its note.
    pub fn low_end_picture(
        &self,
        buffer: &AudioBuffer,
        width: usize,
        height: usize,
        title: &str,
    ) -> Canvas {
        let (left, right) = stereo(buffer);
        let rate = f64::from(buffer.sample_rate());
        let low = LowFrames::new(left, right, rate, self.frames.len());
        let in_view = |k: usize| (LOW_VIEW_HZ.0..=LOW_VIEW_HZ.1).contains(&(k as f64 * low.bin_hz));
        let top = low
            .frames
            .iter()
            .flat_map(|f| f.iter().enumerate())
            .filter(|(k, _)| in_view(*k))
            .fold(0.0_f32, |m, (_, p)| m.max(*p));
        let top_db = 10.0 * top.max(1e-30).log10();
        let floor_db = top_db - LOW_RANGE_DB;
        let legend = Legend::Level {
            top_db: top_db - full_scale_db(low.size),
            range_db: LOW_RANGE_DB,
        };
        let mut canvas = self.frequency_plot(width, height, title, Axis::Low, legend, |a, b, v| {
            let db = 10.0 * low.power(a, b, Axis::Low.hz(v)).max(1e-30).log10();
            pictures::heat((db - floor_db) / LOW_RANGE_DB)
        });
        let frame = plot_frame(width, height, Axis::Low);
        note_names(&mut canvas, &frame);
        canvas
    }

    /// Draw the difference spectrogram of two renders of the same range:
    /// `self` minus `other` in dB, orange where `self` is louder, blue where
    /// it is quieter, dark where both are the same or silent.
    pub fn difference_picture(
        &self,
        other: &Hearing,
        width: usize,
        height: usize,
        title: &str,
    ) -> Canvas {
        let floor_db = self.top_db().max(other.top_db()) - SPECTROGRAM_RANGE_DB;
        let (count, other_count) = (self.frames.len().max(1), other.frames.len().max(1));
        let mut canvas = self.frequency_plot(
            width,
            height,
            title,
            Axis::Log,
            Legend::Difference,
            |a, b, v| {
                let bin = ((v * LOG_BINS as f64) as usize).min(LOG_BINS - 1);
                // The renders can differ by a frame in length: the columns map by place.
                let (c, d) = (
                    a * other_count / count,
                    (b * other_count / count).max(a + 1),
                );
                let now = 10.0 * self.power(a, b, bin).max(1e-30).log10();
                let then = 10.0 * other.power(c, d, bin).max(1e-30).log10();
                if now.max(then) < floor_db {
                    return pictures::BACKGROUND;
                }
                pictures::diverging((now.max(floor_db) - then.max(floor_db)) / DIFFERENCE_RANGE_DB)
            },
        );
        let legend = "Orange: louder now. Blue: quieter now.";
        canvas.text(
            width as i64 - 12 - pictures::text_width(legend, 1) as i64,
            10,
            legend,
            1,
            TEXT,
        );
        canvas
    }

    /// Draw the stem panel: the strip of each stem under each other with its
    /// name, on the time axis of this hearing (the mix) and on one color
    /// scale, with the bar lines, the bar numbers and the locators. The
    /// strips share `height` (at least 24 pixels each, so the picture can be
    /// higher).
    pub fn stem_panel(
        &self,
        strips: &[(String, Strip)],
        width: usize,
        height: usize,
        title: &str,
    ) -> Canvas {
        let count = strips.len().max(1) as i64;
        let (left, plot_width) = panel_columns(width);
        let strip_height = ((height as i64 - 64 - 34) / count - STRIP_GAP).max(24);
        let frame = Frame {
            left,
            top: 64,
            width: plot_width,
            height: count * (strip_height + STRIP_GAP) - STRIP_GAP,
        };
        let mut canvas = Canvas::new(width, (frame.height + 64 + 34) as usize);
        canvas.text(8, 6, title, SCALE, TEXT);
        let top = strips.iter().map(|(_, s)| s.top()).fold(0.0_f32, f32::max);
        let top_db = 10.0 * top.max(1e-30).log10();
        let floor_db = top_db - SPECTROGRAM_RANGE_DB;
        for (i, (name, strip)) in strips.iter().enumerate() {
            let y = frame.top + i as i64 * (strip_height + STRIP_GAP);
            for (column, cells) in strip.0.iter().take(plot_width as usize).enumerate() {
                for row in 0..strip_height {
                    // A row of a low strip covers more than one bin: it shows the loudest.
                    let up = (strip_height - 1 - row) as usize;
                    let h = strip_height as usize;
                    let lowest = (up * LOG_BINS / h).min(LOG_BINS - 1);
                    let highest = ((up + 1) * LOG_BINS / h).clamp(lowest + 1, LOG_BINS);
                    let power = cells[lowest..highest]
                        .iter()
                        .fold(0.0_f32, |m, p| m.max(*p));
                    let db = 10.0 * power.max(1e-30).log10();
                    let color = pictures::heat((db - floor_db) / SPECTROGRAM_RANGE_DB);
                    canvas.set(left + column as i64, y + row, color);
                }
            }
            let short: String = name.chars().take(12).collect();
            canvas.text(8, y + strip_height / 2 - 7, &short, SCALE, TEXT);
            if strip_height >= 40 {
                for (hz, text) in [(100.0, "100"), (1_000.0, "1k"), (10_000.0, "10k")] {
                    let at = y + strip_height
                        - (Axis::Log.place(hz) * strip_height as f64).round() as i64;
                    canvas.hline(left - 3, left - 1, at, TEXT);
                    let x = left - 5 - pictures::text_width(text, 1) as i64;
                    canvas.text(x, at - 3, text, 1, TEXT);
                }
            }
        }
        self.bar_lines(&mut canvas, &frame, true);
        let legend = Legend::Level {
            top_db: top_db - full_scale_db(FFT_SIZE),
            range_db: SPECTROGRAM_RANGE_DB,
        };
        legend.draw(&mut canvas, frame.right() + 10, frame.top, frame.height);
        canvas
    }

    /// Give the highest power of row `bin` in the frames from `a` to `b`.
    fn power(&self, a: usize, b: usize, bin: usize) -> f32 {
        let count = self.frames.len();
        if count == 0 {
            return 0.0;
        }
        self.frames[a.min(count - 1)..b.clamp(a.min(count - 1) + 1, count)]
            .iter()
            .fold(0.0_f32, |m, f| m.max(f[bin]))
    }

    /// Draw a time and frequency plot with the frequency axis, the color
    /// scale, the bar lines, the bar numbers and the locators. `cell` gives
    /// the color of the frames from `a` to `b` at the place `v` of the
    /// frequency axis (0 is the bottom, 1 the top).
    fn frequency_plot(
        &self,
        width: usize,
        height: usize,
        title: &str,
        axis: Axis,
        legend: Legend,
        cell: impl Fn(usize, usize, f64) -> Rgb,
    ) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        let frame = plot_frame(width, height, axis);
        canvas.text(8, 6, title, SCALE, TEXT);
        let count = self.frames.len().max(1);
        for column in 0..frame.width {
            let a = column as usize * count / frame.width as usize;
            let b = ((column as usize + 1) * count / frame.width as usize).max(a + 1);
            for row in 0..frame.height {
                // Row 0 is the top: the highest frequency.
                let v = (frame.height - 1 - row) as f64 / frame.height as f64;
                canvas.set(frame.left + column, frame.top + row, cell(a, b, v));
            }
        }
        for (hz, text) in axis.marks() {
            let y = frame.top + frame.height - (axis.place(*hz) * frame.height as f64) as i64;
            canvas.hline(frame.left - 4, frame.left - 1, y, TEXT);
            canvas.text(
                frame.left - 6 - pictures::text_width(text, SCALE) as i64,
                y - 7,
                text,
                SCALE,
                TEXT,
            );
        }
        canvas.text(8, frame.top - 22, "Hz", SCALE, TEXT);
        self.bar_lines(&mut canvas, &frame, true);
        let x = width as i64 - LEGEND_WIDTH + 10;
        legend.draw(&mut canvas, x, frame.top, frame.height);
        canvas
    }

    /// Draw the waveform (the peak of each moment) and under it the
    /// momentary and the short-term loudness in LUFS, with the bar lines,
    /// the bar numbers and the locators.
    pub fn loudness_picture(&self, width: usize, height: usize, title: &str) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        let plot_height = height as i64 - 64 - 34;
        let wave_height = plot_height / 3;
        let wave = Frame {
            left: 64,
            top: 64,
            width: width as i64 - 64 - 12,
            height: wave_height,
        };
        let loud = Frame {
            left: 64,
            top: 64 + wave_height + 10,
            width: width as i64 - 64 - 12,
            height: plot_height - wave_height - 10,
        };
        canvas.text(8, 6, title, SCALE, TEXT);
        // The waveform: the peak of each column, up and down from the middle.
        let count = self.envelope.len().max(1);
        let middle = wave.top + wave.height / 2;
        for column in 0..wave.width {
            let a = column as usize * count / wave.width as usize;
            let b = ((column as usize + 1) * count / wave.width as usize).max(a + 1);
            let peak = self.envelope[a.min(count - 1)..b.min(count)]
                .iter()
                .fold(0.0_f32, |m, p| m.max(*p))
                .min(1.0);
            let h = (f64::from(peak) * (wave.height / 2) as f64) as i64;
            canvas.vline(wave.left + column, middle - h, middle + h, [110, 150, 210]);
        }
        canvas.hline(wave.left, wave.left + wave.width, middle, GRID);
        // The loudness axis.
        let y_of = |lufs: f64| {
            let v = ((lufs - LOUDNESS_FLOOR) / -LOUDNESS_FLOOR).clamp(0.0, 1.0);
            loud.top + loud.height - (v * loud.height as f64) as i64
        };
        for lufs in [-6.0, -12.0, -18.0, -24.0, -30.0, -36.0, -42.0] {
            let y = y_of(lufs);
            canvas.hline(loud.left, loud.left + loud.width, y, GRID);
            let text = format!("{lufs:.0}");
            canvas.text(
                loud.left - 6 - pictures::text_width(&text, SCALE) as i64,
                y - 7,
                &text,
                SCALE,
                TEXT,
            );
        }
        canvas.text(8, loud.top - 2, "LUFS", 1, TEXT);
        // The momentary (400 ms) and the short-term (3 s) loudness.
        for (steps, color) in [(4_usize, [120, 120, 130]), (30, [250, 140, 40])] {
            let mut last: Option<(i64, i64)> = None;
            for k in 0..self.steps.len() {
                let from = (k + 1).saturating_sub(steps);
                let mean = self.steps[from..=k].iter().sum::<f64>() / (k + 1 - from) as f64;
                let value = lufs(mean).max(LOUDNESS_FLOOR);
                let x = loud.x((k as f64 + 1.0) * STEP_SECONDS, self.seconds);
                let point = (x.min(loud.left + loud.width), y_of(value));
                if let Some(previous) = last {
                    canvas.line(previous, point, color);
                    if steps == 30 {
                        canvas.line((previous.0, previous.1 + 1), (point.0, point.1 + 1), color);
                    }
                }
                last = Some(point);
            }
        }
        canvas.text(
            loud.left + 6,
            loud.top + 4,
            "Short-term",
            SCALE,
            [250, 140, 40],
        );
        canvas.text(
            loud.left + 6 + pictures::text_width("Short-term ", SCALE) as i64,
            loud.top + 4,
            "Momentary",
            SCALE,
            [150, 150, 160],
        );
        let full = Frame {
            left: wave.left,
            top: wave.top,
            width: wave.width,
            height: plot_height,
        };
        self.bar_lines(&mut canvas, &full, false);
        canvas
    }

    /// Draw the bar lines, the bar numbers above the plot and the locators.
    fn bar_lines(&self, canvas: &mut Canvas, frame: &Frame, over_picture: bool) {
        let bars = self.clock.bars(self.seconds);
        let label_width = pictures::text_width("000", SCALE) as f64 + 10.0;
        let per_bar = frame.width as f64 / bars.len().max(1) as f64;
        let every = [1_u64, 2, 4, 8, 16, 32, 64]
            .into_iter()
            .find(|k| per_bar * *k as f64 >= label_width)
            .unwrap_or(128);
        for (bar, at) in bars {
            if at < 0.0 {
                continue;
            }
            let x = frame.x(at, self.seconds);
            let labelled = (bar - 1) % every == 0;
            let color = if labelled { [150, 150, 160] } else { GRID };
            if over_picture && !labelled {
                // Short ticks only: thin lines over the spectrogram hide it.
                canvas.vline(x, frame.top, frame.top + 6, color);
                canvas.vline(
                    x,
                    frame.top + frame.height - 6,
                    frame.top + frame.height,
                    color,
                );
            } else {
                canvas.vline(x, frame.top, frame.top + frame.height, color);
            }
            let text = bar.to_string();
            // A number that does not fit at the right edge stays away.
            let fits =
                x + pictures::text_width(&text, SCALE) as i64 <= frame.left + frame.width + 8;
            if labelled && fits {
                canvas.text(x + 2, frame.top - 18, &text, SCALE, TEXT);
            }
        }
        for (at, name) in self.clock.locators(self.seconds) {
            let x = frame.x(at, self.seconds);
            canvas.vline(x, frame.top - 2, frame.top + frame.height, LOCATOR);
            canvas.label(x + 3, frame.top + frame.height + 8, name, SCALE, LOCATOR);
        }
    }
}
