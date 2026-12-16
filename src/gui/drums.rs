//! The drum machine views: the pad view in the device panel and the step
//! view of a MIDI clip on a drum track.

use eframe::egui::{
    self, Color32, ComboBox, CornerRadius, DragValue, Id, Pos2, Rect, RichText, Sense, Slider,
    Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::ParamInfo;
use sounder_dsp::drums::{self, PAD_PARAMS, PADS, VOICE, VOICE_NAMES, Voice, pad_param};
use sounder_model::{InstrumentModel, MAX_NUDGE, MAX_SWING, MidiClip, Step, StepSettings, TrackId};

use super::actions::Action;
use super::layouts;
use super::params::{self, ParamTarget};
use crate::controller::{ClipRef, Controller, LearnTarget, Place};
use crate::gui::info::Hint;

/// The size of a pad button.
const PAD_SIZE: Vec2 = Vec2::new(78.0, 44.0);

/// The number of pad columns.
const PAD_COLUMNS: usize = 4;

/// The color of a pad with a sound, of a selected pad and of a step.
const PAD_COLOR: Color32 = Color32::from_rgb(70, 82, 104);
const SELECTED_COLOR: Color32 = Color32::from_rgb(230, 150, 50);
const STEP_COLOR: Color32 = Color32::from_rgb(230, 150, 50);

/// The width of the row names of the step view.
const ROW_NAME_WIDTH: f32 = 150.0;

/// The height of a step row.
const ROW_HEIGHT: f32 = 22.0;

/// The step lengths of the step view: name and divisor of a whole note.
const RESOLUTIONS: [(&str, u32); 4] = [("1/32", 32), ("1/16", 16), ("1/8", 8), ("1/4", 4)];

/// The step counts of the step view.
const STEP_COUNTS: [usize; 4] = [16, 32, 48, 64];

/// The pads that the pad view drew in this pass: screen rectangle, track and pad.
#[derive(Clone, Default)]
struct PadRects {
    pass: u64,
    rects: Vec<(Rect, TrackId, usize)>,
}

fn pad_rects_id() -> Id {
    Id::unique("sounder-drum-pad-rects")
}

/// Give the drum pad under a screen position, if the pad view drew it in this pass.
pub fn pad_at(ctx: &egui::Context, position: Pos2) -> Option<(TrackId, usize)> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|data| data.get_temp::<PadRects>(pad_rects_id()))
        .filter(|rects| rects.pass == pass)?
        .rects
        .into_iter()
        .find(|(rect, ..)| rect.contains(position))
        .map(|(_, track, pad)| (track, pad))
}

/// Give the name of a pad: the sample file name, or the voice name.
pub fn pad_name(instrument: &InstrumentModel, pad: usize) -> String {
    let voice = Voice::from_value(
        instrument
            .params
            .get(pad_param(pad, VOICE))
            .copied()
            .unwrap_or(0.0),
    );
    if voice == Voice::Sample {
        return instrument
            .sample(pad)
            .and_then(|s| s.file.as_ref())
            .and_then(|f| f.file_stem())
            .map_or_else(
                || "(no sample)".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
    }
    VOICE_NAMES[voice.value() as usize].to_owned()
}

/// Show the drum machine of a track: kit buttons, the pads and the parameters
/// of the selected pad. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    instrument: &InstrumentModel,
    actions: &mut Vec<Action>,
) {
    let selected_id = Id::unique(("drum-pad", track.0));
    let mut selected = ui.data(|d| d.get_temp::<usize>(selected_id)).unwrap_or(0);
    ui.horizontal(|ui| {
        if ui.button("Load kit…").clicked() {
            actions.push(Action::OpenKitDialog(track, false));
        }
        if ui.button("Save kit…").clicked() {
            actions.push(Action::OpenKitDialog(track, true));
        }
    });
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| pads(ui, controller, track, instrument, &mut selected, actions));
        ui.separator();
        ui.vertical(|ui| pad_params(ui, controller, track, instrument, selected, actions));
    });
    ui.data_mut(|d| d.insert_temp(selected_id, selected));
}

/// Show the 4 x 4 pads. Pad 1 is at the bottom left.
fn pads(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    instrument: &InstrumentModel,
    selected: &mut usize,
    actions: &mut Vec<Action>,
) {
    let clipboard_id = Id::unique("drum-pad-clipboard");
    let clipboard = ui.data(|d| d.get_temp::<(TrackId, usize)>(clipboard_id));
    let held_id = Id::unique(("drum-pad-held", track.0));
    let mut held = ui.data(|d| d.get_temp::<Option<usize>>(held_id)).flatten();
    let notes = controller.pad_notes(track).unwrap_or([0; PADS]);
    let mut rects = Vec::with_capacity(PADS);
    for row in (0..PADS / PAD_COLUMNS).rev() {
        ui.horizontal(|ui| {
            for column in 0..PAD_COLUMNS {
                let pad = row * PAD_COLUMNS + column;
                let (rect, response) = ui.allocate_exact_size(PAD_SIZE, Sense::click());
                rects.push((rect, track, pad));
                let fill = if pad == *selected {
                    SELECTED_COLOR
                } else {
                    PAD_COLOR
                };
                ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                let text = format!(
                    "{} · {}\n{}",
                    pad + 1,
                    sounder_dsp::param::note_name(notes[pad]),
                    pad_name(instrument, pad)
                );
                ui.painter().text(
                    rect.left_top() + Vec2::new(4.0, 3.0),
                    egui::Align2::LEFT_TOP,
                    text,
                    egui::FontId::proportional(11.0),
                    Color32::WHITE,
                );
                let down =
                    response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
                if down && held.is_none() {
                    held = Some(pad);
                    *selected = pad;
                    actions.push(Action::PreviewPad(track, pad, 100));
                } else if !down && held == Some(pad) {
                    held = None;
                    actions.push(Action::PreviewPad(track, pad, 0));
                }
                super::browser::accept_drop(ui, &response, Place::Pad(track, pad), actions);
                response
                    .hint("Click to play and select. Drop a sample here. Right-click for the menu.")
                    .context_menu(|ui| {
                        pad_menu(ui, track, instrument, pad, clipboard, clipboard_id, actions);
                    });
            }
        });
    }
    // Read the pass number outside the lock of the memory: the context lock is not reentrant.
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| {
        d.insert_temp(held_id, held);
        let mut all = d.get_temp::<PadRects>(pad_rects_id()).unwrap_or_default();
        if all.pass != pass {
            all = PadRects {
                pass,
                rects: Vec::new(),
            };
        }
        all.rects.extend(rects);
        d.insert_temp(pad_rects_id(), all);
    });
}

/// Show the right-click menu of a pad.
fn pad_menu(
    ui: &mut Ui,
    track: TrackId,
    instrument: &InstrumentModel,
    pad: usize,
    clipboard: Option<(TrackId, usize)>,
    clipboard_id: Id,
    actions: &mut Vec<Action>,
) {
    if ui.button("Load sample…").clicked() {
        actions.push(Action::OpenSampleDialog(track, pad));
        ui.close();
    }
    if instrument.sample(pad).is_some() && ui.button("Clear sample").clicked() {
        actions.push(Action::ClearSample(track, pad));
        ui.close();
    }
    if ui
        .button("Hot-swap sample")
        .hint("Double-click a sample in the browser to load it into this pad")
        .clicked()
    {
        actions.push(Action::HotSwap(
            Place::Pad(track, pad),
            format!("pad {}", pad + 1),
        ));
        ui.close();
    }
    ui.separator();
    if ui.button("Copy pad").clicked() {
        ui.data_mut(|d| d.insert_temp(clipboard_id, (track, pad)));
        ui.close();
    }
    if let Some(from) = clipboard
        && ui.button("Paste pad").clicked()
    {
        actions.push(Action::CopyPad(from, (track, pad)));
        ui.close();
    }
    ui.separator();
    ui.menu_button("Voice", |ui| {
        let current = instrument.params.get(pad_param(pad, VOICE)).copied();
        for (index, name) in VOICE_NAMES.iter().enumerate() {
            let value = index as f32;
            if ui.selectable_label(current == Some(value), *name).clicked() {
                actions.push(Action::InstrumentParam(track, pad_param(pad, VOICE), value));
                ui.close();
            }
        }
    });
}

/// Show the parameters of the selected pad.
fn pad_params(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    instrument: &InstrumentModel,
    pad: usize,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Pad {}: {}", pad + 1, pad_name(instrument, pad))).strong());
        if ui.button("Load sample…").clicked() {
            actions.push(Action::OpenSampleDialog(track, pad));
        }
    });
    let infos = drums::params();
    // The pad parameters without the pad number (the title shows the pad), then the volume.
    let mut pad_infos: Vec<ParamInfo> = (0..PAD_PARAMS)
        .map(|param| {
            let info = infos[pad_param(pad, param)];
            ParamInfo {
                name: info
                    .name
                    .split_once(' ')
                    .and_then(|(_, rest)| rest.split_once(' '))
                    .map_or(info.name, |(_, name)| name),
                ..info
            }
        })
        .collect();
    pad_infos.push(infos[drums::VOLUME]);
    let index_of = |local: usize| {
        if local < PAD_PARAMS {
            pad_param(pad, local)
        } else {
            drums::VOLUME
        }
    };
    let values: Vec<f32> = (0..pad_infos.len())
        .map(|local| {
            let index = index_of(local);
            instrument
                .params
                .get(index)
                .copied()
                .unwrap_or(infos[index].default)
        })
        .collect();
    params::show_device(
        ui,
        controller,
        ("drum-pad", track.0, pad),
        &pad_infos,
        &values,
        Some(layouts::PAD),
        &ParamTarget {
            learn: |local| Some(LearnTarget::Instrument(track, index_of(local))),
            action: |local, value| Action::InstrumentParam(track, index_of(local), value),
            favorites_of: None,
            favorites: Vec::new(),
            mapping: None,
        },
        actions,
    );
    ui.separator();
    ui.label(RichText::new(format!("Pad {} chain", pad + 1)).strong())
        .hint(
            "The effects of this pad. A device here sets the output of the pad to \"Pad chain\".",
        );
    ui.horizontal_top(|ui| {
        super::racks::chain_devices(
            ui,
            controller,
            sounder_model::ChainRef::Pad(track, pad),
            instrument.pad_chain(pad),
            false,
            actions,
        );
    });
}

/// The settings of the step view: the clip settings or the defaults (1/16 notes).
fn settings_of(midi: &MidiClip) -> StepSettings {
    midi.steps()
        .cloned()
        .unwrap_or_else(|| StepSettings::new(f64::from(TICKS_PER_QUARTER) / 4.0))
}

/// What the step view shows: the clip, its track and the play position.
pub struct StepView {
    /// The clip.
    pub clip: ClipRef,
    /// The drum track of the clip.
    pub track: TrackId,
    /// The play position in the clip content in ticks, or `None`.
    pub play: Option<f64>,
    /// Tells if a click that sets a step also plays the pad.
    pub play_steps: bool,
}

/// The data of all step cells of one view.
struct CellView<'a> {
    clip: ClipRef,
    midi: &'a MidiClip,
    settings: &'a StepSettings,
    /// The cell width in points.
    width: f32,
    /// The velocity of a new step.
    velocity: u8,
    /// The step that plays now (from 0, before the repeat of shorter rows), or `None`.
    playing: Option<usize>,
}

/// Show the step view of a MIDI clip on a drum track.
///
/// Each row is a pad, each column a step. A click sets or clears a step,
/// Shift+click changes the accent, a right-click opens the step settings.
/// The step that plays has a light border.
pub fn step_view(
    ui: &mut Ui,
    controller: &Controller,
    view: &StepView,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let (clip, track) = (view.clip, view.track);
    let Some(instrument) = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
    else {
        return;
    };
    let Some(pitches) = controller.pad_notes(track) else {
        return;
    };
    let settings = settings_of(midi);
    let length = midi.length();
    let count = settings.count(length);
    let velocity_id = Id::unique("drum-step-velocity");
    let mut velocity = ui.data(|d| d.get_temp::<u8>(velocity_id)).unwrap_or(100);

    ui.horizontal(|ui| {
        let quarter = f64::from(TICKS_PER_QUARTER);
        let current = RESOLUTIONS
            .iter()
            .find(|(_, d)| (quarter * 4.0 / f64::from(*d) - settings.step).abs() < 1e-6)
            .map_or("other", |(name, _)| *name);
        ui.label("Step");
        ComboBox::from_id_salt(("drum-resolution", track.0))
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (name, divisor) in RESOLUTIONS {
                    if ui.selectable_label(current == name, name).clicked() {
                        let new = StepSettings {
                            step: quarter * 4.0 / f64::from(divisor),
                            ..settings.clone()
                        };
                        let new_length = count as f64 * new.step;
                        let notes =
                            settings.convert(midi.notes(), &pitches, length, &new, new_length);
                        actions.push(Action::SetSteps(
                            clip,
                            notes,
                            new_length,
                            new,
                            "Step length",
                        ));
                    }
                }
            });
        ui.label("Steps");
        ComboBox::from_id_salt(("drum-count", track.0))
            .selected_text(count.to_string())
            .show_ui(ui, |ui| {
                for new_count in STEP_COUNTS {
                    if ui
                        .selectable_label(count == new_count, new_count.to_string())
                        .clicked()
                    {
                        let new_length = new_count as f64 * settings.step;
                        let notes =
                            settings.convert(midi.notes(), &pitches, length, &settings, new_length);
                        actions.push(Action::SetSteps(
                            clip,
                            notes,
                            new_length,
                            settings.clone(),
                            "Step count",
                        ));
                    }
                }
            });
        ui.label("Swing");
        let swing_id = Id::unique(("drum-swing", track.0));
        let mut swing = ui
            .data(|d| d.get_temp::<f32>(swing_id))
            .unwrap_or(settings.swing);
        let response = ui.add(Slider::new(&mut swing, 0.0..=MAX_SWING).show_value(false));
        ui.label(format!("{:.0} %", swing * 100.0));
        if response.dragged() {
            ui.data_mut(|d| d.insert_temp(swing_id, swing));
        } else {
            ui.data_mut(|d| d.remove::<f32>(swing_id));
            if (swing - settings.swing).abs() > f32::EPSILON {
                let new = StepSettings {
                    swing,
                    ..settings.clone()
                };
                let notes = settings.convert(midi.notes(), &pitches, length, &new, length);
                actions.push(Action::SetSteps(clip, notes, length, new, "Swing"));
            }
        }
        ui.label("New step velocity");
        ui.add(DragValue::new(&mut velocity).range(1..=127));
    });
    ui.data_mut(|d| d.insert_temp(velocity_id, velocity));

    let area = ui.available_rect_before_wrap();
    let cell = ((area.width() - ROW_NAME_WIDTH - 60.0) / count as f32).clamp(10.0, 32.0);
    let cells = CellView {
        clip,
        midi,
        settings: &settings,
        width: cell,
        velocity,
        playing: view
            .play
            .map(|play| (play / settings.step).floor().max(0.0) as usize),
    };
    egui::ScrollArea::both().show(ui, |ui| {
        for pad in (0..PADS).rev() {
            let pitch = pitches[pad];
            ui.horizontal(|ui| {
                let name = format!("{} {}", pad + 1, pad_name(instrument, pad));
                let label = ui.add_sized(
                    [ROW_NAME_WIDTH, ROW_HEIGHT],
                    egui::Button::new(name).truncate(),
                );
                if label.clicked() {
                    actions.push(Action::PreviewPad(track, pad, 100));
                }
                let row = settings.row_length(pitch, count);
                let mut new_row = row;
                ui.add(DragValue::new(&mut new_row).range(1..=count))
                    .hint("The row length in steps. A shorter row repeats (polymeter).");
                if new_row != row {
                    let mut new = settings.clone();
                    new.set_row_length(pitch, new_row, count);
                    let notes = settings.convert(midi.notes(), &[pitch], length, &new, length);
                    actions.push(Action::SetSteps(clip, notes, length, new, "Row length"));
                }
                for index in 0..count {
                    let set = step_cell(ui, &cells, pitch, index, row, actions);
                    if let Some(velocity) = set.filter(|_| view.play_steps) {
                        actions.push(Action::PreviewPad(track, pad, velocity));
                    }
                }
            });
        }
    });
}

/// Show one step of the step view. `row` is the row length in steps. Give
/// the velocity of a step that a click set, else `None`.
fn step_cell(
    ui: &mut Ui,
    view: &CellView<'_>,
    pitch: u8,
    index: usize,
    row: usize,
    actions: &mut Vec<Action>,
) -> Option<u8> {
    let CellView {
        clip,
        midi,
        settings,
        width,
        velocity,
        ..
    } = *view;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());
    let step = settings.read(midi.notes(), pitch, index);
    let copy = index >= row;
    let beat = index.is_multiple_of(4);
    let background = if beat {
        Color32::from_gray(58)
    } else {
        Color32::from_gray(44)
    };
    let painter = ui.painter();
    let inner = rect.shrink(1.5);
    painter.rect_filled(inner, CornerRadius::same(2), background);
    if let Some(step) = step {
        let alpha = (80.0 + 175.0 * f32::from(step.velocity) / 127.0) as u8;
        let alpha = if copy { alpha / 3 } else { alpha };
        let color =
            Color32::from_rgba_unmultiplied(STEP_COLOR.r(), STEP_COLOR.g(), STEP_COLOR.b(), alpha);
        painter.rect_filled(inner, CornerRadius::same(2), color);
        if step.velocity >= 120 {
            painter.rect_stroke(
                inner,
                2.0,
                Stroke::new(1.5, Color32::WHITE),
                StrokeKind::Inside,
            );
        }
        let marks = match (step.ratchet > 1, step.chance < sounder_model::FULL_CHANCE) {
            (true, true) => format!("{}×?", step.ratchet),
            (true, false) => format!("{}×", step.ratchet),
            (false, true) => "?".to_owned(),
            (false, false) => String::new(),
        };
        if !marks.is_empty() {
            painter.text(
                inner.center(),
                egui::Align2::CENTER_CENTER,
                marks,
                egui::FontId::proportional(10.0),
                Color32::BLACK,
            );
        }
    }
    // The step that plays: a shorter row repeats, so its own step plays.
    if view.playing.is_some_and(|step| step % row.max(1) == index) {
        painter.rect_stroke(
            rect.shrink(0.5),
            2.0,
            Stroke::new(1.5, Color32::from_rgb(120, 230, 120)),
            StrokeKind::Inside,
        );
    }
    if copy {
        // A copy of an earlier step of a shorter row: it changes with that step.
        return None;
    }
    let length = midi.length();
    let write = |new: Option<Step>, label: &'static str| {
        let notes = settings.write(midi.notes(), pitch, index, new, length);
        Action::SetSteps(clip, notes, length, settings.clone(), label)
    };
    let mut set = None;
    if response.clicked() {
        let shift = ui.input(|i| i.modifiers.shift);
        if step.is_none() {
            set = Some(velocity);
        }
        actions.push(match (step, shift) {
            (Some(step), true) => {
                let velocity = if step.velocity >= 120 {
                    velocity.min(119)
                } else {
                    127
                };
                write(Some(Step { velocity, ..step }), "Accent")
            }
            (Some(_), false) => write(None, "Clear step"),
            (None, _) => write(
                Some(Step {
                    velocity,
                    ..Step::default()
                }),
                "Set step",
            ),
        });
    }
    let Some(step) = step else {
        return set;
    };
    response
        .hint(format!(
            "Velocity {}, chance {} %, ratchet {}. Shift+click: accent. Right-click: settings.",
            step.velocity, step.chance, step.ratchet
        ))
        .context_menu(|ui| {
            let mut changed = step;
            ui.add(Slider::new(&mut changed.velocity, 1..=127).text("Velocity"));
            ui.add(
                Slider::new(&mut changed.nudge, 0.0..=MAX_NUDGE)
                    .text("Nudge")
                    .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
            );
            ui.horizontal(|ui| {
                ui.label("Chance");
                for chance in [25, 50, 75, 100] {
                    if ui
                        .selectable_label(step.chance == chance, format!("{chance} %"))
                        .clicked()
                    {
                        changed.chance = chance;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Ratchet");
                for ratchet in 1..=sounder_model::MAX_RATCHET {
                    if ui
                        .selectable_label(step.ratchet == ratchet, ratchet.to_string())
                        .clicked()
                    {
                        changed.ratchet = ratchet;
                    }
                }
            });
            if changed != step {
                actions.push(write(Some(changed), "Step settings"));
            }
        });
    set
}
