//! The instrument section of the device panel: the parameters of the
//! instrument of a MIDI track, and the sample of a sampler.
//!
//! The title bar shows the MIDI activity of the track, the number of voices
//! that play, the output peak and the CPU load of the instrument. The
//! built-in synths have a preset header below it, and the synth version 2
//! has its own panel (see [`super::synth_panel`]).

use eframe::egui::{self, RichText, Ui};
use sounder_engine::{InstrumentKind, instrument_model_params};
use sounder_model::TrackModel;
use sounder_plugin::Owner;

use self::piano::piano;
pub use self::piano::{KeysState, keys_state_id};
#[cfg(test)]
pub use self::sample::put_sampler_zone;
pub use self::sample::sampler_at;
use self::sample::{sample_warp, sample_zone};
use super::actions::{Action, InstrumentAction, ShowAction};
use super::devices::{plugin_status, preset_bar};
use super::mod_kit::KitView;
use super::params::{self, DevicePage, ParamTarget, ParamView};
use super::sound_chooser::SoundGoal;
use super::{layouts, synth_header};
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, LearnTarget, Place};
use crate::gui::info::Hint;

mod piano;
mod sample;

/// How to play the instrument with the computer keyboard.
const KEYS_HINT: &str = "Press A to L to play (Z and X: octave) · Ctrl+Shift+K: keys off.";

/// The characters of the voice count cell: `99 voices`.
const VOICES_CHARS: usize = 9;

/// The characters of the unison part of the voice count cell: ` · 16 unison`.
const UNISON_CHARS: usize = 12;

/// Show the instrument of a MIDI track. Add the actions of the user to `actions`.
///
/// `keys` tells if the computer keyboard plays notes: the track that it plays
/// then shows how to play. `preset_favorites` are the favourite browser items of the
/// settings, for the preset browser of the synth header.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    keys: bool,
    preset_favorites: &[String],
    actions: &mut Vec<Action>,
) {
    let Some(instrument) = &track.instrument else {
        ui.label(RichText::new("No instrument").strong());
        ui.weak("The notes go only to the MIDI output.");
        if ui
            .button("Set instrument…")
            .hint("Find an instrument, a preset or a drum kit for this track")
            .clicked()
        {
            actions.push(ShowAction::ChooseSound(SoundGoal::Replace(track.id)).into());
        }
        input_controls(ui, controller, track, actions);
        return;
    };
    let owner = Owner::Instrument(track.id);
    let header = synth_header::has_header(controller, owner);
    let mut collapsed = false;
    // The tools of a drum machine go into the title row if it has room.
    let mut tools_row = instrument.kind == InstrumentKind::Drums;
    let status = controller.instrument_status(track.id);
    ui.horizontal(|ui| {
        collapsed = super::devices::collapse_toggle(
            ui,
            controller,
            sounder_model::CollapsedBox::Instrument(track.id),
            actions,
        );
        sounder_ui::widgets::activity_dot(ui, controller.midi_activity(track.id))
            .hint("MIDI activity: lights up when a note starts");
        let mut title = instrument.name().to_owned();
        if let Some(preset) = controller.preset_name(owner) {
            title = format!("{title} · {preset}");
        }
        ui.label(RichText::new(title).strong())
            .hint("Click the box to select the instrument: Delete removes it.");
        if !collapsed {
            if instrument.plugin.is_some() {
                plugin_status(ui, controller, owner, actions);
            } else if !header {
                preset_bar(ui, controller, owner, actions);
            }
        }
        if ui
            .small_button("Replace…")
            .hint("Find another instrument, preset or drum kit for this track. The clips stay")
            .clicked()
        {
            actions.push(ShowAction::ChooseSound(SoundGoal::Replace(track.id)).into());
        }
        let place = Place::Replace(owner);
        let sample = controller.sample_place(place).is_some();
        super::browser::hot_swap_button(ui, place, instrument.name(), sample, actions);
        if ui
            .small_button("✎ Notes")
            .hint(
                "Open the notes of a clip of this track in the Clip tab. Shift+Tab switches back.",
            )
            .clicked()
        {
            actions.push(ShowAction::Notes(track.id).into());
        }
        // A plugin does not tell its voices.
        if instrument.plugin.is_none() {
            let voices = status.map_or(0, |s| s.voices);
            let mut text = crate::views::voices_text(voices);
            let mut chars = VOICES_CHARS;
            if instrument.kind == InstrumentKind::Synth2 {
                let unison = instrument
                    .params
                    .get(sounder_dsp::synth2::UNISON_VOICES)
                    .map_or(1, |step| *step as usize + 1);
                text = format!("{text} · {unison} unison");
                chars += UNISON_CHARS;
            }
            // A fixed cell: the keys after it do not move at each note.
            sounder_ui::cell::small_value_text(ui, &text, chars)
                .hint("The number of voices that make sound, and the unison copies of each voice");
        }
        super::devices::output_meter(
            ui,
            status.map_or(0.0, |s| s.peak),
            status.map_or(0.0, |s| s.load),
        );
        // A synth with a header puts its keys in this row: the knob rows of
        // its pages get the height.
        if header && !collapsed {
            keys_and_scope(ui, controller, track, instrument.kind, actions);
        }
        if tools_row && !collapsed {
            let width = super::drums::tools_width(ui, track);
            tools_row = !super::drums::title_has_room(ui, width);
            if !tools_row {
                input_controls(ui, controller, track, actions);
                super::drums::kit_tools(ui, controller, track.id, actions);
            }
        }
        if keys && !collapsed && controller.live_tracks().contains(&track.id) {
            // The hint must not make the box of a drum machine wider than the panel.
            let width = super::button_width(ui, KEYS_HINT, egui::TextStyle::Body);
            if instrument.kind != InstrumentKind::Drums || super::drums::title_has_room(ui, width) {
                ui.weak(KEYS_HINT);
            }
        }
    });
    if collapsed {
        // One row of the main knobs: the chain fits more devices.
        let id = track.id;
        let favorites = instrument
            .plugin
            .as_ref()
            .map(sounder_model::PluginRef::favorite_indices)
            .unwrap_or_default();
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Instrument(id, index)),
            action: |index, value| Action::Instrument(InstrumentAction::Param(id, index, value)),
            favorites_of: instrument.plugin.as_ref().map(|_| owner),
            favorites,
            mapping: None,
        };
        let view = ParamView {
            controller,
            id_salt: ("instrument", id.0),
            infos: instrument_model_params(instrument),
            values: &instrument.params,
            target: &target,
        };
        let names = layouts::main_instrument_params(instrument.kind);
        params::show_main(ui, &view, names, actions);
        return;
    }
    // The skin of a synth colors its header and its panel.
    let skin = shown_skin(ui, instrument);
    super::synth_skin::apply(ui, skin.as_ref(), |ui| {
        if tools_row {
            ui.horizontal(|ui| {
                input_controls(ui, controller, track, actions);
                super::drums::kit_tools(ui, controller, track.id, actions);
            });
        }
        if instrument.kind == InstrumentKind::Drums {
            super::drums::show(ui, controller, track.id, instrument, tools_row, actions);
        } else {
            body(ui, controller, track, header, preset_favorites, actions);
        }
    });
}

/// Give the skin of `instrument` with the look that the user selected.
fn shown_skin(
    ui: &Ui,
    instrument: &sounder_model::InstrumentModel,
) -> Option<super::synth_skin::SynthSkin> {
    super::synth_skin::instrument_skin(instrument)
        .map(|skin| super::synth_skin::shown(ui.ctx(), skin))
}

/// Show the preset header, the inputs and the panel of the instrument of
/// `track` (not collapsed). `header` tells if the synth has a preset header.
fn body(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    header: bool,
    preset_favorites: &[String],
    actions: &mut Vec<Action>,
) {
    let Some(instrument) = &track.instrument else {
        return;
    };
    let owner = Owner::Instrument(track.id);
    let skin = shown_skin(ui, instrument);
    let skin = skin.as_ref();
    if header {
        // One row for the presets and the routes keeps the box low.
        ui.horizontal(|ui| {
            let compact = skin.is_some_and(|s| s.header == super::synth_skin::Header::Compact);
            synth_header::show(
                ui,
                controller,
                owner,
                instrument_model_params(instrument),
                &instrument.params,
                preset_favorites,
                compact,
                actions,
            );
            ui.separator();
            input_controls(ui, controller, track, actions);
        });
    } else {
        input_controls(ui, controller, track, actions);
        ui.horizontal(|ui| keys_and_scope(ui, controller, track, instrument.kind, actions));
    }
    if instrument.kind == InstrumentKind::Sampler {
        if instrument.zones.is_empty() {
            sample_zone(
                ui,
                track,
                instrument.sample(0).and_then(|s| s.file.as_ref()),
                actions,
            );
        }
        if let Some(sample) = instrument.sample(0) {
            sample_warp(ui, controller, track.id, sample, actions);
        }
        super::hardware::zones(ui, track.id, instrument, actions);
    }
    if instrument.kind == InstrumentKind::External {
        super::hardware::external(ui, controller, track.id, actions);
    }

    let id = track.id;
    if instrument.kind == InstrumentKind::Patch {
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Instrument(id, index)),
            action: |index, value| Action::Instrument(InstrumentAction::Param(id, index, value)),
            favorites_of: None,
            favorites: Vec::new(),
            mapping: None,
        };
        super::patch_editor::device(
            ui,
            controller,
            crate::controller::PatchOwner::Track(id),
            &instrument.params,
            &target,
            false,
            actions,
        );
        return;
    }
    if instrument.kind == InstrumentKind::Synth2 {
        let infos = instrument_model_params(instrument);
        let values: Vec<f32> = (0..infos.len())
            .map(|index| {
                instrument
                    .params
                    .get(index)
                    .copied()
                    .unwrap_or(infos[index].default)
            })
            .collect();
        super::synth_panel::show(ui, controller, id, &values, actions);
        return;
    }
    let favorites = instrument
        .plugin
        .as_ref()
        .map(sounder_model::PluginRef::favorite_indices)
        .unwrap_or_default();
    let layout = instrument
        .plugin
        .as_ref()
        .and_then(|plugin| super::synth_layouts::plugin_layout(&plugin.id));
    let kit = controller.mods(ModOwner::Track(id)).ok().map(|place| {
        let voices = super::synth_voices::Voices::of(ui, controller, id);
        let own_lfos = layout.map_or_else(Vec::new, |layout| {
            super::synth_ui::own_lfos(layout, place.infos, &instrument.params, &voices)
        });
        KitView {
            owner: ModOwner::Track(id),
            place,
            voices: Some(voices),
            own_lfos,
        }
    });
    if let Some(layout) = layout {
        let infos = instrument_model_params(instrument);
        let values: Vec<f32> = (0..infos.len())
            .map(|i| {
                instrument
                    .params
                    .get(i)
                    .copied()
                    .unwrap_or(infos[i].default)
            })
            .collect();
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Instrument(id, index)),
            action: |index, value| Action::Instrument(InstrumentAction::Param(id, index, value)),
            favorites_of: Some(owner),
            favorites,
            mapping: None,
        };
        let knobs = params::Knobs::new(
            controller,
            egui::Id::unique(("instrument", id.0)),
            infos,
            &values,
            &target,
        )
        .with_kit(kit.as_ref())
        .with_skin(skin);
        let panel = super::synth_ui::PluginPanel {
            controller,
            track: id,
            layout,
            infos,
            values: &values,
            knobs: &knobs,
            kit: kit.as_ref(),
            skin,
        };
        panel.show(ui, actions);
        return;
    }
    let knobs = |ui: &mut Ui, actions: &mut Vec<Action>| {
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Instrument(id, index)),
            action: |index, value| Action::Instrument(InstrumentAction::Param(id, index, value)),
            favorites_of: instrument.plugin.as_ref().map(|_| owner),
            favorites,
            mapping: None,
        };
        let view = ParamView {
            controller,
            id_salt: ("instrument", id.0),
            infos: instrument_model_params(instrument),
            values: &instrument.params,
            target: &target,
        };
        let page = DevicePage {
            layout: layouts::instrument_layout(instrument.kind),
            kit: kit.as_ref(),
            skin,
        };
        params::show_device(ui, &view, &page, actions);
        if let Some(kit) = &kit {
            super::mod_page::section(ui, kit, actions);
        }
    };
    match &instrument.rack {
        // The chains of a rack go to the right of its knobs: the box stays low.
        Some(rack) => {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| knobs(ui, actions));
                ui.vertical(|ui| {
                    super::racks::show(
                        ui,
                        controller,
                        sounder_model::RackOwner::Instrument(id),
                        rack,
                        false,
                        preset_favorites,
                        actions,
                    );
                });
            });
        }
        None => knobs(ui, actions),
    }
}

/// Show the arm button and the MIDI routes of the track in one row (the mixer strip has the full controls).
fn input_controls(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    super::routing::compact(
        ui,
        track,
        &super::routing::PortNames::of(controller),
        actions,
    );
}

/// Show the keys of the instrument of `track`, and the scope of a Synth v2.
fn keys_and_scope(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    kind: InstrumentKind,
    actions: &mut Vec<Action>,
) {
    let played = controller.live_tracks().contains(&track.id);
    piano(ui, track.id, played, actions);
    if kind == InstrumentKind::Synth2 {
        super::synth_panel::scope(ui, controller, track.id);
    }
}
