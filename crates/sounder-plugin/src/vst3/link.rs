//! The way of the values between the controller of a VST3 plugin and its
//! audio processor.
//!
//! The two parts of a VST3 plugin do not talk to each other about parameters:
//! the host carries the values. An edit in the plugin window goes from the
//! controller to the processor through a queue, and a value that Sounder sent
//! to the processor (a knob, automation, a modulator, an undo) goes to the
//! controller, so the window shows it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtrb::Producer;
use sounder_model::PluginParam;
use vst3::Steinberg::Vst::{ParamID, ParamValue};

use crate::processor::{KnownValues, ParamChange, ParamEdit};

/// The room of the queue to the audio thread. More edits wait on the UI thread.
pub(crate) const EDIT_QUEUE: usize = 1024;

/// The time after an edit in which the controller keeps its value: the audio
/// thread can still tell an older one.
const QUIET_TIME: Duration = Duration::from_millis(200);

/// The smallest difference of two normalized values.
const TOLERANCE: f64 = 1e-6;

/// One step of an edit in the controller of the plugin, with normalized values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ControllerEdit {
    pub(crate) id: ParamID,
    pub(crate) step: EditStep,
}

/// The kind of a [`ControllerEdit`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum EditStep {
    /// The user holds the control.
    Begin,
    /// A new value for the processor.
    Value(ParamValue),
    /// The user released the control.
    End,
    /// The processor has this value already, for example from a preset that the
    /// plugin loaded itself.
    Known(ParamValue),
}

/// Give the normalized value for `value` of the device.
pub(crate) fn normalized(param: &PluginParam, value: f32) -> ParamValue {
    let range = param.max - param.min;
    if range > 0.0 {
        f64::from(((value - param.min) / range).clamp(0.0, 1.0))
    } else {
        0.0
    }
}

/// Give the value of the device for a normalized value.
pub(crate) fn device_value(param: &PluginParam, normalized: ParamValue) -> f32 {
    param.min + normalized as f32 * (param.max - param.min)
}

/// Who moves a parameter now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hand {
    /// Sounder.
    Host,
    /// The user holds the control in the plugin window.
    Plugin,
    /// The user moved the control in the plugin window until a moment ago.
    PluginUntil(Instant),
}

/// The values of one parameter on the UI thread.
#[derive(Debug, Clone, Copy)]
struct Seen {
    hand: Hand,
    /// The last value of the processor that went to the controller. NaN: none.
    processor: f32,
    /// The normalized value that the controller had then, or after its last edit.
    controller: ParamValue,
}

/// The UI thread side of the way between the controller and the processor.
pub(crate) struct ControllerLink {
    params: Vec<PluginParam>,
    seen: Vec<Seen>,
    known: Arc<KnownValues>,
    queue: Producer<ControllerEdit>,
    /// The edits that found no room in the queue, for example because no audio runs.
    waiting: VecDeque<ControllerEdit>,
}

impl ControllerLink {
    /// Make the link for the parameters `params` of a running processor.
    pub(crate) fn new(
        params: &[PluginParam],
        known: Arc<KnownValues>,
        queue: Producer<ControllerEdit>,
    ) -> Self {
        let seen = Seen {
            hand: Hand::Host,
            processor: f32::NAN,
            controller: f64::NAN,
        };
        Self {
            params: params.to_vec(),
            seen: vec![seen; params.len()],
            known,
            queue,
            waiting: VecDeque::new(),
        }
    }

    /// Send an edit of the controller to the processor. Give the change for the
    /// project, or `None` for a parameter that Sounder does not show.
    pub(crate) fn edit(&mut self, edit: ControllerEdit, now: Instant) -> Option<ParamChange> {
        match self.waiting.back_mut() {
            // Without audio, only the last value of a drag has a meaning.
            Some(last) if last.id == edit.id && is_value(last) && is_value(&edit) => *last = edit,
            _ => self.waiting.push_back(edit),
        }
        self.flush();

        let index = self.params.iter().position(|p| p.id == edit.id)?;
        let seen = &mut self.seen[index];
        let quiet = Hand::PluginUntil(now + QUIET_TIME);
        let step = match edit.step {
            EditStep::Begin => {
                seen.hand = Hand::Plugin;
                ParamEdit::Begin
            }
            EditStep::Value(value) | EditStep::Known(value) => {
                if seen.hand != Hand::Plugin {
                    seen.hand = quiet;
                }
                seen.controller = value;
                ParamEdit::Value(device_value(&self.params[index], value))
            }
            EditStep::End => {
                seen.hand = quiet;
                ParamEdit::End
            }
        };
        Some(ParamChange { index, edit: step })
    }

    /// Send the waiting edits, as far as the queue has room.
    pub(crate) fn flush(&mut self) {
        while let Some(edit) = self.waiting.front() {
            if self.queue.push(*edit).is_err() {
                return;
            }
            self.waiting.pop_front();
        }
    }

    /// Give the controller `value` of the device for `param`, but do not move a
    /// control that the user holds in the plugin window. For `show` see [`Self::follow`].
    pub(crate) fn show(
        &mut self,
        param: &PluginParam,
        value: f32,
        show: impl FnOnce(ParamID, ParamValue) -> ParamValue,
    ) {
        let index = self.params.iter().position(|p| p.id == param.id);
        let seen = index.map(|index| &mut self.seen[index]);
        if seen.as_ref().is_some_and(|s| s.hand == Hand::Plugin) {
            return;
        }
        let controller = show(param.id, normalized(param, value));
        if let Some(seen) = seen {
            seen.controller = controller;
        }
    }

    /// Give the IDs of the held controls.
    pub(crate) fn held(&self) -> Vec<ParamID> {
        (self.params.iter().zip(&self.seen))
            .filter(|(_, seen)| seen.hand == Hand::Plugin)
            .map(|(param, _)| param.id)
            .collect()
    }

    /// Call `show` for each parameter with a new value in the processor: its ID
    /// and the normalized value. `show` gives it to the controller and tells
    /// the value that the controller has then.
    pub(crate) fn follow(
        &mut self,
        now: Instant,
        mut show: impl FnMut(ParamID, ParamValue) -> ParamValue,
    ) {
        for (index, (param, seen)) in self.params.iter().zip(&mut self.seen).enumerate() {
            match seen.hand {
                Hand::Plugin => continue,
                Hand::PluginUntil(end) if now < end => continue,
                Hand::PluginUntil(_) => seen.hand = Hand::Host,
                Hand::Host => {}
            }
            let value = self.known.get(index);
            if value.is_nan() || value == seen.processor {
                continue;
            }
            seen.processor = value;
            seen.controller = show(param.id, normalized(param, value));
        }
    }

    /// Give the parameters that the controller changed without an edit, for
    /// example with a preset. `value` gives the normalized value that the controller has.
    pub(crate) fn changed(
        &self,
        mut value: impl FnMut(ParamID) -> ParamValue,
    ) -> Vec<ControllerEdit> {
        (self.params.iter().zip(&self.seen))
            .filter_map(|(param, seen)| {
                let now = value(param.id);
                // NaN: the controller has no value of Sounder yet.
                ((now - seen.controller).abs() > TOLERANCE).then_some(ControllerEdit {
                    id: param.id,
                    step: EditStep::Known(now),
                })
            })
            .collect()
    }
}

fn is_value(edit: &ControllerEdit) -> bool {
    matches!(edit.step, EditStep::Value(_))
}

/// Tell if two normalized values are the same for a control.
pub(crate) fn same(a: ParamValue, b: ParamValue) -> bool {
    (a - b).abs() <= TOLERANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(id: u32, min: f32, max: f32) -> PluginParam {
        PluginParam {
            id,
            name: format!("P{id}"),
            min,
            max,
            default: min,
            stepped: false,
            steps: Vec::new(),
            unit: String::new(),
            module: String::new(),
        }
    }

    fn link(
        room: usize,
    ) -> (
        ControllerLink,
        rtrb::Consumer<ControllerEdit>,
        Arc<KnownValues>,
    ) {
        let known = KnownValues::new(2);
        let (queue, edits) = rtrb::RingBuffer::new(room);
        let params = [param(10, 0.0, 2.0), param(20, 0.0, 1.0)];
        (
            ControllerLink::new(&params, Arc::clone(&known), queue),
            edits,
            known,
        )
    }

    fn step(id: u32, step: EditStep) -> ControllerEdit {
        ControllerEdit { id, step }
    }

    /// Give the values that the controller gets.
    fn followed(link: &mut ControllerLink, now: Instant) -> Vec<(ParamID, ParamValue)> {
        let mut shown = Vec::new();
        link.follow(now, |id, value| {
            shown.push((id, value));
            value
        });
        shown
    }

    #[test]
    fn values_convert_both_ways() {
        let pan = param(1, -1.0, 1.0);
        assert_eq!(normalized(&pan, 0.5), 0.75);
        assert_eq!(normalized(&pan, 9.0), 1.0);
        assert_eq!(device_value(&pan, 0.75), 0.5);
        assert_eq!(normalized(&param(1, 1.0, 1.0), 1.0), 0.0);
    }

    #[test]
    fn edits_go_to_the_processor_and_the_project() {
        let (mut link, mut edits, _) = link(8);
        let now = Instant::now();
        let changes: Vec<_> = [EditStep::Begin, EditStep::Value(0.25), EditStep::End]
            .into_iter()
            .map(|s| link.edit(step(10, s), now).unwrap())
            .map(|change| (change.index, change.edit))
            .collect();
        assert_eq!(
            changes,
            [
                (0, ParamEdit::Begin),
                (0, ParamEdit::Value(0.5)),
                (0, ParamEdit::End)
            ]
        );
        // The processor also gets a parameter that Sounder does not show.
        assert!(link.edit(step(99, EditStep::Value(1.0)), now).is_none());
        let sent: Vec<_> = std::iter::from_fn(|| edits.pop().ok()).collect();
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[1], step(10, EditStep::Value(0.25)));
        assert_eq!(sent[3].id, 99);
    }

    #[test]
    fn a_full_queue_keeps_the_last_value_and_the_end() {
        let (mut link, mut edits, _) = link(1);
        let now = Instant::now();
        link.edit(step(10, EditStep::Begin), now);
        for value in 0..100 {
            link.edit(step(10, EditStep::Value(f64::from(value) / 100.0)), now);
        }
        link.edit(step(10, EditStep::End), now);
        let mut sent = Vec::new();
        while let Ok(edit) = edits.pop() {
            sent.push(edit.step);
            link.flush();
        }
        assert_eq!(
            sent,
            [EditStep::Begin, EditStep::Value(0.99), EditStep::End]
        );
    }

    #[test]
    fn the_controller_follows_only_free_controls() {
        let (mut link, _edits, known) = link(8);
        let start = Instant::now();
        assert_eq!(followed(&mut link, start), [], "no value yet");
        known.set(0, 1.0);
        known.set(1, 0.5);
        assert_eq!(followed(&mut link, start), [(10, 0.5), (20, 0.5)]);
        assert_eq!(followed(&mut link, start), [], "nothing new");

        link.edit(step(10, EditStep::Begin), start);
        assert_eq!(link.held(), [10]);
        known.set(0, 2.0);
        assert_eq!(followed(&mut link, start), [], "the user holds it");
        let held = param(10, 0.0, 2.0);
        link.show(&held, 0.0, |_, _| panic!("the user holds it"));

        link.edit(step(10, EditStep::End), start);
        assert!(link.held().is_empty());
        assert_eq!(followed(&mut link, start), [], "the processor can be late");
        assert_eq!(followed(&mut link, start + QUIET_TIME), [(10, 1.0)]);
    }

    #[test]
    fn a_preset_of_the_plugin_gives_only_changed_values() {
        let (mut link, _edits, known) = link(8);
        assert_eq!(link.changed(|_| 0.7), [], "the controller has no value yet");
        known.set(0, 1.0);
        known.set(1, 0.5);
        followed(&mut link, Instant::now());
        let changed = link.changed(|id| if id == 10 { 0.5 } else { 0.7 });
        assert_eq!(changed, [step(20, EditStep::Known(0.7))]);
    }
}
