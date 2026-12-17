//! The visual feedback of the devices for the views: output peaks, gain
//! reduction, voices, MIDI activity, CPU load and the spectrum of one device.
//!
//! The engine sends the meter values of each device and instrument about
//! every 30 ms. One device at a time sends its output samples for the
//! spectrum display: the device panel tells which one (the first open tuner
//! or spectrum, else the first open EQ or filter of the channel that it
//! shows). For a tuner, the controller also finds the pitch of the samples.
//!
//! One instrument at a time sends its output samples too: the synth panel
//! shows them as a scope and a spectrum.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sounder_engine::{Command, DeviceId, DeviceKind, DeviceStatus, InstrumentStatus, TrackId};
use sounder_ui::spectrum::Spectrum;

use super::Controller;

/// The time that the MIDI activity mark stays on after a note start.
const ACTIVITY_HOLD: Duration = Duration::from_millis(150);

/// The time between two spectrum analyses.
const SPECTRUM_INTERVAL: Duration = Duration::from_millis(30);

/// The number of the newest instrument samples that the controller keeps for the scope.
pub const WAVE_SAMPLES: usize = 4096;

/// The level under which the scope sees silence (about -90 dB).
const SILENCE: f32 = 3.2e-5;

/// The feedback state of the controller. See the module documentation.
pub(crate) struct Feedback {
    devices: HashMap<DeviceId, DeviceStatus>,
    instruments: HashMap<TrackId, InstrumentStatus>,
    /// The time of the last note start of each MIDI track.
    notes: HashMap<TrackId, Instant>,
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

    /// Keep the meter values of an instrument.
    pub(crate) fn instrument(&mut self, track: TrackId, status: InstrumentStatus) {
        if status.notes {
            self.notes.insert(track, Instant::now());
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
    use sounder_engine::{DeviceId, InstrumentStatus, TrackId};

    use crate::controller::offline_controller;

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
