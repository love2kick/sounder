//! The visual feedback of the devices for the views: output peaks, gain
//! reduction, voices, MIDI activity, CPU load and the spectrum of one device.
//!
//! The engine sends the meter values of each device and instrument about
//! every 30 ms. One device at a time sends its output samples for the
//! spectrum display: the device panel tells which one (the first open tuner
//! or spectrum, else the first open EQ, distortion or filter of the channel that it
//! shows). For a tuner, the controller also finds the pitch of the samples.
//!
//! One instrument at a time sends its output samples too: the synth panel
//! shows them as a scope and a spectrum.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use sounder_dsp::drums::PADS;
use sounder_engine::{
    Command, DeviceId, DeviceKind, DeviceStatus, InstrumentStatus, PadHits, TrackId,
};
use sounder_ui::spectrum::Spectrum;

use super::Controller;

/// The time that the MIDI activity mark stays on after a note start.
const ACTIVITY_HOLD: Duration = Duration::from_millis(150);

/// The nanoseconds that a drum pad lights after its hit: some frames of the
/// window, and shorter than a 1/16 note at 180 BPM.
const PAD_LIGHT: u64 = 80_000_000;

/// The time between two spectrum analyses.
const SPECTRUM_INTERVAL: Duration = Duration::from_millis(30);

/// The number of the newest instrument samples that the controller keeps for the scope.
pub const WAVE_SAMPLES: usize = 4096;

/// The level under which the scope sees silence (about -90 dB).
const SILENCE: f32 = 3.2e-5;

/// The time that a drum machine shows a note without a pad.
const LONE_NOTE_HOLD: Duration = Duration::from_millis(1_500);

/// The longest time after a note end that the voice playheads keep the note:
/// longer than the longest release of the synths. A silent instrument drops
/// its ended notes at once.
const RELEASED_KEEP: Duration = Duration::from_secs(12);

/// The most notes of one track that the voice playheads keep.
const MAX_VOICE_NOTES: usize = 32;

/// A note of the instrument of a track, for the playheads of the synth
/// displays (see [`Controller::voice_times`]). The times come from the meter
/// reports of the engine: they are exact to about 30 ms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceTime {
    /// The pitch (MIDI note number).
    pub pitch: u8,
    /// The time since the note start in seconds.
    pub on: f32,
    /// The time since the note end in seconds, or `None` while the note is held.
    pub off: Option<f32>,
}

/// The lights of the pads of a drum machine (see [`Controller::pad_lights`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PadLights {
    /// The pads that light now.
    pub lit: [bool; PADS],
    /// The time until the next light goes on or off, or `None` without one.
    pub change: Option<Duration>,
}

impl PadLights {
    /// Give the lights at `now` (nanoseconds on the engine clock): a pad
    /// lights when its hit is audible, `latency` nanoseconds after the time of
    /// the hit, for [`PAD_LIGHT`].
    fn at(hits: &VecDeque<PadHits>, latency: u64, now: u64) -> Self {
        let mut lights = Self::default();
        for hit in hits {
            let on = hit.time + latency;
            let off = on + PAD_LIGHT;
            if now >= off {
                continue;
            }
            if now >= on {
                for (pad, lit) in lights.lit.iter_mut().enumerate() {
                    *lit |= hit.pads & (1 << pad) != 0;
                }
            }
            let next = Duration::from_nanos(if now < on { on - now } else { off - now });
            lights.change = Some(lights.change.map_or(next, |change| change.min(next)));
        }
        lights
    }
}

/// The start and the end of a note for the voice playheads.
#[derive(Debug, Clone, Copy)]
struct NoteSpan {
    pitch: u8,
    on: Instant,
    off: Option<Instant>,
}

/// Give the pitches of the set bits of a note set (bit `n` is pitch `n`).
fn pitches(mut set: u128) -> impl Iterator<Item = u8> {
    std::iter::from_fn(move || {
        (set != 0).then(|| {
            let pitch = set.trailing_zeros() as u8;
            set &= set - 1;
            pitch
        })
    })
}

/// Bring the notes of one track up to date with a meter report: the notes
/// that started, the notes that are held now and the time of the report.
fn update_spans(spans: &mut Vec<NoteSpan>, started: u128, held: u128, now: Instant) {
    for pitch in pitches(started) {
        // A new start of a held pitch ends the note before it.
        for span in spans.iter_mut().filter(|s| s.pitch == pitch) {
            span.off.get_or_insert(now);
        }
        let off = (held & (1 << pitch) == 0).then_some(now);
        spans.push(NoteSpan {
            pitch,
            on: now,
            off,
        });
    }
    for pitch in pitches(held & !started) {
        if !spans.iter().any(|s| s.pitch == pitch && s.off.is_none()) {
            spans.push(NoteSpan {
                pitch,
                on: now,
                off: None,
            });
        }
    }
    for span in spans.iter_mut() {
        if held & (1 << span.pitch) == 0 {
            span.off.get_or_insert(now);
        }
    }
    spans.retain(|s| {
        s.off
            .is_none_or(|off| now.duration_since(off) < RELEASED_KEEP)
    });
    let excess = spans.len().saturating_sub(MAX_VOICE_NOTES);
    spans.drain(..excess);
}

/// The feedback state of the controller. See the module documentation.
pub(crate) struct Feedback {
    devices: HashMap<DeviceId, DeviceStatus>,
    instruments: HashMap<TrackId, InstrumentStatus>,
    /// The time of the last note start of each MIDI track.
    notes: HashMap<TrackId, Instant>,
    /// The notes of each MIDI track for the voice playheads.
    spans: HashMap<TrackId, Vec<NoteSpan>>,
    /// The time of the last start of each pitch of a MIDI track, not older than
    /// [`LONE_NOTE_HOLD`].
    starts: HashMap<TrackId, Vec<(u8, Instant)>>,
    /// The last hits of the drum machine of each track, for the pad lights.
    pads: HashMap<TrackId, VecDeque<PadHits>>,
    /// The time of the last hit of each pad in nanoseconds, for the play line
    /// of the pad picture.
    last_hits: HashMap<TrackId, [Option<u64>; PADS]>,
    /// The device of the spectrum display.
    scope: Option<DeviceId>,
    spectrum: Spectrum,
    /// The pitch in Hz of the signal of a tuner scope, or `None`.
    pitch: Option<f32>,
    /// The samples from the engine since the last analysis.
    samples: Vec<f32>,
    last_analysis: Instant,
    /// The track of the instrument scope.
    instrument_scope: Option<TrackId>,
    /// The spectrum of the instrument of the scope.
    instrument_spectrum: Spectrum,
    /// The newest samples of the instrument, at most [`WAVE_SAMPLES`].
    wave: Vec<f32>,
    /// Tells if the last samples of the instrument had sound: the scope
    /// picture changes and the window must draw it again.
    wave_live: bool,
    /// The instrument samples since the last analysis.
    instrument_samples: Vec<f32>,
}

impl Default for Feedback {
    fn default() -> Self {
        Self {
            devices: HashMap::new(),
            instruments: HashMap::new(),
            notes: HashMap::new(),
            spans: HashMap::new(),
            starts: HashMap::new(),
            pads: HashMap::new(),
            last_hits: HashMap::new(),
            scope: None,
            spectrum: Spectrum::default(),
            pitch: None,
            samples: Vec::new(),
            last_analysis: Instant::now(),
            instrument_scope: None,
            instrument_spectrum: Spectrum::default(),
            wave: Vec::new(),
            wave_live: false,
            instrument_samples: Vec::new(),
        }
    }
}

impl Feedback {
    /// Add the instrument samples from index `start` of `instrument_samples`
    /// to the scope wave. The wave is live while the new samples have sound.
    fn push_wave(&mut self, start: usize) {
        let new = &self.instrument_samples[start..];
        if !new.is_empty() {
            self.wave_live = new.iter().any(|s| s.abs() > SILENCE);
        }
        self.wave.extend_from_slice(new);
        let excess = self.wave.len().saturating_sub(WAVE_SAMPLES);
        self.wave.drain(..excess);
    }

    /// Keep the meter values of an effect device.
    pub(crate) fn device(&mut self, id: DeviceId, status: DeviceStatus) {
        self.devices.insert(id, status);
    }

    /// Show the values of a loudness meter as cleared until its next report.
    pub(crate) fn clear_loudness(&mut self, id: DeviceId) {
        if let Some(status) = self.devices.get_mut(&id) {
            status.loudness = status.loudness.map(|_| sounder_engine::Loudness::default());
        }
    }

    /// Keep the hits of a drum machine, and forget the hits whose lights are
    /// over at `now` with the output latency `latency` (nanoseconds).
    pub(crate) fn pad_hits(&mut self, track: TrackId, hits: PadHits, latency: u64, now: u64) {
        let pads = self.pads.entry(track).or_default();
        pads.retain(|old| old.time + latency + PAD_LIGHT > now);
        pads.push_back(hits);
        let last = self.last_hits.entry(track).or_default();
        for (pad, last) in last.iter_mut().enumerate() {
            if hits.pads & (1 << pad) != 0 {
                *last = Some(hits.time);
            }
        }
    }

    /// Keep the meter values of an instrument.
    pub(crate) fn instrument(&mut self, track: TrackId, status: InstrumentStatus) {
        if status.notes {
            self.notes.insert(track, Instant::now());
        }
        if status.started != 0 {
            let now = Instant::now();
            let starts = self.starts.entry(track).or_default();
            starts.retain(|(pitch, at)| {
                status.started & (1 << pitch) == 0 && now.duration_since(*at) < LONE_NOTE_HOLD
            });
            starts.extend(pitches(status.started).map(|pitch| (pitch, now)));
        }
        if status.held | status.started != 0 || self.spans.contains_key(&track) {
            let spans = self.spans.entry(track).or_default();
            update_spans(spans, status.started, status.held, Instant::now());
            if status.voices == 0 && status.started == 0 && status.peak < SILENCE {
                // The release is over: the window needs no more frames for
                // the voice playheads. A plugin counts only its held notes,
                // so the level tells if a release still sounds.
                spans.retain(|span| span.off.is_none());
            }
            if spans.is_empty() {
                self.spans.remove(&track);
            }
        }
        self.instruments.insert(track, status);
    }
}

impl Controller {
    /// The last meter values of an effect device, or `None` before the first report.
    pub fn device_status(&self, id: DeviceId) -> Option<DeviceStatus> {
        self.feedback.devices.get(&id).copied()
    }

    /// The last meter values of the instrument of a MIDI track, or `None` before the first report.
    pub fn instrument_status(&self, track: TrackId) -> Option<InstrumentStatus> {
        self.feedback.instruments.get(&track).copied()
    }

    /// Keep `status` as a report of the engine for the device `id`, for window
    /// tests without an audio device.
    #[cfg(test)]
    pub(crate) fn report_device(&mut self, id: DeviceId, status: DeviceStatus) {
        self.feedback.device(id, status);
    }

    /// Keep `status` as a report of the engine for the instrument of `track`,
    /// for window tests without an audio device.
    #[cfg(test)]
    pub(crate) fn report_instrument(&mut self, track: TrackId, status: InstrumentStatus) {
        self.feedback.instrument(track, status);
    }

    /// Keep `peak` (linear, left and right) as a report of the engine for the
    /// held peak of `target`, for window tests without an audio device.
    #[cfg(test)]
    pub(crate) fn report_peak(&mut self, target: sounder_model::ChannelTarget, peak: [f32; 2]) {
        self.meters.hold.insert(target, peak);
    }

    /// Give the notes of the instrument of `track` that sound now or ended a
    /// short time ago, the oldest first, for the voice playheads of the synth
    /// displays. Empty while nothing plays.
    pub fn voice_times(&self, track: TrackId) -> Vec<VoiceTime> {
        let now = Instant::now();
        self.feedback
            .spans
            .get(&track)
            .into_iter()
            .flatten()
            .map(|span| VoiceTime {
                pitch: span.pitch,
                on: now.duration_since(span.on).as_secs_f32(),
                off: span.off.map(|off| now.duration_since(off).as_secs_f32()),
            })
            .collect()
    }

    /// Give the lights of the pads of the drum machine of a track: the pads
    /// that sound now, whatever plays them (a clip, the arrangement, the keys
    /// or a click). A track without a drum machine has no light.
    pub fn pad_lights(&self, track: TrackId) -> PadLights {
        let Some(hits) = self.feedback.pads.get(&track) else {
            return PadLights::default();
        };
        let latency = self.output_latency();
        PadLights::at(hits, latency, self.midi.clock().now())
    }

    /// Give the last note that the drum machine of `track` got and that no pad
    /// plays, whatever sent it (a clip, a MIDI port, the keys), and the time until
    /// the window hides it.
    pub fn note_without_pad(&self, track: TrackId) -> Option<(u8, Duration)> {
        let starts = self.feedback.starts.get(&track)?;
        let pads = self.pad_notes(track)?;
        let last = starts.iter().filter(|(pitch, _)| !pads.contains(pitch));
        let (pitch, at) = last.max_by_key(|(_, at)| *at)?;
        let left = LONE_NOTE_HOLD.checked_sub(at.elapsed())?;
        Some((*pitch, left))
    }

    /// Give the time in seconds since the last hit of a drum pad was audible,
    /// or `None` without a hit.
    pub fn pad_play_time(&self, track: TrackId, pad: usize) -> Option<f64> {
        let hit = (*self.feedback.last_hits.get(&track)?.get(pad)?)?;
        let now = self.midi.clock().now();
        let age = now.checked_sub(hit + self.output_latency())?;
        Some(age as f64 * 1e-9)
    }

    /// The latency of the audio output in nanoseconds, 0 without an output.
    fn output_latency(&self) -> u64 {
        (self.audio.as_ref()).map_or(0, |audio| audio.output.latency_nanos())
    }

    /// Keep a hit of `pads` (bit `n` is pad `n`) now as a report of the
    /// engine, for window tests without an audio device.
    #[cfg(test)]
    pub(crate) fn report_pads(&mut self, track: TrackId, pads: u16) {
        let now = self.midi.clock().now();
        let hits = PadHits { pads, time: now };
        self.feedback.pad_hits(track, hits, 0, now);
    }

    /// Tell if a note started on a MIDI track a short time ago.
    pub fn midi_activity(&self, track: TrackId) -> bool {
        self.feedback
            .notes
            .get(&track)
            .is_some_and(|at| at.elapsed() < ACTIVITY_HOLD)
    }

    /// Show the spectrum of the output of a device, or of no device (`None`).
    ///
    /// The engine sends the samples of only one device. A change clears the display.
    pub fn set_scope(&mut self, device: Option<DeviceId>) {
        if self.feedback.scope == device {
            return;
        }
        self.feedback.scope = device;
        self.feedback.spectrum.clear();
        self.feedback.pitch = None;
        self.feedback.samples.clear();
        self.send(Command::SetScope(device));
    }

    /// The device of the spectrum display, or `None`.
    pub fn scope(&self) -> Option<DeviceId> {
        self.feedback.scope
    }

    /// The spectrum of a device, if the display shows this device.
    pub fn spectrum(&self, device: DeviceId) -> Option<&Spectrum> {
        (self.feedback.scope == Some(device)).then_some(&self.feedback.spectrum)
    }

    /// The pitch in Hz that a tuner shows, if the display shows this device and the signal has a pitch.
    pub fn tuner_pitch(&self, device: DeviceId) -> Option<f32> {
        self.feedback
            .pitch
            .filter(|_| self.feedback.scope == Some(device))
    }

    /// Show the output of the instrument of a track in the scope, or of no instrument (`None`).
    ///
    /// The engine sends the samples of only one instrument. A change clears the scope.
    pub fn set_instrument_scope(&mut self, track: Option<TrackId>) {
        if self.feedback.instrument_scope == track {
            return;
        }
        let feedback = &mut self.feedback;
        feedback.instrument_scope = track;
        feedback.instrument_spectrum.clear();
        feedback.wave.clear();
        feedback.instrument_samples.clear();
        self.send(Command::SetInstrumentScope(track));
    }

    /// The newest output samples of the instrument of `track` (mono), if the scope shows it.
    pub fn instrument_wave(&self, track: TrackId) -> Option<&[f32]> {
        (self.feedback.instrument_scope == Some(track)).then_some(self.feedback.wave.as_slice())
    }

    /// Tell if the scope of the instrument of `track` changes: the last
    /// samples had sound. A silent instrument needs no new picture.
    pub fn instrument_wave_live(&self, track: TrackId) -> bool {
        self.feedback.instrument_scope == Some(track) && self.feedback.wave_live
    }

    /// The spectrum of the instrument of `track`, if the scope shows it.
    pub fn instrument_spectrum(&self, track: TrackId) -> Option<&Spectrum> {
        (self.feedback.instrument_scope == Some(track))
            .then_some(&self.feedback.instrument_spectrum)
    }

    /// Tell the new engine the device of the spectrum display and the track of the instrument scope.
    pub(super) fn send_scope(&mut self) {
        if self.feedback.scope.is_some() {
            self.send(Command::SetScope(self.feedback.scope));
        }
        if self.feedback.instrument_scope.is_some() {
            self.send(Command::SetInstrumentScope(self.feedback.instrument_scope));
        }
    }

    /// Read the spectrum samples of the engine and analyze them at most every 30 ms.
    pub(super) fn spectrum_tick(&mut self) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        let feedback = &mut self.feedback;
        audio.engine.read_scope(&mut feedback.samples);
        let start = feedback.instrument_samples.len();
        audio
            .engine
            .read_instrument_scope(&mut feedback.instrument_samples);
        feedback.push_wave(start);
        let elapsed = feedback.last_analysis.elapsed();
        if elapsed < SPECTRUM_INTERVAL {
            return;
        }
        feedback.last_analysis = Instant::now();
        if feedback.instrument_scope.is_some() {
            feedback
                .instrument_spectrum
                .push(&feedback.instrument_samples);
            feedback.instrument_spectrum.update(elapsed.as_secs_f32());
        }
        feedback.instrument_samples.clear();
        if feedback.scope.is_none() {
            return;
        }
        feedback.spectrum.push(&feedback.samples);
        feedback.samples.clear();
        feedback.spectrum.update(elapsed.as_secs_f32());
        let tuner = feedback
            .scope
            .and_then(|id| self.project.device(id))
            .is_some_and(|d| d.kind == DeviceKind::Tuner);
        let rate = audio.output.device().sample_rate() as f32;
        feedback.pitch = tuner
            .then(|| sounder_dsp::analysis::detect_pitch(&feedback.spectrum.latest(), rate))
            .flatten();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sounder_engine::{DeviceId, InstrumentStatus, PadHits, TrackId};

    use super::{PadLights, RELEASED_KEEP, update_spans};

    use crate::controller::offline_controller;

    /// The play line of a pad picture counts from the last hit of its pad.
    #[test]
    fn the_play_time_counts_from_the_last_hit_of_the_pad() {
        let mut c = offline_controller();
        let track = TrackId(1);
        assert_eq!(c.pad_play_time(track, 0), None);
        c.report_pads(track, 0b1);
        std::thread::sleep(Duration::from_millis(20));
        c.report_pads(track, 0b10);
        let (first, second) = (c.pad_play_time(track, 0), c.pad_play_time(track, 1));
        assert!(first.unwrap() >= second.unwrap() + 0.02);
        assert_eq!(c.pad_play_time(track, 2), None);
        c.report_pads(track, 0b1);
        assert!(c.pad_play_time(track, 0) < first, "a new hit starts again");
    }

    #[test]
    fn silent_instrument_does_not_keep_the_scope_live() {
        let mut feedback = super::Feedback::default();
        // Ten blocks of zeros, as the engine sends while nothing plays.
        for _ in 0..10 {
            let start = feedback.instrument_samples.len();
            feedback.instrument_samples.extend([0.0; 256]);
            feedback.push_wave(start);
        }
        assert!(!feedback.wave.is_empty());
        assert!(!feedback.wave_live);
        let start = feedback.instrument_samples.len();
        feedback.instrument_samples.extend([0.0, 0.3, -0.2]);
        feedback.push_wave(start);
        assert!(feedback.wave_live);
    }

    /// D-2: a pad lights when its hit is audible, not when the engine makes
    /// it, and each hit has its own time.
    #[test]
    fn pads_light_while_the_hit_is_audible() {
        const MS: u64 = 1_000_000;
        let mut feedback = super::Feedback::default();
        let track = TrackId(3);
        let hit = |pads, ms: u64| PadHits {
            pads,
            time: ms * MS,
        };
        feedback.pad_hits(track, hit(0b01, 100), 50 * MS, 100 * MS);
        feedback.pad_hits(track, hit(0b11, 200), 50 * MS, 200 * MS);
        let at = |feedback: &super::Feedback, ms: u64| {
            let lights = PadLights::at(&feedback.pads[&track], 50 * MS, ms * MS);
            let change = lights.change.map(|c| c.as_millis() as u64);
            (lights.lit[0], lights.lit[1], change)
        };
        assert_eq!(at(&feedback, 149), (false, false, Some(1)));
        assert_eq!(at(&feedback, 150), (true, false, Some(80)));
        assert_eq!(at(&feedback, 229), (true, false, Some(1)));
        assert_eq!(at(&feedback, 230), (false, false, Some(20)));
        assert_eq!(at(&feedback, 250), (true, true, Some(80)));
        assert_eq!(at(&feedback, 330), (false, false, None), "no more frames");
        feedback.pad_hits(track, hit(0b1, 400), 50 * MS, 400 * MS);
        assert_eq!(feedback.pads[&track].len(), 1, "the old hits are gone");
    }

    #[test]
    fn note_starts_light_the_activity_mark() {
        let mut controller = offline_controller();
        let track = TrackId(3);
        let quiet = InstrumentStatus {
            peak: 0.0,
            voices: 0,
            notes: false,
            load: 0.0,
            display: 0.0,
            held: 0,
            started: 0,
        };
        controller.feedback.instrument(track, quiet);
        assert!(!controller.midi_activity(track));
        controller.feedback.instrument(
            track,
            InstrumentStatus {
                notes: true,
                voices: 2,
                ..quiet
            },
        );
        assert!(controller.midi_activity(track));
        assert_eq!(controller.instrument_status(track).unwrap().voices, 2);
    }

    #[test]
    fn a_silent_instrument_keeps_no_ended_notes() {
        let mut controller = offline_controller();
        let track = TrackId(3);
        let status = |held, started, voices, peak| InstrumentStatus {
            peak,
            voices,
            notes: started != 0,
            load: 0.0,
            display: 0.0,
            held,
            started,
        };
        let note = 1 << 60;
        controller.report_instrument(track, status(note, note, 1, 0.0));
        // A held note stays, also while it is silent (a slow attack).
        controller.report_instrument(track, status(note, 0, 0, 0.0));
        assert_eq!(controller.voice_times(track).len(), 1);
        // The release of a plugin counts no voice but sounds.
        controller.report_instrument(track, status(0, 0, 0, 0.2));
        assert!(controller.voice_times(track)[0].off.is_some());
        // The release of a built-in synth has a voice.
        controller.report_instrument(track, status(0, 0, 1, 0.0));
        assert_eq!(controller.voice_times(track).len(), 1);
        controller.report_instrument(track, status(0, 0, 0, 0.0));
        assert!(controller.voice_times(track).is_empty());
    }

    #[test]
    fn voice_times_follow_the_held_notes() {
        let start = Instant::now();
        let mut spans = Vec::new();
        // C4 and E4 start, E4 ends in the same report.
        update_spans(&mut spans, (1 << 60) | (1 << 64), 1 << 60, start);
        assert_eq!(spans.len(), 2);
        assert!(spans[0].off.is_none() && spans[1].off == Some(start));
        // A report without the start of C4 but with it held keeps it.
        let later = start + Duration::from_millis(30);
        update_spans(&mut spans, 0, 1 << 60, later);
        assert_eq!(spans.len(), 2);
        // C4 starts again: the old note ends, a new one starts.
        update_spans(&mut spans, 1 << 60, 1 << 60, later);
        assert_eq!(spans.iter().filter(|s| s.off.is_none()).count(), 1);
        // All notes end, and after the keep time they are gone.
        update_spans(&mut spans, 0, 0, later);
        assert!(spans.iter().all(|s| s.off.is_some()));
        update_spans(&mut spans, 0, 0, later + RELEASED_KEEP);
        assert!(spans.is_empty());
        // A held note that the reports missed comes in at the report time.
        update_spans(&mut spans, 0, 1 << 127, later);
        assert_eq!(spans[0].pitch, 127);
    }

    #[test]
    fn spectrum_belongs_to_the_scope_device() {
        let mut controller = offline_controller();
        let (eq, other) = (DeviceId(4), DeviceId(5));
        assert!(controller.spectrum(eq).is_none());
        controller.set_scope(Some(eq));
        assert_eq!(controller.scope(), Some(eq));
        assert!(controller.spectrum(eq).is_some());
        assert!(controller.spectrum(other).is_none());
        controller.set_scope(None);
        assert!(controller.spectrum(eq).is_none());
    }
}
