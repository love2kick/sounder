//! The monitor of the person: "Dim", "Mono", the reference and the listening time.
//!
//! All of it changes only what comes out of the outputs 1 and 2 of the audio device
//! (see `sounder_engine::MonitorState`). It is not in the project and makes no undo step.
//! "Dim", "Mono" and "Ref" are off at each start. The window keeps the [`MonitorChoices`]
//! in the settings.
//!
//! The reference plays in place of the mix, with the metronome, the count-in, the test
//! tone and the played notes. A preview of the browser sounds on top of it. A try of a
//! sound and a recording need the song: they turn "Ref" off with a message.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_dsp::loudness::Loudness;
use sounder_engine::{Command, MonitorState, MonitorStatus, Reference};
use sounder_io::import::{ImportError, ImportedAudio, ImportedSource};

use super::{Controller, NoticeKind};
use crate::importer::{ImportKind, MAX_REFERENCE_SECONDS, ReferenceFacts};
use crate::overview::Peaks;

/// The levels of "Dim" in dB.
pub const DIM_LEVELS: [f32; 3] = [-6.0, -12.0, -20.0];

/// The level of "Dim" at the first start in dB.
pub const DEFAULT_DIM: f32 = -12.0;

/// The number of last reference files.
pub const MAX_REFERENCES: usize = 5;

/// The step of the keys in the reference in seconds.
pub const REFERENCE_STEP: f64 = 10.0;

/// The loudness of the mix in LUFS before the person played one.
const DEFAULT_MIX: f32 = -14.0;

/// A mix under this loudness in LUFS counts as silent: a match would play the
/// reference without an audible sound.
const SILENT_MIX: f32 = -50.0;

/// The shortest reference in seconds: the fades at its end need room.
const SHORTEST_REFERENCE: f64 = 1.0;

/// The largest sample of a silent output: -60 dBFS.
const SILENCE: f32 = 0.001;

/// The silence that ends the listening time.
const BREAK: Duration = Duration::from_secs(5 * 60);

/// The longest time between two reports with sound that counts as sound: an idle
/// window reads the reports every 2 s.
const REPORT_GAP: Duration = Duration::from_secs(10);

/// The choices of the monitor that the settings file keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorChoices {
    /// The level of "Dim" in dB.
    pub dim_db: f32,
    /// Tells if the reference gets the loudness of the mix.
    pub match_loudness: bool,
    /// The last reference files, the newest first: the first one is the reference.
    pub files: Vec<PathBuf>,
}

impl Default for MonitorChoices {
    fn default() -> Self {
        Self {
            dim_db: DEFAULT_DIM,
            match_loudness: true,
            files: Vec::new(),
        }
    }
}

impl MonitorChoices {
    /// Give choices that a hand edit of the settings cannot make wrong.
    pub fn checked(mut self) -> Self {
        self.dim_db = checked_dim(self.dim_db);
        self.files.truncate(MAX_REFERENCES);
        self
    }
}

/// Give a level of "Dim" that is quieter than the mix and not silent.
fn checked_dim(db: f32) -> f32 {
    if db.is_finite() {
        db.clamp(-40.0, -1.0)
    } else {
        DEFAULT_DIM
    }
}

/// A reference in memory.
#[derive(Debug, Clone)]
pub struct LoadedReference {
    path: PathBuf,
    buffer: Arc<AudioBuffer>,
    facts: ReferenceFacts,
}

impl LoadedReference {
    /// The file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The overview of the full file.
    pub fn peaks(&self) -> &Peaks {
        &self.facts.peaks
    }

    /// The number of frames.
    pub fn frames(&self) -> usize {
        self.buffer.frames()
    }

    /// The length in seconds.
    pub fn seconds(&self) -> f64 {
        self.buffer.frames() as f64 / f64::from(self.buffer.sample_rate().max(1))
    }
}

/// The time that the person listens without a break.
#[derive(Debug, Default)]
pub(super) struct ListeningTime {
    total: Duration,
    last_sound: Option<SystemTime>,
}

impl ListeningTime {
    /// Note a report of the engine at `now`. The clock of the system also counts a sleep of
    /// the computer.
    fn note(&mut self, now: SystemTime, sound: bool) {
        let pause = self.pause(now);
        if pause >= BREAK {
            self.total = Duration::ZERO;
        }
        if sound {
            if pause <= REPORT_GAP {
                self.total += pause;
            }
            self.last_sound = Some(now);
        }
    }

    /// The time since the last sound.
    fn pause(&self, now: SystemTime) -> Duration {
        self.last_sound
            .and_then(|last| now.duration_since(last).ok())
            .unwrap_or_default()
    }

    /// The full minutes with sound since the last break.
    fn minutes(&self, now: SystemTime) -> u64 {
        if self.pause(now) >= BREAK {
            0
        } else {
            self.total.as_secs() / 60
        }
    }
}

/// The state of the monitor.
#[derive(Debug, Default)]
pub(super) struct MonitorControl {
    choices: MonitorChoices,
    dim: bool,
    mono: bool,
    /// Tells if "Ref" is on. While the file loads, the mix plays.
    hear: bool,
    loaded: Option<LoadedReference>,
    /// The file that loads.
    loading: Option<PathBuf>,
    /// The position in the reference in seconds.
    position: f64,
    /// The gain of the reference in dB since the last change to it.
    gain_db: f32,
    /// The last short-term loudness of the mix that was not silent, in LUFS.
    mix: Option<f32>,
    /// The buffers that the engine got. The UI thread frees each one after the engine
    /// let it go.
    buffers: Vec<Arc<AudioBuffer>>,
    listening: ListeningTime,
}

/// Give the gain of the reference in dB: its loudness gets equal to the mix. Never over 0 dB.
fn reference_gain(mix: Option<f32>, reference: Option<f32>, matched: bool) -> f32 {
    match reference {
        Some(reference) if matched => (mix.unwrap_or(DEFAULT_MIX) - reference).min(0.0),
        _ => 0.0,
    }
}

impl MonitorControl {
    /// Note a report of the loudness meter of the master. A song that ended or did not
    /// start yet keeps the last value.
    pub(super) fn note_mix(&mut self, loudness: &Loudness) {
        if loudness.momentary > SILENT_MIX && loudness.short_term > SILENT_MIX {
            self.mix = Some(loudness.short_term);
        }
    }

    /// Note a report of the output.
    pub(super) fn note_output(&mut self, status: MonitorStatus, now: SystemTime) {
        self.listening.note(now, status.peak > SILENCE);
        if let (Some(frame), Some(loaded)) = (status.reference_frame, &self.loaded) {
            self.position = frame as f64 / f64::from(loaded.buffer.sample_rate().max(1));
        }
    }

    /// The gain of the output.
    fn output_gain(&self) -> f32 {
        if self.dim {
            db_to_gain(self.choices.dim_db)
        } else {
            1.0
        }
    }

    /// Give the reference for the engine from the last position, or `None` without one.
    fn reference(&self) -> Option<Reference> {
        let loaded = self.loaded.as_ref()?;
        let rate = f64::from(loaded.buffer.sample_rate());
        Some(Reference {
            buffer: Arc::clone(&loaded.buffer),
            frame: (self.position * rate) as usize,
            gain: db_to_gain(self.gain_db),
        })
    }
}

impl Controller {
    /// Use the choices of the settings file.
    pub fn set_monitor_choices(&mut self, choices: MonitorChoices) {
        self.monitor.choices = choices.checked();
        self.send_monitor_output();
    }

    /// The choices for the settings file.
    pub fn monitor_choices(&self) -> &MonitorChoices {
        &self.monitor.choices
    }

    /// Tell if "Dim" is on.
    pub fn dim(&self) -> bool {
        self.monitor.dim
    }

    /// Make the output quieter by [`MonitorChoices::dim_db`], or not.
    pub fn set_dim(&mut self, on: bool) {
        self.monitor.dim = on;
        self.send_monitor_output();
    }

    /// Set the level of "Dim" in dB, from -40 to -1.
    pub fn set_dim_db(&mut self, db: f32) {
        self.monitor.choices.dim_db = checked_dim(db);
        self.send_monitor_output();
    }

    /// Tell if "Mono" is on.
    pub fn mono(&self) -> bool {
        self.monitor.mono
    }

    /// Play the mean of left and right on both sides, or not.
    pub fn set_mono(&mut self, on: bool) {
        self.monitor.mono = on;
        self.send_monitor_output();
    }

    fn send_monitor_output(&mut self) {
        let (gain, mono) = (self.monitor.output_gain(), self.monitor.mono);
        self.send(Command::SetOutput { gain, mono });
    }

    /// The reference file: the one that loads, the one in memory, or the last one of the
    /// settings.
    pub fn reference_file(&self) -> Option<&Path> {
        let monitor = &self.monitor;
        let loading = monitor.loading.as_deref();
        loading
            .or(monitor.loaded.as_ref().map(LoadedReference::path))
            .or(monitor.choices.files.first().map(PathBuf::as_path))
    }

    /// The reference in memory, or `None`.
    pub fn loaded_reference(&self) -> Option<&LoadedReference> {
        self.monitor.loaded.as_ref()
    }

    /// Tell if a reference file loads now.
    pub fn reference_loads(&self) -> bool {
        self.monitor.loading.is_some()
    }

    /// Tell if "Ref" is on: the reference plays in place of the mix, or it plays when its
    /// file is in memory.
    pub fn hears_reference(&self) -> bool {
        self.monitor.hear
    }

    /// The position in the reference in seconds.
    pub fn reference_position(&self) -> f64 {
        self.monitor.position
    }

    /// Give the loudness values of the reference for people, for example
    /// "Reference  -8.1 LUFS · mix -13.4 LUFS · gain  -5.3 dB". Each number has a fixed width.
    pub fn reference_loudness_text(&self) -> String {
        let monitor = &self.monitor;
        let lufs = |value: Option<f32>| {
            value.map_or_else(|| "    –".to_owned(), |value| format!("{value:>5.1}"))
        };
        let own = monitor.loaded.as_ref().and_then(|l| l.facts.loudness);
        // While the reference sounds, its gain is the one of the last change to it.
        let gain = if monitor.hear && monitor.loaded.is_some() {
            monitor.gain_db
        } else {
            reference_gain(monitor.mix, own, monitor.choices.match_loudness)
        };
        let gain = own.map(|_| gain);
        format!(
            "Reference {} LUFS · mix {} LUFS · gain {} dB",
            lufs(own),
            lufs(monitor.mix),
            lufs(gain)
        )
    }

    /// Use another reference file. It loads in the background, and the old one plays until
    /// the new one is in memory.
    pub fn choose_reference(&mut self, path: PathBuf) {
        self.monitor.loading = Some(path.clone());
        let rate = self.import_rate();
        self.importer.start(path, ImportKind::Reference, rate);
    }

    /// Load the reference file of the settings, if no reference is in memory.
    pub fn load_reference(&mut self) {
        if self.monitor.loaded.is_none()
            && self.monitor.loading.is_none()
            && let Some(path) = self.monitor.choices.files.first()
        {
            self.choose_reference(path.clone());
        }
    }

    /// Play the reference in place of the mix, or the mix again. The reference goes on from
    /// its last position. The transport does not change.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no reference file.
    pub fn hear_reference(&mut self, on: bool) -> Result<(), String> {
        if on && self.reference_file().is_none() {
            return Err("Choose a reference file first: right-click Ref.".into());
        }
        self.monitor.hear = on;
        if on {
            self.load_reference();
        }
        self.send_reference_state();
        Ok(())
    }

    /// Match the loudness of the reference to the mix, or play the file as it is.
    pub fn set_reference_match(&mut self, on: bool) {
        self.monitor.choices.match_loudness = on;
        if self.monitor.hear {
            self.send_reference_state();
        }
    }

    /// Go to a position in the reference in seconds.
    pub fn seek_reference(&mut self, seconds: f64) {
        let Some(loaded) = &self.monitor.loaded else {
            return;
        };
        // The last second stays: the end of the file starts it again.
        let position = seconds.clamp(0.0, (loaded.seconds() - 1.0).max(0.0));
        let frame = (position * f64::from(loaded.buffer.sample_rate())) as usize;
        self.monitor.position = position;
        self.send(Command::SeekReference(frame));
    }

    /// Set the gain of now and tell the engine what plays.
    fn send_reference_state(&mut self) {
        let monitor = &mut self.monitor;
        let gain = monitor.loaded.as_ref().filter(|_| monitor.hear).map(|l| {
            let matched = monitor.choices.match_loudness;
            reference_gain(monitor.mix, l.facts.loudness, matched)
        });
        if let Some(gain) = gain {
            monitor.gain_db = gain;
        }
        self.send(Command::HearReference(gain.map(db_to_gain)));
    }

    /// Turn "Ref" off for something that needs the song. `why` completes the message.
    pub(super) fn leave_reference(&mut self, why: &str) {
        if self.monitor.hear {
            self.monitor.hear = false;
            self.send_reference_state();
            self.notice(
                NoticeKind::Info,
                format!("\"Ref\" is off: {why} needs the song."),
            );
        }
    }

    /// Use the audio of a finished [`ImportKind::Reference`].
    pub(super) fn finish_reference(
        &mut self,
        path: PathBuf,
        result: Result<ImportedAudio, ImportError>,
        facts: Option<ReferenceFacts>,
    ) {
        if self.monitor.loading.as_ref() != Some(&path) {
            // The person chose another file meanwhile.
            return;
        }
        let audio = match result {
            Ok(audio) if audio.sample_rate != self.import_rate() => {
                // The output got another sample rate during the load.
                self.choose_reference(path);
                return;
            }
            Ok(audio) => match (audio.source, facts) {
                (ImportedSource::Memory(buffer), Some(facts)) => Ok((buffer, facts)),
                _ => Err("The file is not in memory. Choose it again.".to_owned()),
            },
            Err(ImportError::TooLong) => Err(format!(
                "The file is longer than {} minutes.",
                MAX_REFERENCE_SECONDS / 60
            )),
            Err(error) => Err(format!("Sounder cannot read it: {error}.")),
        };
        let audio = audio.and_then(|(buffer, facts)| {
            let loaded = LoadedReference {
                path: path.clone(),
                buffer,
                facts,
            };
            let long = loaded.seconds() >= SHORTEST_REFERENCE;
            long.then_some(loaded)
                .ok_or_else(|| "The file is shorter than 1 second.".to_owned())
        });
        self.monitor.loading = None;
        let loaded = match audio {
            Ok(loaded) => loaded,
            Err(error) => {
                let name = path.display();
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot use {name} as the reference. {error}"),
                );
                // An older reference in memory goes on.
                if self.monitor.loaded.is_none() {
                    self.monitor.hear = false;
                    self.send_reference_state();
                }
                return;
            }
        };
        let monitor = &mut self.monitor;
        // The same file at a new sample rate goes on from its position.
        if monitor.loaded.as_ref().is_none_or(|old| old.path != path) {
            monitor.position = 0.0;
        }
        monitor.choices.files.retain(|file| *file != path);
        monitor.choices.files.insert(0, path);
        monitor.choices.files.truncate(MAX_REFERENCES);
        monitor.gain_db = reference_gain(
            monitor.mix,
            loaded.facts.loudness,
            monitor.choices.match_loudness,
        );
        // The importer gives the same buffer for a file that is still in memory.
        let mut known = monitor.buffers.iter();
        if !known.any(|b| Arc::ptr_eq(b, &loaded.buffer)) {
            monitor.buffers.push(Arc::clone(&loaded.buffer));
        }
        monitor.loaded = Some(loaded);
        if let Some(reference) = self.monitor.reference() {
            self.send(Command::SetReference(reference));
        }
        self.send_reference_state();
    }

    /// Give the state for a new engine at a sample rate in Hz. A reference at another sample
    /// rate loads again, and the mix plays until then.
    pub(super) fn monitor_state(&mut self, rate: u32) -> MonitorState {
        let monitor = &self.monitor;
        let (gain, mono, hear_reference) = (monitor.output_gain(), monitor.mono, monitor.hear);
        let old = monitor.loaded.as_ref();
        let wrong = old.filter(|l| l.buffer.sample_rate() != rate);
        let reload = wrong.map(|l| l.path.clone());
        let reference = monitor.reference().filter(|_| reload.is_none());
        if let Some(path) = reload
            && monitor.loading.is_none()
        {
            self.monitor.loading = Some(path.clone());
            self.importer.start(path, ImportKind::Reference, rate);
        }
        MonitorState {
            gain,
            mono,
            reference,
            hear_reference,
        }
    }

    /// Give the engine the state again after a lost command.
    pub(super) fn resync_monitor(&mut self) {
        self.send_monitor_output();
        let rate = self.import_rate();
        let reference = self.monitor.reference();
        if let Some(reference) = reference.filter(|r| r.buffer.sample_rate() == rate) {
            self.send(Command::SetReference(reference));
        }
        let gain = (self.monitor.hear && self.monitor.loaded.is_some())
            .then(|| db_to_gain(self.monitor.gain_db));
        self.send(Command::HearReference(gain));
    }

    /// Free the references that the engine does not use any more.
    pub(super) fn monitor_tick(&mut self) {
        self.monitor.buffers.retain(|b| Arc::strong_count(b) > 1);
    }

    /// The full minutes with sound at the output since the last silence of 5 minutes.
    pub fn listening_minutes(&self) -> u64 {
        self.monitor.listening.minutes(SystemTime::now())
    }

    /// Act as if the person listened for `minutes` minutes up to now, for tests and pictures.
    pub fn listen_for(&mut self, minutes: u64) {
        self.monitor.listening = ListeningTime {
            total: Duration::from_secs(minutes * 60),
            last_sound: Some(SystemTime::now()),
        };
    }

    /// Give the listening time as "1:12" from `after` minutes on, or `None` before that and
    /// for "Off".
    pub fn listening_text(&self, after: Option<u32>) -> Option<String> {
        let minutes = self.listening_minutes();
        (minutes >= u64::from(after?)).then(|| format!("{}:{:02}", minutes / 60, minutes % 60))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::offline_controller;

    /// Acceptance test 4 (LS-29).
    #[test]
    fn the_reference_gets_the_loudness_of_the_mix_and_no_boost() {
        assert!((reference_gain(Some(-13.4), Some(-8.1), true) + 5.3).abs() < 1e-5);
        // Before a mix played: -14 LUFS.
        assert_eq!(reference_gain(None, Some(-8.0), true), -6.0);
        assert_eq!(reference_gain(Some(-6.0), Some(-9.0), true), 0.0);
        assert_eq!(reference_gain(Some(-20.0), Some(-8.0), false), 0.0);
        assert_eq!(reference_gain(Some(-20.0), None, true), 0.0);
        // A song that ends or did not start keeps the last loudness.
        let mut monitor = MonitorControl::default();
        let mut report = |momentary, short_term| {
            monitor.note_mix(&Loudness {
                momentary,
                short_term,
                ..Loudness::default()
            });
            monitor.mix
        };
        assert_eq!(report(f32::NEG_INFINITY, f32::NEG_INFINITY), None);
        assert_eq!(report(-12.0, -13.0), Some(-13.0));
        assert_eq!(report(-90.0, -24.0), Some(-13.0));
        assert_eq!(report(-12.0, f32::NEG_INFINITY), Some(-13.0));
        assert_eq!(report(-20.0, -19.0), Some(-19.0));
    }

    /// Acceptance test 6 (LS-30), with a test clock.
    #[test]
    fn the_listening_time_counts_sound_and_ends_with_a_break() {
        let mut c = offline_controller();
        let start = SystemTime::now() - Duration::from_secs(20_000);
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let sound = MonitorStatus {
            peak: 0.1,
            reference_frame: None,
        };
        let silent = MonitorStatus::default();
        for second in (0..=61 * 60).step_by(2) {
            c.monitor.note_output(sound, at(second));
        }
        assert_eq!(c.monitor.listening.minutes(at(3_660)), 61);
        // A silence of 4 minutes counts not as sound and not as a break.
        for second in (3_662..3_900).step_by(2) {
            c.monitor.note_output(silent, at(second));
        }
        c.monitor.note_output(sound, at(3_900));
        assert_eq!(c.monitor.listening.minutes(at(3_900)), 61);
        // 5 minutes: the time starts again, also without a report (a sleep).
        assert_eq!(c.monitor.listening.minutes(at(4_199)), 61);
        assert_eq!(c.monitor.listening.minutes(at(4_200)), 0);
        c.monitor.note_output(sound, at(4_200));
        c.monitor.note_output(sound, at(4_205));
        assert_eq!(c.monitor.listening.total, Duration::from_secs(5));
        // A clock that goes back does no harm.
        c.monitor.note_output(sound, at(100));
        assert_eq!(c.monitor.listening.total, Duration::from_secs(5));

        c.listen_for(61);
        assert_eq!(c.listening_text(Some(60)).as_deref(), Some("1:01"));
        assert_eq!(c.listening_text(Some(90)), None);
        assert_eq!(c.listening_text(None), None);
        c.listen_for(59);
        assert_eq!(c.listening_text(Some(60)), None);
        assert_eq!(c.listening_text(Some(45)).as_deref(), Some("0:59"));
    }

    fn demo(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("demo/audio")
            .join(name)
    }

    /// Run ticks until no reference loads.
    fn wait(c: &mut Controller) {
        let start = std::time::Instant::now();
        while c.reference_loads() {
            assert!(start.elapsed().as_secs() < 60, "the load hangs");
            c.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// LS-28: the file loads in the background, "Ref" waits for it, and the last files stay.
    #[test]
    fn a_reference_loads_and_plays_from_its_last_position() {
        let mut c = offline_controller();
        assert!(c.hear_reference(true).unwrap_err().contains("right-click"));
        assert!(!c.hears_reference());
        let path = demo("vocal_word_up.wav");
        c.set_monitor_choices(MonitorChoices {
            files: vec![path.clone()],
            ..MonitorChoices::default()
        });
        c.sent.clear();
        c.hear_reference(true).unwrap();
        assert!(c.hears_reference() && c.reference_loads());
        assert_eq!(c.sent, ["HearReference(None)"], "the mix until then");
        wait(&mut c);
        assert!(c.sent[1].starts_with("SetReference(") && c.sent[1].contains("frame: 0"));
        assert!(c.sent[2].starts_with("HearReference(Some("), "{:?}", c.sent);
        let loaded = c.loaded_reference().unwrap();
        assert_eq!(loaded.path(), path);
        let seconds = loaded.seconds();
        assert!(loaded.facts.loudness.is_some() && loaded.peaks().blocks() > 10);
        // The mix has no value yet: -14 LUFS.
        let gain = reference_gain(None, loaded.facts.loudness, true);
        assert_eq!(c.monitor.gain_db, gain);
        assert!(c.reference_loudness_text().contains("mix     – LUFS"));
        c.set_reference_match(false);
        assert_eq!(c.sent.last().unwrap(), "HearReference(Some(1.0))");

        // The engine tells the position. A new device at the same rate goes on from there.
        c.monitor.note_output(
            MonitorStatus {
                peak: 0.2,
                reference_frame: Some(24_000),
            },
            SystemTime::now(),
        );
        assert_eq!(c.reference_position(), 0.5);
        c.set_dim(true);
        let state = c.monitor_state(48_000);
        assert!(state.hear_reference && (state.gain - 0.2512).abs() < 1e-4);
        assert_eq!(state.reference.unwrap().frame, 24_000);
        // Another rate: the file loads again, and the engine starts with the mix.
        let state = c.monitor_state(44_100);
        assert!(state.reference.is_none() && c.reference_loads());
        // This test has no device at that rate: the load runs again for 48 kHz.
        wait(&mut c);
        assert_eq!(c.reference_position(), 0.5);

        c.seek_reference(1.0e9);
        assert!((c.reference_position() - (seconds - 1.0)).abs() < 1e-9);
        c.seek_reference(-3.0);
        assert_eq!(c.reference_position(), 0.0);
        // The engine has no part of the old buffers here: they go away.
        c.monitor_tick();
        assert_eq!(c.monitor.buffers.len(), 1);
        assert_eq!(c.monitor_choices().files, [path]);
        assert_eq!(c.history_depth(), 0);
        c.stop_all_sound();
        assert!(!c.hears_reference());
        c.shutdown();
    }

    /// Edge case: a file that is gone gives one message, and "Ref" goes off.
    #[test]
    fn a_reference_that_is_gone_gives_one_message() {
        let mut c = offline_controller();
        let gone = PathBuf::from("/nowhere/song.wav");
        c.set_monitor_choices(MonitorChoices {
            files: vec![gone.clone()],
            ..MonitorChoices::default()
        });
        c.take_notices();
        c.hear_reference(true).unwrap();
        wait(&mut c);
        assert!(!c.hears_reference() && c.loaded_reference().is_none());
        let notices = c.take_notices();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(notices[0].text.contains("/nowhere/song.wav"));
        // The disk of the file can come back: the list keeps it.
        assert_eq!(c.reference_file(), Some(gone.as_path()));
        // A bad file does not take a good reference away.
        c.choose_reference(demo("vocal_word_up.wav"));
        wait(&mut c);
        c.hear_reference(true).unwrap();
        c.choose_reference(demo("drums/kick.wav"));
        wait(&mut c);
        assert!(c.take_notices()[0].text.contains("shorter than 1 second"));
        assert!(c.hears_reference());
        assert_eq!(
            c.reference_file(),
            Some(demo("vocal_word_up.wav").as_path())
        );
        c.shutdown();
    }

    /// A try and a recording need the song: "Ref" goes off with a message. A preview does not.
    #[test]
    fn what_needs_the_song_turns_the_reference_off() {
        use crate::browser::BrowserItem;
        use crate::controller::{NewTrack, Place, TryRequest, TrySound, TryView};
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        c.choose_reference(demo("vocal_word_up.wav"));
        wait(&mut c);
        c.take_notices();
        c.hear_reference(true).unwrap();
        c.preview(&BrowserItem::Sample(demo("drums/kick.wav")))
            .unwrap();
        assert!(c.hears_reference());
        c.try_sound(TryRequest {
            sound: TrySound::Default,
            name: "Synth".into(),
            place: Place::NewTrack,
            view: TryView::Browser,
            chord: false,
        })
        .unwrap();
        assert!(!c.hears_reference());
        assert!(c.take_notices().iter().any(|n| n.text.contains("a try")));
        c.drop_try();
        c.hear_reference(true).unwrap();
        c.insert_scene(0).unwrap();
        c.record_slot(track, 0).unwrap();
        assert!(!c.hears_reference());
        let notices = c.take_notices();
        assert!(notices.iter().any(|n| n.text.contains("a recording")));
        assert_eq!(
            c.sent
                .iter()
                .filter(|s| *s == "HearReference(None)")
                .count(),
            3,
            "the load, the try and the recording"
        );
        c.shutdown();
    }

    #[test]
    fn the_choices_are_safe() {
        for (db, safe) in [
            (-6.0, -6.0),
            (12.0, -1.0),
            (-90.0, -40.0),
            (f32::NAN, -12.0),
        ] {
            let choices = MonitorChoices {
                dim_db: db,
                files: vec![PathBuf::from("a"); 9],
                ..MonitorChoices::default()
            };
            let choices = choices.checked();
            assert_eq!(
                (choices.dim_db, choices.files.len()),
                (safe, MAX_REFERENCES)
            );
        }
    }
}
