//! Control without the mouse: key mappings, tap tempo, tempo nudge and steps
//! through the undo history.

use std::time::{Duration, Instant};

use sounder_engine::Command;
use sounder_model::{HistoryMark, KeyMapping, LearnTarget};

use super::learn_input::{acting, stays};
use super::{Controller, NoticeKind};

/// The controller value of a pressed key and of a key toggle that is on.
const KEY_ON: u8 = 127;

/// The longest time between two taps of one tap tempo series.
const TAP_TIMEOUT: Duration = Duration::from_secs(2);

/// The number of taps that tap tempo keeps: the tempo is the mean of their intervals.
const MAX_TAPS: usize = 5;

/// The shortest time between two taps. A shorter tap is a bounce of the
/// button (or a double-click) and does not count.
const MIN_TAP_INTERVAL: Duration = Duration::from_millis(150);

/// The tempo change of a nudge as a part of the tempo.
const NUDGE: f64 = 0.03;

/// The state of tap tempo and tempo nudge.
#[derive(Debug, Default)]
pub(super) struct TempoTools {
    /// The times of the last taps, the oldest first.
    taps: Vec<Instant>,
    /// The direction of the nudge that is on: -1, 1, or 0 for no nudge.
    nudge: i8,
}

/// Give the tempo in BPM of taps at `times`, or `None` for less than two taps.
fn tap_bpm(times: &[Instant]) -> Option<f64> {
    let (first, last) = (times.first()?, times.last()?);
    let intervals = times.len().checked_sub(1).filter(|n| *n > 0)?;
    let seconds = last.duration_since(*first).as_secs_f64() / intervals as f64;
    (seconds > 0.0).then_some(60.0 / seconds)
}

impl Controller {
    // --- Key mappings ---

    /// Wait for a computer key to connect to `target`. The next key press makes the connection.
    pub fn start_key_learn(&mut self, target: LearnTarget) {
        self.cancel_learn();
        self.learn.key_waiting = Some(target);
    }

    /// The target that waits for a computer key, or `None`.
    pub fn key_learn_waiting(&self) -> Option<LearnTarget> {
        self.learn.key_waiting
    }

    /// The key mappings: the key name and the target.
    pub fn key_mappings(&self) -> &[(String, LearnTarget)] {
        &self.learn.keys
    }

    /// The key of the mapping of `target`, or `None`.
    pub fn mapped_key(&self, target: LearnTarget) -> Option<&str> {
        self.learn
            .keys
            .iter()
            .find(|(_, t)| *t == target)
            .map(|(key, _)| key.as_str())
    }

    /// Remove the key mapping of a target.
    pub fn forget_key(&mut self, target: LearnTarget) {
        self.learn.keys.retain(|(_, t)| *t != target);
    }

    /// Use a press of the key `key` (an `egui` key name). Connect a waiting
    /// target, or act on the targets of the key.
    ///
    /// A button target acts on each press. A switch or a choice gets its next value.
    /// Another target switches between its lowest and its highest value. A program button waits for the
    /// window or for [`Self::run_program_presses`]. Gives `true` if the key
    /// has a mapping or made one: then the piano and the shortcuts do not get it.
    pub fn press_key(&mut self, key: &str) -> bool {
        if let Some(target) = self.learn.key_waiting.take() {
            let waits = |old: &LearnTarget| stays(*old, target);
            let shared = self.learn.keys.iter().find(|(k, t)| k == key && waits(t));
            let shared = shared.map(|(_, old)| *old);
            self.learn
                .keys
                .retain(|(k, t)| *t != target && (k != key || waits(t)));
            self.learn.keys.push((key.to_owned(), target));
            self.notice(
                NoticeKind::Info,
                format!(
                    "Key map: the key {key} controls the {}{}.",
                    self.control_name(target),
                    self.shared_text(shared)
                ),
            );
            return true;
        }
        let targets: Vec<LearnTarget> = self
            .learn
            .keys
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, t)| *t)
            .collect();
        if targets.is_empty() {
            return false;
        }
        for target in acting(targets) {
            if self.takes_press(target) {
                self.press_value(target);
                continue;
            }
            let value = if target.is_button() {
                KEY_ON
            } else {
                let on = self.learn.key_toggles.entry(key.to_owned()).or_default();
                *on = !*on;
                if *on { KEY_ON } else { 0 }
            };
            self.apply_control(target, value);
        }
        true
    }

    /// The key mappings for the project file.
    pub(super) fn key_map(&self) -> Vec<KeyMapping> {
        self.learn
            .keys
            .iter()
            .filter(|(_, target)| !target.is_program())
            .map(|(key, target)| KeyMapping {
                key: key.clone(),
                target: *target,
            })
            .collect()
    }

    /// Use the key mappings of a project file. The program buttons keep theirs.
    pub(super) fn set_key_map(&mut self, map: &[KeyMapping]) {
        self.learn.key_waiting = None;
        self.learn.key_toggles.clear();
        self.learn.keys.retain(|(_, target)| target.is_program());
        let map = map.iter().filter(|m| !m.target.is_program());
        self.learn
            .keys
            .extend(map.map(|m| (m.key.clone(), m.target)));
    }

    // --- Tap tempo and nudge ---

    /// Use one tap of tap tempo at `now`. From the second tap, set the tempo
    /// to the mean of the last intervals. Gives the new tempo, or `None`.
    ///
    /// A pause of more than 2 s starts a new series.
    pub fn tap_tempo(&mut self, now: Instant) -> Option<f64> {
        let taps = &mut self.tempo_tools.taps;
        let since_last = taps.last().map(|last| now.duration_since(*last));
        if since_last.is_some_and(|time| time < MIN_TAP_INTERVAL) {
            return None;
        }
        if since_last.is_some_and(|time| time > TAP_TIMEOUT) {
            taps.clear();
        }
        taps.push(now);
        if taps.len() > MAX_TAPS {
            taps.remove(0);
        }
        let bpm = tap_bpm(taps)?;
        self.set_tempo(bpm);
        Some(self.settings.tempo)
    }

    /// Nudge the tempo while a nudge button is held: `1` faster, `-1` slower,
    /// `0` back to the set tempo. The set tempo and the undo history do not change.
    pub fn nudge(&mut self, direction: i8) {
        let direction = direction.signum();
        if direction == self.tempo_tools.nudge {
            return;
        }
        self.tempo_tools.nudge = direction;
        let speed = 1.0 + NUDGE * f64::from(direction);
        // The warped clips read their render faster or slower: no new render.
        self.send(Command::NudgeTempo(self.play_tempo() * speed));
    }

    // --- Undo history ---

    /// The number of undo steps.
    pub fn history_depth(&self) -> usize {
        self.history.len()
    }

    /// Give a mark of the current project state in the undo history.
    pub fn history_mark(&self) -> HistoryMark {
        self.history.mark()
    }

    /// Give the number of undo steps back to `mark`, or `None` if the undo
    /// history no longer has that state.
    pub fn history_steps_to(&self, mark: HistoryMark) -> Option<usize> {
        self.history.steps_to(mark)
    }

    /// Make one undo step with the name `label` from the undo steps after the
    /// first `from` steps (see [`sounder_model::History::squash`]).
    pub fn squash_history(&mut self, from: usize, label: &str) {
        self.history.squash(from, label);
    }

    /// The labels of the undo steps, the oldest first, and of the redo steps,
    /// the next redo first.
    pub fn history_labels(&self) -> (Vec<&str>, Vec<&str>) {
        (
            self.history.undo_labels().collect(),
            self.history.redo_labels().collect(),
        )
    }

    /// Go back or forward in the undo history by `steps`: a negative value
    /// undoes, a positive value redoes. Gives the number of steps done.
    pub fn step_history(&mut self, steps: i32) -> usize {
        self.stop_try();
        let mut done = 0;
        for _ in 0..steps.unsigned_abs() {
            let result = if steps < 0 { self.undo() } else { self.redo() };
            if result.is_err() {
                break;
            }
            done += 1;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use sounder_model::ChannelTarget;

    use super::*;

    #[test]
    fn tap_bpm_is_the_mean_interval() {
        let start = Instant::now();
        let taps: Vec<Instant> = (0..4)
            .map(|n| start + Duration::from_millis(500 * n))
            .collect();
        let bpm = tap_bpm(&taps).unwrap();
        assert!((bpm - 120.0).abs() < 1e-6);
        assert_eq!(tap_bpm(&taps[..1]), None);
        assert_eq!(tap_bpm(&[]), None);
    }

    #[test]
    fn tap_tempo_sets_tempo_and_restarts_after_a_pause() {
        let mut controller = super::super::offline_controller();
        let start = Instant::now();
        assert_eq!(controller.tap_tempo(start), None);
        let bpm = controller.tap_tempo(start + Duration::from_millis(600));
        assert!((bpm.unwrap() - 100.0).abs() < 1e-6);
        assert!((controller.settings().tempo - 100.0).abs() < 1e-6);
        // A bounce does not count.
        assert_eq!(
            controller.tap_tempo(start + Duration::from_millis(650)),
            None
        );
        // After a long pause, one tap is a new series and changes nothing.
        assert_eq!(controller.tap_tempo(start + Duration::from_secs(10)), None);
        assert!((controller.settings().tempo - 100.0).abs() < 1e-6);
    }

    #[test]
    fn nudge_keeps_the_set_tempo() {
        let mut controller = super::super::offline_controller();
        let tempo = controller.settings().tempo;
        controller.nudge(1);
        assert_eq!(controller.tempo_tools.nudge, 1);
        controller.nudge(0);
        assert_eq!(controller.tempo_tools.nudge, 0);
        assert_eq!(controller.settings().tempo, tempo);
    }

    #[test]
    fn key_learn_maps_and_toggles() {
        let mut controller = super::super::offline_controller();
        let track = controller.project.add_track("a");
        let target = LearnTarget::Mute(ChannelTarget::Track(track));
        assert!(!controller.press_key("Q"));
        controller.start_key_learn(target);
        assert!(controller.press_key("Q"));
        assert_eq!(controller.mapped_key(target), Some("Q"));
        assert!(!controller.project.track(track).unwrap().channel.mute);
        assert!(controller.press_key("Q"));
        assert!(controller.project.track(track).unwrap().channel.mute);
        assert!(controller.press_key("Q"));
        assert!(!controller.project.track(track).unwrap().channel.mute);
        // A second learn of the same key replaces the old target.
        controller.start_key_learn(LearnTarget::SceneDown);
        controller.press_key("Q");
        assert_eq!(controller.mapped_key(target), None);
        assert_eq!(controller.key_mappings().len(), 1);
        controller.forget_key(LearnTarget::SceneDown);
        assert!(controller.key_mappings().is_empty());
    }

    #[test]
    fn removing_a_track_removes_its_key_mappings() {
        let mut controller = super::super::offline_controller();
        let track = controller.project.add_track("a");
        controller.start_key_learn(LearnTarget::LaunchSlot(track, 0));
        controller.press_key("W");
        controller.remove_track(track).unwrap();
        assert!(controller.key_mappings().is_empty());
    }

    #[test]
    fn history_steps_go_back_and_forward() {
        let mut controller = super::super::offline_controller();
        controller.add_scene("a");
        controller.add_scene("b");
        let (undo, redo) = controller.history_labels();
        assert_eq!(undo.len(), 2);
        assert!(redo.is_empty());
        assert_eq!(controller.step_history(-5), 2);
        assert_eq!(controller.history_labels().1.len(), 2);
        assert_eq!(controller.step_history(1), 1);
        assert_eq!(controller.history_labels().0.len(), 1);
    }
}
