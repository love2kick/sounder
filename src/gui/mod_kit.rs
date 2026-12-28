//! The Mod kit of one instrument for its panel: the view of its patch ([`KitView`]), the controls of
//! one route and the level of a kit envelope.
//!
//! The parts that show the kit:
//!
//! - The source rail ([`super::source_rail`]): drag a source onto a knob, or
//!   click the source and then the knob, and a new route modulates the knob
//!   with 50 % ([`super::mod_connect`]). A drag on the knob then sets the depth.
//! - The rings of the routes on the knobs ([`super::knob_routes`]) and the card that edits a route
//!   ([`super::mod_card`]).
//! - The route list and the editors of the kit modulators ([`super::mod_page`]).
//!
//! Each change sends the full new patch ([`SynthAction::SetMods`]). The controller
//! makes one undo step of fast changes of the same routes.

use eframe::egui::{Id, Ui};
use sounder_modkit::curve::bend;
use sounder_modkit::{EnvDef, ModPatch, Route, Source, Target};
use sounder_ui::cell;
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};

use super::actions::{Action, SynthAction};
use super::synth_voices::Voices;
use crate::controller::mods::{ModOwner, ModPlace};
use crate::gui::info::Hint;

/// The payload of a drag of a source of the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitSource(pub Source);

/// The Mod kit of one instrument for the panel.
pub struct KitView<'a> {
    /// The instrument.
    pub owner: ModOwner,
    /// The patch, the parameters and the kit of the synth.
    pub place: ModPlace<'a>,
    /// The notes of the instrument for the live values, or `None` for an
    /// instrument in a rack chain.
    pub voices: Option<Voices>,
    /// The values from -1 to 1 of the LFOs of the synth itself now (from
    /// LFO 1), `None` for an LFO without a live value.
    pub own_lfos: Vec<Option<f32>>,
}

impl KitView<'_> {
    pub(super) fn mods(&self) -> &ModPatch {
        &self.place.mods
    }

    /// Push the action that replaces the patch with a copy that `change` changes.
    pub(super) fn edit(&self, actions: &mut Vec<Action>, change: impl FnOnce(&mut ModPatch)) {
        let mut mods = self.mods().clone();
        change(&mut mods);
        actions.push(SynthAction::SetMods(self.owner, mods).into());
    }

    /// Give the routes on parameter `index` with their route indices.
    pub(super) fn routes_on(&self, index: usize) -> impl Iterator<Item = (usize, &Route)> {
        self.mods()
            .routes
            .iter()
            .enumerate()
            .filter(move |(_, r)| r.target == Target::Param(index as u16))
    }

    /// Give the name of `source` in this synth.
    pub(super) fn name(&self, source: Source) -> &'static str {
        self.place.kit.source_name(source)
    }
}

/// Show the amount, the polarity, the on switch and the remove button of route `index`.
pub(super) fn route_controls(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    route: Route,
    actions: &mut Vec<Action>,
) {
    let mut amount = route.amount;
    let slider = cell::slider_cell(
        ui,
        &mut amount,
        -1.0..=1.0,
        &signed_percent(route.amount),
        SIGNED_PERCENT_CHARS,
    )
    .hint("The amount: a part of the range of the knob. Double-click: 0.");
    if slider.changed() || slider.double_clicked() {
        let amount = if slider.double_clicked() { 0.0 } else { amount };
        view.edit(actions, |m| m.routes[index].amount = amount);
    }
    let mut bipolar = route.bipolar;
    if ui
        .checkbox(&mut bipolar, "±")
        .hint("Bipolar: a source from 0 to 1 moves the knob to both sides")
        .changed()
    {
        view.edit(actions, |m| m.routes[index].bipolar = bipolar);
    }
    let mut on = route.on;
    if ui
        .checkbox(&mut on, "On")
        .hint("Turn the route off to hear the sound without it. It keeps its settings.")
        .changed()
    {
        view.edit(actions, |m| m.routes[index].on = on);
    }
    if ui
        .small_button("🗑")
        .hint("Remove the route (and the routes on its amount)")
        .clicked()
    {
        view.edit(actions, |m| m.remove_route(index));
        ui.close();
    }
}

/// The kind of kit modulator that the editor shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Editor {
    Lfo(usize),
    Env(usize),
    Lane(usize),
}

/// Give the ID of the selected editor tab of the kit of `owner`.
pub(super) fn editor_id(owner: ModOwner) -> Id {
    Id::unique(("kit editor tab", owner))
}

/// Give the level of a DAHDSR envelope at `t` seconds, with the note
/// released at `hold` seconds.
pub(super) fn env_level(env: &EnvDef, t: f32, hold: f32) -> f32 {
    let held = |t: f32| {
        let mut t = t - env.delay;
        if t < 0.0 {
            return 0.0;
        }
        if t < env.attack {
            return bend(t / env.attack, env.attack_curve);
        }
        t -= env.attack + env.hold;
        if t < 0.0 {
            return 1.0;
        }
        if t < env.decay {
            return 1.0 - (1.0 - env.sustain) * bend(t / env.decay, env.decay_curve);
        }
        env.sustain
    };
    if t < hold {
        return held(t);
    }
    let from = held(hold);
    let t = t - hold;
    if t >= env.release {
        return 0.0;
    }
    from * (1.0 - bend(t / env.release.max(1e-6), env.release_curve))
}
