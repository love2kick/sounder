//! The way of a message from a MIDI device to the targets of MIDI learn.
//!
//! A button acts one time for each press: a controller when its value goes from below 64 to 64
//! or more, a note at its start, a transport message when it comes. A release does nothing.
//! Some buttons send only 127, at each press: such a repeated 127 is a press too.
//!
//! A knob or a fader of the device sets a value. A knob sends hundreds of messages each second:
//! one tick uses only the last value of a source. A switch or a choice takes both: a controller
//! goes over its values, and each press of a note or a transport message gives the next one.

use std::collections::HashMap;
use std::time::Instant;

use sounder_model::{LearnTarget, MidiSource};

use super::{Controller, NoticeKind};
use crate::midi_io::{ControlEvent, LearnWait, clock_button};

/// The controller value from which a learned button is pressed.
const BUTTON_THRESHOLD: u8 = 64;

/// The value of a controller button that sends the same value at each press.
const FULL: u8 = 127;

/// The shortest time between two messages of a source that are two presses without a release, in
/// nanoseconds. Two ports of one device can send the same press.
const SAME_PRESS: u64 = 50_000_000;

/// The state of the buttons of the MIDI devices.
#[derive(Debug, Default)]
pub(super) struct Buttons(HashMap<MidiSource, Last>);

/// The last message of a source.
#[derive(Debug, Clone, Copy)]
struct Last {
    value: u8,
    time: u64,
    /// The source sent a value between 0 and 127: it is a knob, a fader or a pad with pressure.
    /// At its end it can repeat 127, for example as the coarse part of a 14-bit pair.
    moves: bool,
}

impl Buttons {
    /// Forget the values: another project opened, or a port closed.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Keep the value of `event`, and tell if it is a new press.
    fn press(&mut self, event: &ControlEvent) -> bool {
        let &ControlEvent {
            time,
            source,
            value,
            ..
        } = event;
        let last = self.0.get(&source).copied();
        let moves = last.is_some_and(|last| last.moves) || (1..FULL).contains(&value);
        self.0.insert(source, Last { value, time, moves });
        let Some(last) = last else {
            return value >= threshold(source);
        };
        let later = time.saturating_sub(last.time) >= SAME_PRESS;
        if !source.has_release() {
            return later;
        }
        let repeats = matches!(source, MidiSource::Control(..))
            && !moves
            && (last.value, value) == (FULL, FULL)
            && later;
        repeats || (value >= threshold(source) && last.value < threshold(source))
    }
}

/// The value from which a source is pressed.
fn threshold(source: MidiSource) -> u8 {
    match source {
        MidiSource::Control(..) => BUTTON_THRESHOLD,
        _ => 1,
    }
}

/// Give the targets of one source or key that act now. If the project and the program use the
/// same source, only the project acts: one press does one thing.
pub(super) fn acting(mut targets: Vec<LearnTarget>) -> Vec<LearnTarget> {
    if targets.iter().any(|target| !target.is_program()) {
        targets.retain(|target| !target.is_program());
    }
    targets
}

/// Tell if a mapping of `old` stays when its source or key goes to `new`. The mapping of a
/// program button waits while the project uses its source: it holds for all projects.
pub(super) fn stays(old: LearnTarget, new: LearnTarget) -> bool {
    old != new && old.is_program() && !new.is_program()
}

impl Controller {
    /// Use the messages from the MIDI inputs: connect a waiting target, or change the connected
    /// values.
    pub(super) fn handle_controls(&mut self) {
        let controls = self.midi.take_controls();
        if !controls.is_empty() {
            let followed = self.clock_ports();
            // The clock of the followed port starts and stops the song already.
            let twice =
                |event: &ControlEvent| followed(event.port) && event.source.moves_transport();
            self.apply_controls(controls.into_iter().filter(|e| !twice(e)).collect());
        }
        self.apply_slow_values(Instant::now());
        self.tell_midi_input();
        self.run_presses_without_window();
    }

    /// Use a start, stop or continue message of a port whose clock Sounder does not follow: it
    /// is a button of the device.
    pub(super) fn use_clock_button(
        &mut self,
        time: u64,
        port: u8,
        message: sounder_engine::MidiMessage,
    ) {
        if let Some((source, value)) = clock_button(message) {
            self.apply_controls(vec![ControlEvent {
                time,
                port,
                source,
                value,
            }]);
            self.run_presses_without_window();
        }
    }

    /// Tell the MIDI input which messages go only to MIDI learn, after a change.
    pub(super) fn tell_midi_input(&mut self) {
        let wait = match self.learn.waiting {
            None => LearnWait::Nothing,
            Some(target) if target.is_button() || self.takes_press(target) => LearnWait::Button,
            Some(_) => LearnWait::Value,
        };
        let changed = self.learn.sent.as_ref().is_none_or(|(sources, sent)| {
            *sent != wait
                || !sources
                    .iter()
                    .eq(self.learn.map.iter().map(|(source, _)| source))
        });
        if changed {
            let sources: Vec<MidiSource> = self.learn.map.iter().map(|(s, _)| *s).collect();
            self.midi.set_learned(sources.iter().copied(), wait);
            self.learn.sent = Some((sources, wait));
        }
    }

    /// Use messages of MIDI devices: connect a waiting target, or change the connected values.
    pub(super) fn apply_controls(&mut self, events: Vec<ControlEvent>) {
        let last: HashMap<MidiSource, usize> = (events.iter().enumerate())
            .map(|(n, event)| (event.source, n))
            .collect();
        for (n, event) in events.iter().enumerate() {
            let pressed = self.learn.buttons.press(event);
            let connects = !event.source.is_button() || pressed;
            let waiting = self.learn.waiting.filter(|target| {
                let takes = target.is_button() || self.takes_press(*target);
                connects && (takes || !event.source.is_button())
            });
            if let Some(target) = waiting {
                self.learn.waiting = None;
                self.connect(event.source, target);
                if target.is_program() || (event.source.is_button() && !target.is_button()) {
                    // The press that connects "Undo" or a switch changes nothing yet.
                    continue;
                }
            }
            let targets = self.learn.map.iter();
            let targets = targets.filter(|(source, _)| *source == event.source);
            for target in acting(targets.map(|(_, target)| *target).collect()) {
                if target.is_button() {
                    if pressed {
                        self.apply_control(target, event.value);
                    }
                } else if event.source.is_button() {
                    if pressed && self.takes_press(target) {
                        self.press_value(target);
                    }
                } else if last.get(&event.source) == Some(&n) {
                    // A later value of this tick goes over this one.
                    self.apply_value(target, event.value);
                }
            }
        }
    }

    /// Get a message of a MIDI device, for the tests without a device.
    #[cfg(test)]
    pub(crate) fn receive_for_tests(&mut self, source: MidiSource, value: u8) {
        self.midi.receive_for_tests(source, value);
    }

    /// Connect a source to a target. The old connections of both go away.
    fn connect(&mut self, source: MidiSource, target: LearnTarget) {
        let waits = |old: &LearnTarget| stays(*old, target);
        let shared = self
            .learn
            .map
            .iter()
            .find(|(s, t)| *s == source && waits(t));
        let shared = shared.map(|(_, old)| *old);
        self.learn
            .map
            .retain(|(s, t)| *t != target && (*s != source || waits(t)));
        self.learn.map.push((source, target));
        self.notice(
            NoticeKind::Info,
            format!(
                "MIDI learn: {source} controls the {}{}.",
                self.control_name(target),
                self.shared_text(shared)
            ),
        );
    }

    /// Tell that a source or a key of a program button `shared` has another target in this
    /// project, for the message of the new mapping.
    pub(super) fn shared_text(&self, shared: Option<LearnTarget>) -> String {
        shared.map_or_else(String::new, |old| {
            format!(
                " in this project. In other projects it controls the {}",
                self.control_name(old)
            )
        })
    }
}

mod values;

pub(super) use values::SlowValues;

#[cfg(test)]
mod tests;
