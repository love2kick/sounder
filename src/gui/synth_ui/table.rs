//! The display of the wavetable of a synth plugin with a user table (Supernova).

use eframe::egui::{self, Id, RichText, Sense, Ui, vec2};
use sounder_engine::TrackId;

use crate::controller::Controller;
use crate::gui::actions::{Action, DialogAction, InstrumentAction, ShowAction, SynthAction};
use crate::gui::info::Hint;
use crate::gui::synth_displays::DISPLAY_POINTS;
use crate::gui::{small_font, wave_editor};

/// The number of frames that the 3D view of a plugin table shows.
const TABLE_SLICES: usize = 24;

/// The height of the 3D view of a plugin table in points.
const TABLE_HEIGHT: f32 = 50.0;

/// The smallest width of the 3D view of a plugin table in points.
const TABLE_WIDTH: f32 = 220.0;

/// The table of a plugin table display: the table step, the position
/// parameter and its value.
pub(super) struct TablePlace {
    pub(super) step: f32,
    pub(super) position: usize,
    pub(super) value: f32,
}

/// Show the wavetable of the plugin of `track` in `width`: the buttons of
/// the user table (oscillator 1 of [`Controller::waves`]), the 3D view of
/// the table and its name. A drag on the view changes the position.
pub(super) fn table_display(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    width: f32,
    place: &TablePlace,
    actions: &mut Vec<Action>,
) {
    let waves = controller
        .waves(crate::controller::mods::ModOwner::Track(track))
        .ok();
    let user = waves.as_deref().and_then(|w| w.tables[0].clone());
    user_table_buttons(ui, controller, track, user.is_some(), actions);
    let builtin = sounder_dsp::wavetable::tables().get(place.step.round().max(0.0) as usize);
    let key = wave_editor::view_key([place.step, 0.0], user.as_ref());
    let slices = || {
        (0..TABLE_SLICES)
            .map(|n| {
                let position = n as f32 / (TABLE_SLICES - 1) as f32;
                (0..DISPLAY_POINTS / 2)
                    .map(|i| {
                        let phase = i as f32 / (DISPLAY_POINTS / 2) as f32;
                        match (builtin, &user) {
                            (Some(table), _) => table.sample(phase, position, 0.0),
                            (None, Some(table)) => raw_sample(table, phase, position),
                            (None, None) => 0.0,
                        }
                    })
                    .collect()
            })
            .collect()
    };
    // The view is as wide as the buttons above it.
    let width = width.max(TABLE_WIDTH);
    let size = vec2(width, TABLE_HEIGHT);
    let response = wave_editor::table_view(
        ui,
        size,
        Id::unique(("plugin table view", track.0)),
        key,
        &slices,
        Some(place.value),
        &[],
    )
    .interact(Sense::drag())
    .hint("The frames of the table, the first in front. The bright line is the position now. Drag left or right: the position. The table step \"User\" plays the user table that the text names.");
    let name = match (builtin, &user) {
        (Some(_), _) => sounder_supernova::table::TABLE_NAMES
            .get(place.step.round().max(0.0) as usize)
            .copied()
            .unwrap_or_default()
            .to_owned(),
        (None, Some(table)) => format!("{} · {} frames", table.name, table.frame_count()),
        (None, None) => "User: no table".to_owned(),
    };
    ui.painter_at(response.rect).text(
        response.rect.left_top() + vec2(3.0, 1.0),
        egui::Align2::LEFT_TOP,
        name,
        small_font(ui.style()),
        ui.visuals().text_color(),
    );
    let delta = response.drag_delta().x / width;
    if response.dragged() && delta != 0.0 {
        let value = (place.value + delta).clamp(0.0, 1.0);
        actions.push(InstrumentAction::Param(track, place.position, value).into());
    }
}

/// Show the buttons of the user table of the plugin of `track`: import,
/// make from a clip, factory tables, edit and remove (`has_table`).
fn user_table_buttons(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    has_table: bool,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        if ui
            .small_button("Import…")
            .hint("Import a WAV wavetable as the user table: frames of 256 to 4096 samples (also with the clm chunk of Serum), one cycle, or a sample cut into 64 frames at its pitch")
            .clicked()
        {
            actions.push(DialogAction::Wavetable(track, 0).into());
        }
        ui.menu_button(RichText::new("Clip").small(), |ui| {
            let clips = controller.audio_clips();
            if clips.is_empty() {
                ui.label("The project has no audio clips");
            }
            for (clip, clip_track, name) in clips {
                if ui.button(format!("{name} (track {clip_track})")).clicked() {
                    actions.push(SynthAction::WavetableFromClip(track, 0, clip).into());
                    ui.close();
                }
            }
        })
        .response
        .hint("Make the user table from an audio clip of the project: 64 frames cut at its pitch");
        wave_editor::factory_menu(ui, track, 0, actions);
        if ui
            .small_button("Edit…")
            .hint("Open the wavetable editor for the user table")
            .clicked()
        {
            actions.push(ShowAction::WaveEditor(track, 0).into());
        }
        if has_table && ui.small_button("✕").hint("Remove the user table").clicked() {
            actions.push(SynthAction::ClearWavetable(track, 0).into());
        }
    });
}

/// Give the value of the frames of `table` at `phase` and `position` (the
/// nearest frame, a linear read in it), for a picture.
fn raw_sample(table: &sounder_core::wave::TableData, phase: f32, position: f32) -> f32 {
    let last = table.frame_count().saturating_sub(1);
    let frame = table.frame((position.clamp(0.0, 1.0) * last as f32).round() as usize);
    let x = phase.clamp(0.0, 1.0) * frame.len() as f32;
    let index = (x as usize).min(frame.len() - 1);
    let t = x - index as f32;
    frame[index] + (frame[(index + 1) % frame.len()] - frame[index]) * t
}
