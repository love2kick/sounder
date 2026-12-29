//! The live pictures of the synth MDRC: the waves, the levels, the cutoff and the table steps.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sounder_mdrc::LiveSound;
use sounder_model::TrackId;
use sounder_plugin::Owner;

use super::Controller;

/// The age of values that the synth does not write again: it does not run now, for example on a
/// frozen track.
const OLD: Duration = Duration::from_millis(250);

/// The last values that the window read. It can show more than one MDRC: the device panel and the
/// large windows.
#[derive(Default)]
pub(super) struct LastSounds {
    /// The values in the list form.
    values: Vec<f32>,
    /// The count of the write of each track, and the time of the first read of this write.
    reads: HashMap<TrackId, (u32, Instant)>,
    /// The values that a test reports.
    #[cfg(test)]
    reported: HashMap<TrackId, LiveSound>,
}

impl LastSounds {
    /// Tell if the write `count` of `track` is new or young at the time `now`.
    fn is_fresh(&mut self, track: TrackId, count: u32, now: Instant) -> bool {
        let read = self.reads.entry(track).or_insert((count, now));
        if read.0 != count {
            *read = (count, now);
        }
        now - read.1 < OLD
    }
}

impl Controller {
    /// Give the live sound of the MDRC of `track`, and ask for the next one: the synth measures only
    /// while something reads it.
    ///
    /// Give `None` while no audio output runs, for another instrument, and for a synth in its own
    /// process.
    pub fn live_sound(&self, track: TrackId) -> Option<LiveSound> {
        let mut last = self.live_sound.borrow_mut();
        #[cfg(test)]
        if let Some(sound) = last.reported.get(&track) {
            return Some(sound.clone());
        }
        if !self.output.is_running() {
            return None;
        }
        last.values.resize(LiveSound::VALUES, 0.0);
        let owner = Owner::Instrument(track);
        let count = self.plugins.live_values(owner, &mut last.values)?;
        if !last.is_fresh(track, count, Instant::now()) {
            return None;
        }
        LiveSound::from_values(&last.values)
    }
}

#[cfg(test)]
impl Controller {
    /// Let the MDRC of `track` sound without an audio output, for the window tests.
    pub(crate) fn report_live_sound(&mut self, track: TrackId, sound: LiveSound) {
        self.live_sound.get_mut().reported.insert(track, sound);
    }
}

#[cfg(test)]
mod tests {
    use super::super::offline_controller;
    use super::*;

    #[test]
    fn no_sound_shows_without_an_output() {
        let mut c = offline_controller();
        assert_eq!(c.live_sound(TrackId(1)), None);
        c.report_live_sound(TrackId(1), LiveSound::default());
        assert_eq!(c.live_sound(TrackId(1)), Some(LiveSound::default()));
        assert_eq!(c.live_sound(TrackId(2)), None);
    }

    #[test]
    fn values_without_a_new_write_get_old() {
        let (mut last, start) = (LastSounds::default(), Instant::now());
        let track = TrackId(1);
        assert!(last.is_fresh(track, 2, start));
        assert!(last.is_fresh(track, 2, start + OLD / 2));
        assert!(!last.is_fresh(track, 2, start + OLD));
        assert!(last.is_fresh(track, 4, start + OLD));
        assert!(
            last.is_fresh(TrackId(2), 4, start + 3 * OLD),
            "another synth"
        );
        // Two synths in the window: each has its own time.
        assert!(!last.is_fresh(track, 4, start + 3 * OLD));
    }
}
