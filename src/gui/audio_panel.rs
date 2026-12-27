//! The panel of an audio clip in the Clip tab: all settings of the clip with
//! labels, at the left of the warp view.
//!
//! - Warp: on or off, the original tempo with ÷2 and ×2, the mode and "Tempo?".
//! - Sound: gain, transpose, reverse and the fades.
//! - Loop: on or off, and the loop length in bars of a timeline clip.
//! - Quantize: the grid and the strength of "Quantize audio" (timeline clips).
//!
//! The same panel shows a timeline clip and the audio clip of a slot.

use eframe::egui::{self, ComboBox, Context, DragValue, Grid, Id, RichText, ScrollArea, Ui};
use sounder_core::level::gain_to_db;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::{AudioTimelineClip, ClipTempo, TimelineContent, WarpMode};

use super::actions::{Action, ClipAction, EditAction, SlotAction};
use super::clip_editor::drag_field;
use crate::controller::{ClipRef, Controller};
use crate::gui::info::Hint;

/// The width of the panel in points.
pub const WIDTH: f32 = 250.0;

/// The settings of "Quantize audio".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioQuantize {
    /// The grid step in ticks.
    pub grid: f64,
    /// How far each hit moves to its grid step, from 0 to 1.
    pub strength: f32,
}

impl Default for AudioQuantize {
    fn default() -> Self {
        Self {
            grid: f64::from(TICKS_PER_QUARTER) / 4.0,
            strength: 1.0,
        }
    }
}

/// The grid choices of "Quantize audio": the name and the step in quarter notes.
pub const GRIDS: [(&str, f64); 4] = [("1/4", 1.0), ("1/8", 0.5), ("1/16", 0.25), ("1/32", 0.125)];

fn quantize_id() -> Id {
    Id::unique("audio quantize settings")
}

/// Give the settings of "Quantize audio". The Clip tab and the clip menu share them.
pub fn quantize_settings(ctx: &Context) -> AudioQuantize {
    ctx.data(|d| d.get_temp(quantize_id())).unwrap_or_default()
}

/// Keep the settings of "Quantize audio".
pub fn set_quantize_settings(ctx: &Context, settings: AudioQuantize) {
    ctx.data_mut(|d| d.insert_temp(quantize_id(), settings));
}

/// Give the name of a grid step in ticks, for example "1/16".
pub fn grid_name(grid: f64) -> String {
    let quarter = f64::from(TICKS_PER_QUARTER);
    GRIDS
        .iter()
        .find(|(_, q)| (q * quarter - grid).abs() < 0.5)
        .map_or_else(
            || format!("{grid:.0} ticks"),
            |(name, _)| (*name).to_owned(),
        )
}

/// Give the warp line of a clip for people: "Warp 120.0 BPM, Beats" or "No
/// warp: plays at its own speed", with the stream note and "render in
/// progress" while the render runs.
pub fn warp_line(audio: &AudioTimelineClip, render: RenderState) -> String {
    let mut text = audio.warp_text();
    if super::session::streams_with_warp(audio) {
        text.push_str(" (streams from disk: real-time stretch)");
    }
    match render {
        RenderState::Done => {}
        RenderState::Rendering => text.push_str(", render in progress"),
        RenderState::Failed => text.push_str(", render failed: turn Warp off and on to try again"),
    }
    text
}

/// The state of the warp render of a clip for the current tempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RenderState {
    /// The clip plays its render, or needs none.
    #[default]
    Done,
    /// The render waits or runs.
    Rendering,
    /// The render failed: the clip plays the real-time stretch.
    Failed,
}

/// Give the state of the render of `audio` for the current tempo.
pub fn render_state(
    controller: &Controller,
    clip: ClipRef,
    audio: &AudioTimelineClip,
) -> RenderState {
    if controller.render_failed(clip) {
        RenderState::Failed
    } else if rendering(controller, clip, audio) {
        RenderState::Rendering
    } else {
        RenderState::Done
    }
}

/// Tell if the render of `audio` for the current tempo is in progress.
pub fn rendering(controller: &Controller, clip: ClipRef, audio: &AudioTimelineClip) -> bool {
    if !audio.needs_render()
        || super::session::streams_with_warp(audio)
        || controller.render_failed(clip)
    {
        return false;
    }
    let tempo = match clip {
        ClipRef::Timeline(id) => controller
            .project()
            .clip(id)
            .map(|(_, c)| controller.clip_tempo(audio, c.start())),
        ClipRef::Slot(track, scene) => {
            Some(ClipTempo::constant(controller.slot_tempo(track, scene)))
        }
    };
    tempo.is_some_and(|tempo| !audio.is_rendered(&tempo))
}

/// Give the audio clip of `clip`, or `None` for a MIDI clip or a gone clip.
pub fn audio_of(controller: &Controller, clip: ClipRef) -> Option<&AudioTimelineClip> {
    match clip {
        ClipRef::Timeline(id) => match &controller.project().clip(id)?.1.content {
            TimelineContent::Audio(audio) => Some(audio),
            TimelineContent::Midi(_) => None,
        },
        ClipRef::Slot(track, scene) => controller.project().slot(track, scene)?.clip.audio(),
    }
}

/// Give the action that turns warp of `clip` on (with the tempo of the audio) or off.
pub fn warp_action(clip: ClipRef, on: bool) -> Action {
    match (clip, on) {
        (ClipRef::Timeline(id), true) => Action::Clip(ClipAction::WarpOn(id)),
        (ClipRef::Timeline(id), false) => Action::Clip(ClipAction::Warp(id, None)),
        (ClipRef::Slot(track, scene), true) => Action::Slot(SlotAction::WarpOn(track, scene)),
        (ClipRef::Slot(track, scene), false) => Action::Slot(SlotAction::Warp(track, scene, None)),
    }
}

/// Show the panel of the audio clip `clip`.
pub fn show(ui: &mut Ui, controller: &Controller, clip: ClipRef, actions: &mut Vec<Action>) {
    let Some(audio) = audio_of(controller, clip) else {
        return;
    };
    ScrollArea::vertical()
        .id_salt(("audio panel", clip))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let line = warp_line(audio, render_state(controller, clip, audio));
            let text = if audio.warp.is_some() {
                RichText::new(line).strong()
            } else {
                RichText::new(line).weak()
            };
            ui.label(text);
            Grid::new(("audio panel grid", clip))
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    warp_rows(ui, controller, clip, audio, actions);
                    sound_rows(ui, clip, audio, actions);
                    loop_rows(ui, controller, clip, audio, actions);
                    if let ClipRef::Timeline(id) = clip {
                        quantize_row(ui, id, actions);
                    }
                });
            if matches!(clip, ClipRef::Slot(..)) {
                ui.weak("Warp markers and Quantize audio are for timeline clips.");
            }
        });
}

/// The rows of the warp: on or off, the original tempo and the mode.
fn warp_rows(
    ui: &mut Ui,
    controller: &Controller,
    clip: ClipRef,
    audio: &AudioTimelineClip,
    actions: &mut Vec<Action>,
) {
    ui.label("Warp");
    let mut warp = audio.warp.is_some();
    if ui
        .checkbox(&mut warp, "Follow the tempo")
        .hint(
            "Warp on: the clip follows the project tempo (W). Warp off: it plays at its own speed.",
        )
        .changed()
    {
        actions.push(warp_action(clip, warp));
    }
    ui.end_row();

    ui.label("Original");
    ui.horizontal(|ui| {
        let tempo = controller.settings().tempo;
        let bpm = audio.warp.unwrap_or(tempo);
        let (_, new) = ui
            .add_enabled_ui(warp, |ui| {
                drag_field(ui, Id::unique(("panel bpm", clip)), bpm, |v| {
                    DragValue::new(v)
                        .range(20.0..=999.0)
                        .speed(0.1)
                        .fixed_decimals(1)
                        .suffix(" BPM")
                })
            })
            .inner;
        let half = ui
            .add_enabled(warp, egui::Button::new("÷2").small())
            .hint("Half the original tempo: the clip plays two times as long")
            .clicked();
        let double = ui
            .add_enabled(warp, egui::Button::new("×2").small())
            .hint("Double the original tempo: the clip plays half as long")
            .clicked();
        let factor = super::arrangement::warp_factor(half, double);
        let bpm = new.or(factor.map(|f| (bpm * f).clamp(20.0, 999.0)));
        if let Some(bpm) = bpm.filter(|_| warp) {
            actions.push(match clip {
                ClipRef::Timeline(id) => Action::Clip(ClipAction::Warp(id, Some(bpm))),
                ClipRef::Slot(track, scene) => {
                    Action::Slot(SlotAction::Warp(track, scene, Some(bpm)))
                }
            });
        }
    });
    ui.end_row();

    ui.label("Mode");
    ui.horizontal(|ui| {
        let mut mode = audio.warp_mode;
        ComboBox::from_id_salt(("panel warp mode", clip))
            .selected_text(mode.name())
            .width(90.0)
            .show_ui(ui, |ui| {
                for choice in WarpMode::ALL {
                    ui.selectable_value(&mut mode, choice, choice.name());
                }
            })
            .response
            .hint("Warp mode: Beats for drums, Tones for a melody, Texture for pads, Re-Pitch like a tape, Complex for full mixes");
        if mode != audio.warp_mode {
            actions.push(match clip {
                ClipRef::Timeline(id) => Action::Edit(EditAction::WarpMode(id, mode)),
                ClipRef::Slot(track, scene) => Action::Slot(SlotAction::WarpMode(track, scene, mode)),
            });
        }
        if ui
            .button("Tempo?")
            .hint("Find the tempo of the audio and turn warp on with it")
            .clicked()
        {
            actions.push(match clip {
                ClipRef::Timeline(id) => Action::Edit(EditAction::DetectTempo(id)),
                ClipRef::Slot(track, scene) => Action::Slot(SlotAction::WarpOn(track, scene)),
            });
        }
    });
    ui.end_row();
}

/// The rows of the sound: gain, transpose, reverse and the fades.
fn sound_rows(ui: &mut Ui, clip: ClipRef, audio: &AudioTimelineClip, actions: &mut Vec<Action>) {
    let params = audio.clip.params;
    ui.label("Gain");
    let db = f64::from(gain_to_db(params.gain).max(-70.0));
    let (_, db) = drag_field(ui, Id::unique(("panel gain", clip)), db, |v| {
        DragValue::new(v)
            .range(-70.0..=24.0)
            .speed(0.1)
            .fixed_decimals(1)
            .suffix(" dB")
    });
    if let Some(db) = db {
        actions.push(match clip {
            ClipRef::Timeline(id) => Action::Edit(EditAction::Gain(id, db as f32)),
            ClipRef::Slot(track, scene) => Action::Slot(SlotAction::Gain(track, scene, db as f32)),
        });
    }
    ui.end_row();

    ui.label("Transpose");
    let (response, semitones) = drag_field(
        ui,
        Id::unique(("panel transpose", clip)),
        f64::from(audio.transpose),
        |v| {
            DragValue::new(v)
                .range(-48.0..=48.0)
                .speed(0.1)
                .fixed_decimals(0)
                .suffix(" st")
        },
    );
    response.hint("Transpose in semitones. The audio renders again in the background.");
    if let Some(semitones) = semitones {
        let semitones = semitones.round() as f32;
        actions.push(match clip {
            ClipRef::Timeline(id) => Action::Edit(EditAction::Transpose(id, semitones)),
            ClipRef::Slot(track, scene) => {
                Action::Slot(SlotAction::Transpose(track, scene, semitones))
            }
        });
    }
    ui.end_row();

    ui.label("Reverse");
    let mut reverse = params.reverse;
    if ui.checkbox(&mut reverse, "Play backwards").changed() {
        actions.push(match clip {
            ClipRef::Timeline(id) => Action::Edit(EditAction::Reverse(id, reverse)),
            ClipRef::Slot(track, scene) => Action::Slot(SlotAction::Reverse(track, scene, reverse)),
        });
    }
    ui.end_row();

    let rate = audio.clip.sample_rate.max(1) as f32;
    let ms = |frames: u32| f64::from(frames as f32 / rate * 1_000.0);
    let fade = |ui: &mut Ui, name: &str, value: f64| {
        let (_, new) = drag_field(ui, Id::unique(("panel fade", name, clip)), value, |v| {
            DragValue::new(v)
                .range(0.0..=10_000.0)
                .speed(1.0)
                .fixed_decimals(0)
                .suffix(" ms")
        });
        new
    };
    let (fade_in, fade_out) = (ms(params.fade_in), ms(params.fade_out));
    ui.label("Fade in");
    let new_in = fade(ui, "in", fade_in);
    ui.end_row();
    ui.label("Fade out");
    let new_out = fade(ui, "out", fade_out);
    ui.end_row();
    if new_in.is_some() || new_out.is_some() {
        let (a, b) = (
            new_in.unwrap_or(fade_in) as f32,
            new_out.unwrap_or(fade_out) as f32,
        );
        actions.push(match clip {
            ClipRef::Timeline(id) => Action::Edit(EditAction::Fades(id, a, b)),
            ClipRef::Slot(track, scene) => Action::Slot(SlotAction::Fades(track, scene, a, b)),
        });
    }
}

/// The rows of the loop: on or off and the loop length in bars.
fn loop_rows(
    ui: &mut Ui,
    controller: &Controller,
    clip: ClipRef,
    audio: &AudioTimelineClip,
    actions: &mut Vec<Action>,
) {
    ui.label("Loop");
    let params = audio.clip.params;
    match clip {
        ClipRef::Slot(track, scene) => {
            let slot = controller.project().slot(track, scene);
            let mut looped = slot.is_some_and(sounder_model::SlotModel::plays_on);
            if ui
                .checkbox(&mut looped, "Repeat the clip")
                .hint("Repeat the clip in its line. The slot menu has a number of times too.")
                .changed()
            {
                actions.push(SlotAction::Loop(track, scene, looped).into());
            }
        }
        ClipRef::Timeline(id) => {
            let settings = controller.settings();
            let bar = f64::from(settings.time_signature.ticks_per_bar());
            let length = controller
                .project()
                .clip(id)
                .map_or(bar, |(_, c)| c.length(settings.tempo));
            ui.horizontal(|ui| {
                let mut looped = params.looped;
                if ui
                    .checkbox(&mut looped, "Repeat")
                    .hint("Repeat the clip content in the clip length")
                    .changed()
                {
                    let bars = (length / bar).ceil().max(1.0) * bar;
                    actions.push(ClipAction::Loop(id, looped.then_some(bars)).into());
                }
                if params.looped {
                    let bars = params.loop_length / bar;
                    let (response, new) =
                        drag_field(ui, Id::unique(("panel loop bars", id)), bars, |v| {
                            DragValue::new(v)
                                .range(0.25..=1_000.0)
                                .speed(0.05)
                                .fixed_decimals(2)
                                .suffix(" bars")
                        });
                    response.hint("The length of the looped clip in bars");
                    if let Some(bars) = new {
                        actions.push(ClipAction::Loop(id, Some(bars * bar)).into());
                    }
                }
            });
            if params.looped {
                ui.end_row();
                ui.label("Loop seam");
                let rate = audio.clip.sample_rate.max(1) as f32;
                let seam = f64::from(params.seam_fade as f32 / rate * 1_000.0);
                let (response, new) = drag_field(ui, Id::unique(("panel seam", id)), seam, |v| {
                    DragValue::new(v)
                        .range(0.0..=1_000.0)
                        .speed(0.5)
                        .fixed_decimals(0)
                        .suffix(" ms")
                });
                response.hint("Crossfade at the loop seam into the audio before the loop start");
                if let Some(ms) = new {
                    actions.push(Action::Edit(EditAction::SeamFade(id, ms as f32)));
                }
            }
        }
    }
    ui.end_row();
}

/// The row of "Quantize audio": the grid, the strength and the button.
fn quantize_row(ui: &mut Ui, id: sounder_model::ClipId, actions: &mut Vec<Action>) {
    ui.label("Quantize");
    ui.horizontal(|ui| {
        let mut settings = quantize_settings(ui.ctx());
        let quarter = f64::from(TICKS_PER_QUARTER);
        ComboBox::from_id_salt(("panel quantize grid", id))
            .selected_text(grid_name(settings.grid))
            .width(52.0)
            .show_ui(ui, |ui| {
                for (name, quarters) in GRIDS {
                    ui.selectable_value(&mut settings.grid, quarters * quarter, name);
                }
            })
            .response
            .hint("The grid of Quantize audio");
        let mut percent = settings.strength * 100.0;
        ui.add(
            DragValue::new(&mut percent)
                .range(0.0..=100.0)
                .speed(1.0)
                .fixed_decimals(0)
                .suffix(" %"),
        )
        .hint("How far each hit moves to its grid step");
        settings.strength = percent / 100.0;
        set_quantize_settings(ui.ctx(), settings);
        if ui
            .button("Apply")
            .hint("Quantize audio: put the hits of the clip on the grid with warp markers. Turns warp on.")
            .clicked()
        {
            actions.push(Action::Edit(EditAction::QuantizeAudio(
                id,
                settings.grid,
                settings.strength,
            )));
        }
    });
    ui.end_row();
}
