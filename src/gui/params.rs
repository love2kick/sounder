//! The parameter controls of the device panel.
//!
//! Each parameter is a knob (see [`sounder_ui::knob`]): drag up or down to
//! change the value, Shift + drag for fine steps, double-click to set the
//! default value. A single click opens a text field to type a value with its
//! unit. A stepped parameter is a menu. The right-click menu of each control
//! has the value, reset, favorite and MIDI learn items. A parameter that has
//! no effect now (for example the delay time while the delay follows the
//! tempo) is gray. A knob that a modulator moves shows a ring in the color of
//! the modulator, and in the map mode of a modulator a click on a control
//! makes it a target (see [`super::modulators`]). The rings and the card of
//! the modulations of a knob are in [`super::mod_card`].
//!
//! The knobs of a device are in sections, side by side. A built-in device has
//! a hand-made layout (see [`super::layouts`]). A plugin has the sections of
//! its parameter groups ([`ParamInfo::group`]). A plugin with many parameters
//! shows one section at a time, with a tab for each section, and its favorite
//! parameters in a row above the tabs.
//!
//! A section with an attack, a decay, a sustain and a release parameter of
//! one envelope shows the envelope shape above its knobs. A drag on the
//! shape changes the parameters (see [`sounder_ui::graphs::envelope_editor`]).

use std::fmt::Debug;
use std::hash::Hash;

use eframe::egui::{Id, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::DeviceId;
use sounder_model::{MacroTarget, RackOwner};
use sounder_plugin::Owner;
use sounder_ui::knob::KnobStyle;

use super::actions::Action;
use super::layouts::Layout as HandLayout;
use super::mod_kit::KitView;
use super::synth_skin::SynthSkin;
use crate::controller::{Controller, LearnTarget};

mod cell;
mod continuous;
mod control;
mod control_menu;
mod effect;
mod envelope;
mod knobs;
mod learn;
mod map_modes;
mod sections;
mod step_text;
mod stepped;
mod switches;
mod tabs;

pub use self::continuous::{turned, wheel_hint};
pub use self::control_menu::key_items;
pub use self::effect::inactive;
pub use self::knobs::{ExtraMenu, Reasons};
pub use self::sections::{Section, main_indices, sections};

/// The parameter count above which a device with sections shows one section at a time.
const TAB_LIMIT: usize = 24;

/// The most knob rows of a section before it gets more columns. Two rows
/// keep a device box with its preset row and piano strip in the default
/// device panel height (360 points).
const MAX_ROWS: usize = 2;

/// The most knob columns of a section.
const MAX_COLUMNS: usize = 4;

/// The device of a parameter that a macro of a rack can control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroSource {
    /// A device in a rack chain.
    Device(DeviceId),
    /// The instrument of chain `index` of an instrument rack.
    ChainInstrument(usize),
}

impl MacroSource {
    /// Give the macro target of parameter `index`.
    fn target(self, index: usize) -> MacroTarget {
        match self {
            Self::Device(id) => MacroTarget::Device(id, index),
            Self::ChainInstrument(chain) => MacroTarget::ChainInstrument(chain, index),
        }
    }
}

/// The targets of the controls of one device for [`show_device`].
pub struct ParamTarget<L, A> {
    /// Gives the MIDI learn target of parameter `index`, or `None` if the
    /// parameter cannot be learned.
    pub learn: L,
    /// Gives the action that sets parameter `index` to a value.
    pub action: A,
    /// The plugin whose favorites the controls change, or `None` for a
    /// device without favorites (the built-in devices).
    pub favorites_of: Option<Owner>,
    /// The indices of the favorite parameters.
    pub favorites: Vec<usize>,
    /// The rack whose macros can control the parameters, and the device in
    /// it. `None` for a device outside racks.
    pub mapping: Option<(RackOwner, MacroSource)>,
}

/// The parameters of one device in one frame, and what its controls do.
pub struct ParamView<'a, S, L, A> {
    /// The controller: the MIDI and key connections and the modulations.
    pub controller: &'a Controller,
    /// The salt of the IDs of the controls: one for each device.
    pub id_salt: S,
    /// The parameters.
    pub infos: &'a [ParamInfo],
    /// The current values. A missing value shows the default.
    pub values: &'a [f32],
    /// The targets of the controls.
    pub target: &'a ParamTarget<L, A>,
}

impl<S, L, A> ParamView<'_, S, L, A> {
    /// Give a value for each parameter.
    fn all_values(&self) -> Vec<f32> {
        (0..self.infos.len())
            .map(|index| {
                let value = self.values.get(index).copied();
                value.unwrap_or(self.infos[index].default)
            })
            .collect()
    }
}

/// How [`show_device`] shows the parameters of a device.
#[derive(Clone, Copy, Default)]
pub struct DevicePage<'a> {
    /// The hand-made layout of a built-in device, or `None` for the sections of the
    /// parameter groups.
    pub layout: Option<HandLayout>,
    /// The Mod kit of a synth with the kit: its rings and chip drops go on the knobs.
    pub kit: Option<&'a KitView<'a>>,
    /// The look of the knobs of a synth (see [`Knobs::with_skin`]).
    pub skin: Option<&'a SynthSkin>,
}

/// Show the knobs of a device in sections: the favorites, then one section with tabs or all
/// sections side by side.
pub fn show_device<S, L, A>(
    ui: &mut Ui,
    view: &ParamView<'_, S, L, A>,
    page: &DevicePage<'_>,
    actions: &mut Vec<Action>,
) where
    S: Hash + Debug + Copy,
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let all = view.all_values();
    let id = Id::unique(view.id_salt);
    let knobs = Knobs::new(view.controller, id, view.infos, &all, view.target)
        .with_kit(page.kit)
        .with_skin(page.skin);
    let favorites = &view.target.favorites;
    if !favorites.is_empty() {
        let section = Section {
            name: "Favorites",
            params: favorites.clone(),
        };
        ui.horizontal_top(|ui| knobs.section(ui, &section, favorites.len(), true, actions));
        // No separator: a horizontal line takes all the width of the chain.
        ui.add_space(6.0);
    }
    let sections = sections(view.infos, page.layout);
    if view.infos.len() > TAB_LIMIT && sections.len() > 1 {
        let tab_id = ui.scope_id().with((view.id_salt, "tab"));
        tabs::show(ui, &knobs, tab_id, &sections, actions);
        return;
    }
    sounder_ui::widgets::parts_row(ui, |ui, lines| {
        for (n, section) in sections.iter().enumerate() {
            if n > 0 {
                lines.next(ui);
            }
            let columns = section.params.len().div_ceil(MAX_ROWS);
            let columns = columns.clamp(1, MAX_COLUMNS);
            knobs.section(ui, section, columns, true, actions);
        }
    });
}

/// Show one row of knobs: the main parameters `names` of a collapsed box (see
/// [`main_indices`]).
pub fn show_main<S, L, A>(
    ui: &mut Ui,
    view: &ParamView<'_, S, L, A>,
    names: &[&str],
    actions: &mut Vec<Action>,
) where
    S: Hash + Debug + Copy,
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let params = main_indices(view.infos, names, &view.target.favorites);
    if params.is_empty() {
        return;
    }
    let all = view.all_values();
    let id = Id::unique((view.id_salt, "main"));
    let knobs = Knobs::new(view.controller, id, view.infos, &all, view.target);
    let section = Section { name: "", params };
    ui.horizontal_top(|ui| {
        knobs.section(ui, &section, section.params.len(), false, actions);
    });
}

/// The parameters and targets of one device, for the knob sections.
pub struct Knobs<'a, L, A> {
    controller: &'a Controller,
    id_salt: Id,
    infos: &'a [ParamInfo],
    values: &'a [f32],
    target: &'a ParamTarget<L, A>,
    extra_menu: Option<ExtraMenu<'a>>,
    reasons: Option<Reasons<'a>>,
    kit: Option<&'a KitView<'a>>,
    /// The names that replace the parameter names (a Sounder Patch names its knobs).
    names: Option<&'a [String]>,
    /// The knob style, the cell scale and the value font of the synth skin.
    look: Look,
}

/// The look of the knobs of a [`Knobs`] (see [`super::synth_skin::SynthSkin`]).
#[derive(Debug, Clone, Copy)]
struct Look {
    style: KnobStyle,
    scale: f32,
    /// Each step menu takes one column (a short form of a long step name).
    narrow_steps: bool,
    /// A step parameter with 4 or fewer steps shows its steps as switches.
    switches: bool,
    /// A step menu shows without its name and is one text row high.
    bare: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: KnobStyle::Ring,
            scale: 1.0,
            narrow_steps: false,
            switches: false,
            bare: false,
        }
    }
}

#[cfg(test)]
mod tests;
