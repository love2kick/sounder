//! The display of the wavetable of a synth plugin with a user table (Supernova).

use std::sync::Arc;

use eframe::egui::{Align2, Id, Sense, Ui, vec2};
use sounder_core::wave::TableData;
use sounder_dsp::wavetable::{self, Wavetable};

use crate::controller::mods::ModOwner;
use crate::gui::actions::{Action, InstrumentAction};
use crate::gui::info::Hint;
use crate::gui::synth_displays::DISPLAY_POINTS;
use crate::gui::synth_view::SynthView;
use crate::gui::table_buttons::{self, TableHints};
use crate::gui::{small_font, wave_editor};

/// The number of frames that the 3D view of a plugin table shows.
const TABLE_SLICES: usize = 24;

/// The height of the 3D view of a plugin table in points.
const TABLE_HEIGHT: f32 = 50.0;

/// The smallest width of the 3D view of a plugin table in points.
const TABLE_WIDTH: f32 = 220.0;

/// The hints of the buttons of the user table.
const HINTS: TableHints = TableHints {
    import: "Import a WAV wavetable as the user table: frames of 256 to 4096 samples (also with the clm chunk of Serum), one cycle, or a sample cut into 64 frames at its pitch",
    clip: "Make the user table from an audio clip of the project: 64 frames cut at its pitch",
    edit: "Open the wavetable editor for the user table",
};

/// The table of a plugin table display: the table step, the position
/// parameter and its value.
pub(super) struct TablePlace {
    pub(super) step: f32,
    pub(super) position: usize,
    pub(super) value: f32,
}

/// The table that the display shows: a table of the synth or the user table.
struct ShownTable {
    builtin: Option<&'static Wavetable>,
    user: Option<Arc<TableData>>,
}

impl ShownTable {
    /// Give the frames for the 3D view.
    fn slices(&self) -> Vec<Vec<f32>> {
        let points = DISPLAY_POINTS / 2;
        (0..TABLE_SLICES)
            .map(|n| {
                let position = n as f32 / (TABLE_SLICES - 1) as f32;
                (0..points)
                    .map(|i| self.sample(i as f32 / points as f32, position))
                    .collect()
            })
            .collect()
    }

    /// Give the value at `phase` of the frame at `position`.
    fn sample(&self, phase: f32, position: f32) -> f32 {
        match (self.builtin, &self.user) {
            (Some(table), _) => table.sample(phase, position, 0.0),
            (None, Some(table)) => raw_sample(table, phase, position),
            (None, None) => 0.0,
        }
    }

    /// Give the text of the display for the table step `step`.
    fn name(&self, step: usize) -> String {
        match (self.builtin, &self.user) {
            (Some(_), _) => sounder_supernova::table::TABLE_NAMES
                .get(step)
                .copied()
                .unwrap_or_default()
                .to_owned(),
            (None, Some(table)) => format!("{} · {} frames", table.name, table.frame_count()),
            (None, None) => "User: no table".to_owned(),
        }
    }
}

/// Show the wavetable of the plugin `synth` in `width`: the buttons of
/// the user table (oscillator 1 of [`crate::controller::Controller::waves`]), the 3D view of
/// the table and its name. A drag on the view changes the position.
pub(super) fn table_display(
    ui: &mut Ui,
    synth: &SynthView<'_>,
    width: f32,
    place: &TablePlace,
    actions: &mut Vec<Action>,
) {
    let track = synth.track;
    let waves = synth.controller.waves(ModOwner::Track(track)).ok();
    let user = waves.as_deref().and_then(|w| w.tables[0].clone());
    ui.horizontal(|ui| {
        let has_table = user.is_some();
        table_buttons::show(ui, synth.controller, (track, 0), &HINTS, has_table, actions);
    });
    let step = place.step.round().max(0.0) as usize;
    let key = wave_editor::view_key([place.step, 0.0], user.as_ref());
    let builtin = wavetable::tables().get(step);
    let table = ShownTable { builtin, user };
    // The view is as wide as the buttons above it.
    let width = width.max(TABLE_WIDTH);
    let response = wave_editor::table_view(
        ui,
        vec2(width, TABLE_HEIGHT),
        Id::unique(("plugin table view", track.0)),
        key,
        &|| table.slices(),
        Some(place.value),
        &[],
    )
    .interact(Sense::drag())
    .hint("The frames of the table, the first in front. The bright line is the position now. Drag left or right: the position. The table step \"User\" plays the user table that the text names.");
    ui.painter_at(response.rect).text(
        response.rect.left_top() + vec2(3.0, 1.0),
        Align2::LEFT_TOP,
        table.name(step),
        small_font(ui.style()),
        ui.visuals().text_color(),
    );
    synth.learn_menu(ui, &response, &[place.position], actions);
    let delta = response.drag_delta().x / width;
    if response.dragged() && delta != 0.0 {
        let value = (place.value + delta).clamp(0.0, 1.0);
        actions.push(InstrumentAction::Param(track, place.position, value).into());
    }
}

/// Give the value of the frames of `table` at `phase` and `position` (the
/// nearest frame, a linear read in it), for a picture.
fn raw_sample(table: &TableData, phase: f32, position: f32) -> f32 {
    let last = table.frame_count().saturating_sub(1);
    let frame = table.frame((position.clamp(0.0, 1.0) * last as f32).round() as usize);
    let x = phase.clamp(0.0, 1.0) * frame.len() as f32;
    let index = (x as usize).min(frame.len() - 1);
    let t = x - index as f32;
    frame[index] + (frame[(index + 1) % frame.len()] - frame[index]) * t
}
