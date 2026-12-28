//! The points of the EQ: add a point, the start of a new EQ, and the point
//! that the user listens to.

use sounder_dsp::effects::eq;
use sounder_engine::{Command, DeviceId, DeviceKind, model_params};
use sounder_model::{AutomationTarget, LearnTarget, MacroTarget};

use super::Controller;

/// The numbers of points that a new EQ can start with.
pub const START_POINTS: [usize; 2] = [3, 5];

/// The state of the EQ functions that is not in the project.
#[derive(Debug, Clone, Copy)]
pub(super) struct EqState {
    /// The number of points of a new EQ (see [`START_POINTS`]).
    start_points: usize,
    /// The point (from 0) that the user listens to.
    listening: Option<(DeviceId, usize)>,
}

impl Default for EqState {
    fn default() -> Self {
        Self {
            start_points: 5,
            listening: None,
        }
    }
}

impl Controller {
    /// Set the number of points of a new EQ: 3, or 5 for all other numbers.
    pub fn set_eq_start_points(&mut self, points: usize) {
        self.eq.start_points = if points == 3 { 3 } else { 5 };
    }

    /// The number of points of a new EQ.
    pub fn eq_start_points(&self) -> usize {
        self.eq.start_points
    }

    /// Give the place (from 0) that a new point at `hz` takes: the first place
    /// without a point that nothing controls, else the first one without a
    /// point. `None` if all points are in use or the device is no EQ.
    pub fn free_eq_point(&self, id: DeviceId, hz: f32) -> Option<usize> {
        let device = self
            .project
            .device(id)
            .filter(|device| device.kind == DeviceKind::Eq)?;
        let infos = model_params(device);
        let free = |n: &usize| {
            let state = eq::POINT[*n].state;
            let value = device.params.get(state).copied();
            value.unwrap_or(infos[state].default) == eq::STATE_NONE
        };
        // An EQ of an older project can have points that do not reach `hz`.
        let reaches = |n: &usize| {
            let info = &infos[eq::POINT[*n].freq];
            (info.min..=info.max).contains(&hz)
        };
        let places = || (0..eq::POINTS).filter(free);
        places()
            .filter(reaches)
            .find(|n| {
                let params = eq::POINT[*n].all();
                !params.iter().any(|index| self.is_controlled(id, *index))
            })
            .or_else(|| places().find(reaches))
            .or_else(|| places().next())
    }

    /// Tell if automation, a MIDI controller, a key, a macro or a modulator
    /// controls a device parameter.
    pub(super) fn is_controlled(&self, id: DeviceId, index: usize) -> bool {
        let target = AutomationTarget::Device(id, index);
        let learn = LearnTarget::Device(id, index);
        let source = MacroTarget::Device(id, index);
        self.project.all_lanes().any(|lane| lane.target == target)
            || self.learn.map.iter().any(|(_, other)| *other == learn)
            || self.learn.keys.iter().any(|(_, other)| *other == learn)
            || !self.modulations_on(learn).is_empty()
            || self
                .rack_of_device(id)
                .and_then(|owner| self.project.rack(owner))
                .is_some_and(|rack| rack.maps.iter().any(|map| map.target == source))
    }

    /// Add a bell to an EQ in one undo step. Give its place (from 0, see
    /// [`Self::free_eq_point`]).
    ///
    /// # Errors
    ///
    /// Gives a message if the device is no EQ or all points are in use.
    pub fn add_eq_point(&mut self, id: DeviceId, hz: f32, gain: f32) -> Result<usize, String> {
        let is_eq = (self.project.device(id)).is_some_and(|device| device.kind == DeviceKind::Eq);
        if !is_eq {
            return Err(format!("Device {id} is not an EQ. Select an EQ."));
        }
        let point = self.free_eq_point(id, hz).ok_or_else(|| {
            format!(
                "All {} points are in use. Remove a point first.",
                eq::POINTS
            )
        })?;
        let place = eq::POINT[point];
        let kind = eq::PointType::Bell;
        let changes = [
            (place.freq, hz),
            (place.gain, gain),
            (place.q, kind.default_q()),
            (place.kind, kind.value()),
            (place.state, eq::STATE_ON),
        ];
        self.edit_device(id, "Add EQ point", &changes)?;
        Ok(point)
    }

    /// Listen to one point of an EQ (from 0), or to the full sound (`None`).
    /// The project does not change, and an export never has it.
    pub fn listen_eq_point(&mut self, point: Option<(DeviceId, usize)>) {
        let old = std::mem::replace(&mut self.eq.listening, point);
        if old == point {
            return;
        }
        if let Some((id, _)) = old {
            self.send(Command::SetDeviceParam(id, eq::LISTEN, 0.0));
        }
        if let Some((id, point)) = point {
            let number = (point + 1) as f32;
            self.send(Command::SetDeviceParam(id, eq::LISTEN, number));
        }
    }

    /// The point of an EQ that the user listens to.
    pub fn eq_listening(&self) -> Option<(DeviceId, usize)> {
        self.eq.listening
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::ChannelTarget;
    use sounder_model::AutomationOwner;

    use super::*;
    use crate::controller::{DeviceChoice, offline_controller};

    /// A controller with a new EQ on the master.
    fn with_eq(points: usize) -> (Controller, DeviceId) {
        let mut c = offline_controller();
        c.set_eq_start_points(points);
        let choice = DeviceChoice::Builtin(DeviceKind::Eq);
        let id = c
            .insert_device(ChannelTarget::Master, None, &choice)
            .unwrap();
        (c, id)
    }

    fn params(c: &Controller, id: DeviceId) -> Vec<f32> {
        c.project().device(id).unwrap().params.clone()
    }

    #[test]
    fn a_new_eq_starts_with_the_points_of_the_setting() {
        for (points, state) in [(3, eq::STATE_NONE), (5, eq::STATE_ON)] {
            let (c, id) = with_eq(points);
            let params = params(&c, id);
            assert_eq!(params, eq::start_values(points));
            assert_eq!(params[eq::POINT[4].state], state);
        }
        assert_eq!(with_eq(7).0.eq_start_points(), 5);
    }

    #[test]
    fn a_new_point_goes_to_a_place_that_nothing_controls() {
        let (mut c, id) = with_eq(3);
        assert_eq!(c.free_eq_point(id, 500.0), Some(3));
        let lane = AutomationTarget::Device(id, eq::POINT[3].q);
        c.add_automation_lane(AutomationOwner::Master, lane)
            .unwrap();
        assert_eq!(c.free_eq_point(id, 500.0), Some(4));
        let learn = LearnTarget::Device(id, eq::POINT[4].freq);
        c.learn
            .map
            .push((sounder_model::MidiSource::Control(0, 20), learn));
        assert_eq!(c.free_eq_point(id, 500.0), Some(5));

        let depth = c.history_depth();
        let before = params(&c, id);
        assert_eq!(c.add_eq_point(id, 500.0, 4.0), Ok(5));
        let place = eq::POINT[5];
        let now = params(&c, id);
        let values = place.all().map(|index| now[index]);
        assert_eq!(values, [500.0, 4.0, 1.0, 0.0, eq::STATE_ON]);
        assert_eq!(c.history_depth(), depth + 1);
        c.undo().unwrap();
        assert_eq!(params(&c, id), before);

        // The places with a control come last. Then there is no place.
        for expected in [5, 6, 7, 3, 4] {
            assert_eq!(c.add_eq_point(id, 500.0, 0.0), Ok(expected));
        }
        assert_eq!(c.free_eq_point(id, 500.0), None);
        let error = c.add_eq_point(id, 500.0, 0.0).unwrap_err();
        assert!(error.starts_with("All 8 points are in use."), "{error}");
    }

    #[test]
    fn listen_changes_neither_the_project_nor_the_history() {
        let (mut c, id) = with_eq(5);
        let (before, depth) = (params(&c, id), c.history_depth());
        c.listen_eq_point(Some((id, 2)));
        assert_eq!(c.eq_listening(), Some((id, 2)));
        c.listen_eq_point(None);
        assert_eq!(c.eq_listening(), None);
        assert_eq!((params(&c, id), c.history_depth()), (before, depth));
    }
}
