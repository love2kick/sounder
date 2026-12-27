//! The changes of the targets of a modulator.

use sounder_engine::DeviceId;
use sounder_model::AutomationTarget;

use crate::controller::{Controller, LearnTarget};

/// A change of the targets of a modulator.
#[derive(Debug, Clone, PartialEq)]
pub enum ModulationAction {
    /// Set the amount of a target of a modulator, add it, or remove it (`None`).
    Amount(DeviceId, AutomationTarget, Option<f32>),
    /// Set if a target of a modulator moves to both sides of its value.
    Polarity(DeviceId, AutomationTarget, bool),
    /// Start the map mode of a modulator: the next click on a knob makes a target. `None` ends it.
    MapMode(Option<DeviceId>),
    /// Make the parameter of a clicked control a target of the modulator in the map mode.
    MapControl(LearnTarget),
    /// Add an LFO that moves the parameter of a control.
    AddLfoOn(LearnTarget),
}

impl ModulationAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Amount(device, target, amount) => {
                controller.set_modulation(device, target, amount)?;
            }
            Self::Polarity(device, target, bipolar) => {
                controller.set_modulation_polarity(device, target, bipolar)?;
            }
            Self::MapMode(device) => controller.set_modulation_mapping(device),
            Self::MapControl(control) => {
                controller.map_modulation(control)?;
            }
            Self::AddLfoOn(control) => {
                controller.add_lfo_on(control)?;
            }
        }
        Ok(())
    }
}
