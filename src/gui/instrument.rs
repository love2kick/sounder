//! The instrument section of the device panel: the parameters of the
//! instrument of a MIDI track, and the sample of a sampler.
//!
//! The title bar shows the MIDI activity of the track, the number of voices
//! that play, the output peak and the CPU load of the instrument. The
//! built-in synths have a preset header below it, and the synth version 2
//! has its own panel (see [`super::synth_panel`]).

use eframe::egui::{self, Pos2, Rect, RichText, Sense, Ui, vec2};
use sounder_engine::{InstrumentKind, TrackId, instrument_model_params};
use sounder_model::{SampleWarp, TrackModel};
use sounder_plugin::Owner;

use super::actions::{
    Action, DialogAction, InstrumentAction, MidiAction, SampleAction, ShowAction,
};
use super::devices::{plugin_status, preset_bar};
use super::mod_kit::KitView;
use super::params::{self, DevicePage, ParamTarget, ParamView};
use super::sound_chooser::SoundGoal;
use super::{layouts, synth_header};
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, LearnTarget, Place};
use crate::gui::info::Hint;

/// The size of the sample drop zone of the sampler in points.
const DROP_SIZE: [f32; 2] = [260.0, 36.0];

/// How to play the instrument with the computer keyboard.
const KEYS_HINT: &str = "Press A to L to play (Z and X: octave) · Ctrl+Shift+K: keys off.";

/// The characters of the voice count cell: `99 voices`.
const VOICES_CHARS: usize = 9;

/// The characters of the unison part of the voice count cell: ` · 16 unison`.
const UNISON_CHARS: usize = 12;

/// The drop zone of the sampler in the last frame, with the pass number of that frame.
#[derive(Clone, Copy)]
struct SamplerZone {
    pass: u64,
    rect: Rect,
    track: TrackId,
}

fn zone_id() -> egui::Id {
    egui::Id::unique("sampler drop zone")
}

/// Give the track of the sampler whose drop zone is at `position` in the last frame.
pub fn sampler_at(ctx: &egui::Context, position: Pos2) -> Option<TrackId> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<SamplerZone>(zone_id()))
        .filter(|zone| zone.pass + 1 >= pass && zone.rect.contains(position))
        .map(|zone| zone.track)
}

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

/// The state of the computer keyboard for the piano strip.
#[derive(Debug, Clone, Default)]
pub struct KeysState {
    /// The octave of the keys: it starts with the note `(octave + 1) * 12`.
    pub octave: i32,
    /// The number of octaves that hold the notes of all keys.
    pub octaves: i32,
    /// The scale that the keys play, or `None` for the keys of a piano.
    pub scale: Option<sounder_model::ProjectScale>,
    /// The velocity of the keys.
    pub velocity: u8,
    /// The pitches of the held keys.
    pub held: Vec<u8>,
}

/// The ID of the [`KeysState`] in the egui data.
pub fn keys_state_id() -> egui::Id {
    egui::Id::unique("computer keyboard state")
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

/// The width of the piano strip in points: two octaves with white keys of 14 points.
const PIANO_WIDTH: f32 = 196.0;

/// The height of the piano strip in points.
const PIANO_HEIGHT: f32 = 32.0;

/// Show a piano strip of all notes of the computer keyboard: two octaves, or
/// more octaves in the same width with "Keys in scale". The keys that are not
/// in the scale are grey. A click plays a note on the instrument of the track. `played`
/// tells if the computer keyboard plays the track. The held
/// notes (mouse and computer keyboard) show in color.
fn piano(ui: &mut Ui, track: TrackId, played: bool, actions: &mut Vec<Action>) {
    const WHITE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    const BLACK: [(i32, f32); 5] = [(1, 1.0), (3, 2.0), (6, 4.0), (8, 5.0), (10, 6.0)];
    let keys = ui
        .data(|d| d.get_temp::<KeysState>(keys_state_id()))
        .unwrap_or(KeysState {
            octave: 3,
            octaves: 2,
            scale: None,
            velocity: 100,
            held: Vec::new(),
        });
    let base = (keys.octave + 1) * 12;
    let whites = 7 * keys.octaves as usize;
    let key_width = PIANO_WIDTH / whites as f32;
    let size = egui::vec2(PIANO_WIDTH, PIANO_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let black_height = PIANO_HEIGHT * 0.6;
    let pitch_at = |pos: egui::Pos2| -> Option<i32> {
        let x = pos.x - rect.left();
        if !rect.contains(pos) {
            return None;
        }
        let octave = (x / (7.0 * key_width)).floor() as i32;
        if pos.y - rect.top() < black_height {
            for (semitone, at) in BLACK {
                let center = (octave as f32 * 7.0 + at) * key_width;
                if (x - center).abs() < key_width * 0.3 {
                    return Some(base + octave * 12 + semitone);
                }
            }
        }
        let white = ((x / key_width) as usize).min(whites - 1);
        Some(base + (white / 7) as i32 * 12 + WHITE[white % 7])
    };
    let pressed_id = egui::Id::unique(("piano pressed", track.0));
    let pressed: Option<u8> = ui.data(|d| d.get_temp(pressed_id)).flatten();
    let pointer = response.interact_pointer_pos();
    let now = if response.is_pointer_button_down_on() {
        pointer
            .and_then(pitch_at)
            .and_then(|p| u8::try_from(p).ok())
            .filter(|p| *p < 128)
    } else {
        None
    };
    if now != pressed {
        if let Some(old) = pressed {
            actions.push(MidiAction::PreviewNote(track, old, 0).into());
        }
        if let Some(new) = now {
            actions.push(MidiAction::PreviewNote(track, new, keys.velocity).into());
        }
        ui.data_mut(|d| d.insert_temp(pressed_id, now));
    }
    let lit = |pitch: i32| {
        now.is_some_and(|p| i32::from(p) == pitch)
            || (played && keys.held.iter().any(|p| i32::from(*p) == pitch))
    };
    let painter = ui.painter_at(rect);
    let accent = ui.visuals().selection.bg_fill;
    let fill = |pitch: i32, key: egui::Color32| {
        let outside = |s: sounder_model::ProjectScale| !s.scale.contains(s.root, pitch as u8);
        if lit(pitch) {
            accent
        } else if played && keys.scale.is_some_and(outside) {
            super::theme::key_outside(key)
        } else {
            key
        }
    };
    let palette = super::theme::Palette::of_ui(ui);
    let stroke = palette.stroke(1.0, egui::Color32::from_gray(90));
    for white in 0..whites {
        let pitch = base + (white / 7) as i32 * 12 + WHITE[white % 7];
        let left = rect.left() + white as f32 * key_width;
        let key = egui::Rect::from_min_size(
            egui::pos2(left, rect.top()),
            egui::vec2(key_width, PIANO_HEIGHT),
        );
        let fill = fill(pitch, super::theme::KEY_WHITE);
        painter.rect_filled(key.shrink(0.5), 1.0, fill);
        painter.rect_stroke(key, 1.0, stroke, egui::StrokeKind::Inside);
        if white % 7 == 0 && pitch < 128 {
            painter.text(
                egui::pos2(key.center().x, key.bottom() - 2.0),
                egui::Align2::CENTER_BOTTOM,
                sounder_dsp::param::note_name(pitch.clamp(0, 127) as u8),
                super::small_font(ui.style()),
                super::theme::on_color(fill),
            );
        }
    }
    for octave in 0..keys.octaves {
        for (semitone, at) in BLACK {
            let pitch = base + octave * 12 + semitone;
            let center = rect.left() + (octave as f32 * 7.0 + at) * key_width;
            let key = egui::Rect::from_center_size(
                egui::pos2(center, rect.top() + black_height / 2.0),
                egui::vec2(key_width * 0.6, black_height),
            );
            painter.rect_filled(key, 1.0, fill(pitch, super::theme::KEY_BLACK));
        }
    }
    response.hint(
        "Click to play the instrument of this track. The colored keys play now. \
         Z and X change the octave of the computer keyboard. With \"Keys in scale\" the grey keys \
         are not in the project scale.",
    );
}

/// Show the sample of the sampler in a zone that takes a dropped file and opens the file dialog on a click.
fn sample_zone(
    ui: &mut Ui,
    track: &TrackModel,
    file: Option<&std::path::PathBuf>,
    actions: &mut Vec<Action>,
) {
    let (rect, response) = ui.allocate_exact_size(vec2(DROP_SIZE[0], DROP_SIZE[1]), Sense::click());
    let hovered_files = ui.input(|i| !i.raw.hovered_files.is_empty());
    let visuals = ui.visuals();
    let stroke_color = if hovered_files || response.hovered() {
        visuals.selection.stroke.color
    } else {
        visuals.widgets.noninteractive.bg_stroke.color
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, visuals.extreme_bg_color);
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0, stroke_color),
        egui::StrokeKind::Inside,
    );
    let text = match file.and_then(|f| f.file_name()) {
        Some(name) => format!("Sample: {}", name.to_string_lossy()),
        None => "Drop a sample or a folder here, or click to load".to_owned(),
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        visuals.text_color(),
    );
    register_sample_zone(ui, rect, track.id);
    if response
        .hint("Click to load a sample, or drop an audio file here")
        .clicked()
    {
        actions.push(DialogAction::Sample(track.id, 0).into());
    }
}

/// Take files that the user drops on `rect` in this frame as the first
/// sample of the instrument of `track` (see [`sampler_at`]).
fn register_sample_zone(ui: &Ui, rect: Rect, track: TrackId) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(zone_id(), SamplerZone { pass, rect, track }));
}

/// Put the drop zone of the sampler of `track` on `rect` for a test, until the next panel
/// of a sampler shows.
#[cfg(test)]
pub fn put_sampler_zone(ctx: &egui::Context, rect: Rect, track: TrackId) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(zone_id(), SamplerZone { pass, rect, track }));
}

/// Show "Loop follows the tempo" for the first sample of a sampler: the
/// switch, the original tempo with ÷2 and ×2, and the warp mode.
fn sample_warp(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    sample: &sounder_model::SamplerSample,
    actions: &mut Vec<Action>,
) {
    use sounder_core::warp::WarpMode;

    ui.horizontal(|ui| {
        let mut on = sample.warp.is_some();
        if ui
            .checkbox(&mut on, "Loop follows the tempo")
            .hint(
                "The sample plays at the project tempo with its pitch: a warp render for \
                 each tempo. Each key still changes the pitch, as without warp.",
            )
            .changed()
        {
            actions.push(if on {
                Action::Sample(SampleAction::WarpOn(track))
            } else {
                Action::Sample(SampleAction::Warp(track, None))
            });
        }
        let Some(warp) = sample.warp else {
            return;
        };
        // One action at the end of a drag: each action drops the render and queues a new one.
        let (response, tempo) = super::clip_editor::drag_field(
            ui,
            egui::Id::unique(("sampler-warp-bpm", track.0)),
            warp.tempo,
            |tempo| {
                egui::DragValue::new(tempo)
                    .range(20.0..=999.0)
                    .speed(0.1)
                    .fixed_decimals(2)
                    .suffix(" BPM")
            },
        );
        response.hint("The original tempo of the sample");
        if let Some(tempo) = tempo {
            actions.push(SampleAction::Warp(track, Some(SampleWarp { tempo, ..warp })).into());
        }
        for (label, factor, hint) in [
            (
                "÷2",
                0.5,
                "Half the original tempo: the loop plays twice as long",
            ),
            (
                "×2",
                2.0,
                "Twice the original tempo: the loop plays half as long",
            ),
        ] {
            let next = warp.tempo * factor;
            if ui
                .add_enabled(
                    (20.0..=999.0).contains(&next),
                    egui::Button::new(label).small(),
                )
                .hint(hint)
                .clicked()
            {
                actions.push(Action::Sample(SampleAction::Warp(
                    track,
                    Some(SampleWarp {
                        tempo: next,
                        ..warp
                    }),
                )));
            }
        }
        egui::ComboBox::from_id_salt(("sample warp mode", track))
            .width(80.0)
            .selected_text(warp.mode.name())
            .show_ui(ui, |ui| {
                for mode in WarpMode::ALL {
                    if ui
                        .selectable_label(warp.mode == mode, mode.name())
                        .clicked()
                    {
                        actions.push(Action::Sample(SampleAction::Warp(
                            track,
                            Some(SampleWarp { mode, ..warp }),
                        )));
                    }
                }
            })
            .response
            .hint("The algorithm of the warp render");
        let rendered = sample
            .render
            .as_ref()
            .is_some_and(|r| r.fits(&warp, controller.settings().tempo));
        if controller.sample_render_failed(track, 0) {
            ui.weak("render failed")
                .hint("The render failed. Turn the loop off and on to try again.");
        } else if !rendered {
            ui.spinner()
                .hint("The render for the project tempo is in progress");
        }
    });
}
