//! The pages Osc and Wave: the pictures of the oscillators, the user tables and the warps.

use eframe::egui::{self, Id, RichText, Sense, Ui, vec2};
use sounder_core::wave::WavePatch;
use sounder_dsp::synth2 as s2;

use super::Panel;
use crate::controller::LearnTarget;
use crate::controller::mods::ModOwner;
use crate::gui::actions::{Action, DialogAction, InstrumentAction, ShowAction, SynthAction};
use crate::gui::info::Hint;
use crate::gui::synth_displays::{self, COLUMN, DISPLAY_HEIGHT, DISPLAY_POINTS};
use crate::gui::{small_font, wave_editor};

/// The height of the 3D view and the cycle of the Wave page in points.
const VIEW_HEIGHT: f32 = 56.0;

/// The frames of the 3D view of the Wave page.
const VIEW_SLICES: usize = 24;

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    pub(super) fn osc_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let waves = self.controller.waves(ModOwner::Track(self.track)).ok();
        let waves = waves.as_deref();
        ui.horizontal_top(|ui| {
            for osc in 0..s2::OSCILLATORS {
                if osc > 0 {
                    ui.separator();
                }
                let name = format!("Osc {}", osc + 1);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).small().strong());
                    self.wave_picture(ui, osc, waves, actions);
                    let params = (0..s2::OSC_PARAMS).map(|offset| s2::osc_param(osc, offset));
                    self.grid(ui, &name, params, 4, actions);
                });
            }
        });
    }

    /// Show the page of the user tables and the warps: for each oscillator
    /// the wave, the table row, the table, the position and the two warps.
    pub(super) fn wave_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let waves = self.controller.waves(ModOwner::Track(self.track)).ok();
        let waves = waves.as_deref();
        ui.horizontal_top(|ui| {
            for osc in 0..s2::OSCILLATORS {
                if osc > 0 {
                    ui.separator();
                }
                let name = format!("Osc {}", osc + 1);
                ui.vertical(|ui| {
                    self.table_row(ui, &name, osc, waves, actions);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        self.table_view(ui, osc, waves, actions);
                        self.picture(ui, osc, waves, vec2(COLUMN * 2.0, VIEW_HEIGHT), actions);
                    });
                    let params = [s2::TABLE, s2::SHAPE]
                        .map(|offset| s2::osc_param(osc, offset))
                        .into_iter()
                        .chain((0..s2::WARP_PARAMS).map(|offset| s2::warp_param(osc, offset)));
                    self.grid(ui, &name, params, 4, actions);
                });
            }
        });
    }

    /// Show the switch of the oversampled warps, for all oscillators, in one
    /// row at the end of the tabs.
    pub(super) fn warp_quality(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.separator();
        ui.label(RichText::new("Warp quality").small());
        let knobs = self.knobs.bare();
        if let Some(response) = knobs.control(ui, s2::WARP_OVERSAMPLE, "", actions) {
            response.hint("2x: PWM, Flip, Mirror, Remap and Phase dist run at twice the rate, so high notes have much less aliasing. These oscillators need about twice the processor time. The next note takes the change.");
        }
    }

    /// Show the name `name` of oscillator `osc` and its user table with the
    /// buttons that import, make (from an audio clip) and remove it.
    fn table_row(
        &self,
        ui: &mut Ui,
        name: &str,
        osc: usize,
        waves: Option<&WavePatch>,
        actions: &mut Vec<Action>,
    ) {
        let table = waves.and_then(|w| w.tables[osc].as_deref());
        ui.horizontal(|ui| {
            ui.set_max_width(COLUMN * 4.0);
            ui.label(RichText::new(name).small().strong());
            if ui
                .small_button("Import…")
                .hint("Import a WAV wavetable: frames of 256 to 4096 samples (also with the clm chunk of Serum), one cycle, or a sample cut into 64 frames at its pitch")
                .clicked()
            {
                actions.push(DialogAction::Wavetable(self.track, osc).into());
            }
            ui.menu_button(RichText::new("Clip").small(), |ui| {
                let clips = self.controller.audio_clips();
                if clips.is_empty() {
                    ui.label("The project has no audio clips");
                }
                for (clip, track, name) in clips {
                    if ui.button(format!("{name} (track {track})")).clicked() {
                        actions.push(SynthAction::WavetableFromClip(self.track, osc, clip).into());
                        ui.close();
                    }
                }
            })
            .response
            .hint("Make the table from an audio clip of the project: 64 frames cut at its pitch");
            wave_editor::factory_menu(ui, self.track, osc, actions);
            if ui
                .small_button("Edit…")
                .hint("Open the wavetable editor: draw frames, formulas, harmonics, morph and the remap curve")
                .clicked()
            {
                actions.push(ShowAction::WaveEditor(self.track, osc).into());
            }
            if table.is_some()
                && ui
                    .small_button("✕")
                    .hint("Remove the user table")
                    .clicked()
            {
                actions.push(SynthAction::ClearWavetable(self.track, osc).into());
            }
        });
    }

    /// Show one cycle of oscillator `osc` with its warps. A horizontal drag changes its shape.
    fn wave_picture(
        &self,
        ui: &mut Ui,
        osc: usize,
        waves: Option<&WavePatch>,
        actions: &mut Vec<Action>,
    ) {
        self.picture(ui, osc, waves, vec2(COLUMN * 4.0, DISPLAY_HEIGHT), actions);
    }

    /// Show one cycle of oscillator `osc` with its warps in `size`. A
    /// horizontal drag changes its shape.
    fn picture(
        &self,
        ui: &mut Ui,
        osc: usize,
        waves: Option<&WavePatch>,
        size: egui::Vec2,
        actions: &mut Vec<Action>,
    ) {
        let mut samples = [0.0; DISPLAY_POINTS];
        let table = waves.and_then(|w| w.tables[osc].as_deref());
        let remap = waves.map_or(&[][..], |w| &w.remaps[osc]);
        s2::wave_cycle_with(self.values, osc, table, remap, &mut samples);
        let live = synth_displays::live_cycle(self.controller, self.track);
        let response = synth_displays::wave(ui, size, &samples, &live)
            .hint("One cycle of the wave with the warps, and the output of the synth behind it while it sounds. Drag left or right: the shape (the pulse width or the table position).");
        self.drag_shape(osc, &response, size.x, actions);
    }

    /// Change the shape of oscillator `osc` with a horizontal drag on `response` of `width`.
    fn drag_shape(
        &self,
        osc: usize,
        response: &egui::Response,
        width: f32,
        actions: &mut Vec<Action>,
    ) {
        let shape = s2::osc_param(osc, s2::SHAPE);
        let delta = response.drag_delta().x / width;
        if response.dragged() && delta != 0.0 {
            let value = (self.values[shape] + delta).clamp(0.0, 1.0);
            actions.push(InstrumentAction::Param(self.track, shape, value).into());
        }
    }

    /// Show the 3D view of oscillator `osc`: its cycle over the shape (the
    /// frames of a table, the pulse widths) without the warps. The strong
    /// line is the shape now. A drag changes the shape.
    fn table_view(
        &self,
        ui: &mut Ui,
        osc: usize,
        waves: Option<&WavePatch>,
        actions: &mut Vec<Action>,
    ) {
        let shared = waves.and_then(|w| w.tables[osc].as_ref());
        let table = shared.map(|t| &**t);
        let (wave, table_step) = (s2::osc_param(osc, s2::WAVE), s2::osc_param(osc, s2::TABLE));
        let key = wave_editor::view_key([self.values[wave], self.values[table_step]], shared);
        let slices = || {
            let mut values = self.values.to_vec();
            for mode in [s2::WARP1_MODE, s2::WARP2_MODE] {
                values[s2::warp_param(osc, mode)] = 0.0;
            }
            (0..VIEW_SLICES)
                .map(|n| {
                    values[s2::osc_param(osc, s2::SHAPE)] = n as f32 / (VIEW_SLICES - 1) as f32;
                    let mut samples = vec![0.0; DISPLAY_POINTS / 2];
                    s2::wave_cycle_with(&values, osc, table, &[], &mut samples);
                    samples
                })
                .collect()
        };
        let shape = self.values[s2::osc_param(osc, s2::SHAPE)];
        let response = wave_editor::table_view(
            ui,
            vec2(COLUMN * 2.0, VIEW_HEIGHT),
            Id::unique(("synth2 table view", self.track.0, osc)),
            key,
            &slices,
            Some(shape),
            &[],
        )
        .interact(Sense::drag())
        .hint("The frames of the wave over the shape, the first in front. The bright line is the shape now. Drag left or right: the shape. The text names the user table: the table step \"User\" plays it.");
        let text = table.map_or_else(
            || "No user table".to_owned(),
            |t| format!("{} · {} frames", t.name, t.frame_count()),
        );
        ui.painter_at(response.rect).text(
            response.rect.left_top() + vec2(3.0, 1.0),
            egui::Align2::LEFT_TOP,
            text,
            small_font(ui.style()),
            ui.visuals().text_color(),
        );
        self.drag_shape(osc, &response, COLUMN * 2.0, actions);
    }
}
