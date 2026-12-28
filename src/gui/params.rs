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

use eframe::egui::{ComboBox, Id, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::DeviceId;
use sounder_model::{MacroTarget, RackOwner};
use sounder_plugin::Owner;
use sounder_ui::knob::KnobStyle;

use super::actions::Action;
use super::knob_link;
use super::layouts::Layout as HandLayout;
use crate::controller::{Controller, LearnTarget};
use crate::gui::info::Hint;

mod cell;
mod continuous;
mod control;
mod control_menu;
mod effect;
mod knobs;
mod learn;
mod sections;
mod step_text;
mod stepped;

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

/// The section count above which a menu replaces the tabs.
const TAB_LIMIT_SECTIONS: usize = 6;

/// The knob rows of the section that a tab shows.
const TAB_ROWS: usize = 2;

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

/// Show the knobs of a device in sections.
///
/// `layout` is the hand-made layout of a built-in device, or `None` for the
/// sections of the parameter groups. `values` has the current values (a
/// missing value shows the default). `kit` is the Mod kit of a synth with
/// the kit: its rings and chip drops go on the knobs. `skin` is the look of
/// the knobs of a synth (see [`Knobs::with_skin`]).
#[expect(
    clippy::too_many_arguments,
    reason = "the panel needs the parameters, their values, the layout and the targets of one device"
)]
pub fn show_device<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    id_salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    infos: &[ParamInfo],
    values: &[f32],
    layout: Option<HandLayout>,
    target: &ParamTarget<L, A>,
    kit: Option<&super::mod_kit::KitView<'_>>,
    skin: Option<&super::synth_skin::SynthSkin>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let all: Vec<f32> = (0..infos.len())
        .map(|index| values.get(index).copied().unwrap_or(infos[index].default))
        .collect();
    let knobs = Knobs::new(controller, Id::unique(id_salt), infos, &all, target)
        .with_kit(kit)
        .with_skin(skin);
    let sections = sections(infos, layout);
    if !target.favorites.is_empty() {
        let favorites = Section {
            name: "Favorites",
            params: target.favorites.clone(),
        };
        ui.horizontal_top(|ui| {
            knobs.section(ui, &favorites, target.favorites.len(), true, actions);
        });
        // No separator: a horizontal line takes all the width of the chain.
        ui.add_space(6.0);
    }
    if infos.len() > TAB_LIMIT && sections.len() > 1 {
        let tab_id = ui.scope_id().with((id_salt, "tab"));
        let mut tab = ui.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
        tab = tab.min(sections.len() - 1);
        if let Some(index) = knob_link::wanted_index(ui.ctx(), infos.len(), &target.learn)
            && let Some(wanted) = sections.iter().position(|s| s.params.contains(&index))
        {
            tab = wanted;
        }
        let name = |n: usize| {
            let name = sections[n].name;
            if name.is_empty() { "Other" } else { name }
        };
        ui.horizontal(|ui| {
            if sections.len() <= TAB_LIMIT_SECTIONS {
                for n in 0..sections.len() {
                    ui.selectable_value(&mut tab, n, name(n));
                }
            } else {
                // Many sections: a menu keeps the box narrow.
                ui.label("Section");
                ComboBox::from_id_salt(tab_id)
                    .selected_text(name(tab))
                    .show_ui(ui, |ui| {
                        for n in 0..sections.len() {
                            ui.selectable_value(&mut tab, n, name(n));
                        }
                    });
                if ui.small_button("◀").hint("Previous section").clicked() {
                    tab = tab.checked_sub(1).unwrap_or(sections.len() - 1);
                }
                if ui.small_button("▶").hint("Next section").clicked() {
                    tab = (tab + 1) % sections.len();
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(tab_id, tab));
        // The tab names the section: no header. Two rows keep the box low.
        let section = &sections[tab];
        let columns = section.params.len().div_ceil(TAB_ROWS).max(MAX_COLUMNS);
        ui.horizontal_top(|ui| knobs.section(ui, section, columns, false, actions));
    } else {
        sounder_ui::widgets::parts_row(ui, |ui, lines| {
            for (n, section) in sections.iter().enumerate() {
                if n > 0 {
                    lines.next(ui);
                }
                let columns = section
                    .params
                    .len()
                    .div_ceil(MAX_ROWS)
                    .clamp(1, MAX_COLUMNS);
                knobs.section(ui, section, columns, true, actions);
            }
        });
    }
}

/// Show one row of knobs: the main parameters of a collapsed box (see
/// [`main_indices`]). The other arguments are the same as for [`show_device`].
#[expect(
    clippy::too_many_arguments,
    reason = "the row needs the parameters, their values, the names and the targets of one device"
)]
pub fn show_main<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    id_salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    infos: &[ParamInfo],
    values: &[f32],
    names: &[&str],
    target: &ParamTarget<L, A>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let params = main_indices(infos, names, &target.favorites);
    if params.is_empty() {
        return;
    }
    let all: Vec<f32> = (0..infos.len())
        .map(|index| values.get(index).copied().unwrap_or(infos[index].default))
        .collect();
    let knobs = Knobs::new(
        controller,
        Id::unique((id_salt, "main")),
        infos,
        &all,
        target,
    );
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
    kit: Option<&'a super::mod_kit::KitView<'a>>,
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
