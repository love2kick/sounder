//! The drum machine views: the pad view in the device panel and the step
//! view of a MIDI clip on a drum track.

use eframe::egui::{
    self, Button, Color32, ComboBox, CornerRadius, CursorIcon, DragValue, Id, Pos2, Rect, RichText,
    Sense, Slider, Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::ParamInfo;
use sounder_dsp::drums::{self, PAD_PARAMS, PADS, VOICE, VOICE_NAMES, Voice, pad_param};
use sounder_model::{
    InstrumentModel, MAX_NUDGE, MAX_SWING, MidiClip, Note, Step, StepSettings, TrackId, euclid_row,
    fill_row, random_row, shift_row,
};
use sounder_ui::cell;

use super::actions::Action;
use super::layouts;
use super::params::{self, ParamTarget};
use super::theme::{Palette, on_color};
use crate::controller::{ClipRef, Controller, LearnTarget, Place};
use crate::gui::info::Hint;

/// The size of a pad button in the device panel.
const PAD_SIZE: Vec2 = Vec2::new(78.0, 44.0);

/// The size of a pad button next to the step view.
const SMALL_PAD_SIZE: Vec2 = Vec2::new(36.0, 36.0);

/// The width of one character of the pad name on a small pad, in points.
const SMALL_CHAR_WIDTH: f32 = 5.5;

/// The height of the header row of the step grid, in points.
const HEADER_HEIGHT: f32 = 14.0;

/// How long a pad lights after its note starts, in seconds.
const LIGHT_SECONDS: f64 = 0.08;

/// The number of pad columns.
const PAD_COLUMNS: usize = 4;

/// The color of a selected pad and of a step. A pad with a sound has the
/// `pad` token of the palette.
const SELECTED_COLOR: Color32 = Color32::from_rgb(230, 150, 50);
const STEP_COLOR: Color32 = Color32::from_rgb(230, 150, 50);

/// The color of a pad that plays.
const LIT_COLOR: Color32 = Color32::from_rgb(250, 225, 120);

/// The width of the row names of the step view.
const ROW_NAME_WIDTH: f32 = 150.0;

/// The width of the row length field of the step view.
const ROW_LENGTH_WIDTH: f32 = 36.0;

/// The height of a step row.
const ROW_HEIGHT: f32 = 20.0;

/// The smallest and the largest width of a step cell. The grid fits the
/// width with cells of at least `MIN_CELL` points, else it scrolls.
const MIN_CELL: f32 = 10.0;
const MAX_CELL: f32 = 32.0;

/// The width of the step count handle at the end of the grid.
const HANDLE_WIDTH: f32 = 12.0;

/// The height of the velocity lane under the step grid.
const LANE_HEIGHT: f32 = 56.0;

/// The largest number of steps.
const MAX_STEPS: usize = 64;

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

/// Give the screen rectangle of a pad that the pad view drew last, for the window tests.
#[cfg(test)]
pub(super) fn pad_rect(ctx: &egui::Context, track: TrackId, pad: usize) -> Option<Rect> {
    ctx.data(|data| data.get_temp::<PadRects>(pad_rects_id()))?
        .rects
        .into_iter()
        .find(|(_, t, p)| *t == track && *p == pad)
        .map(|(rect, ..)| rect)
}

/// The velocity of a pad click without a position: the name row of the step view.
const CLICK_VELOCITY: u8 = 100;

/// Give the velocity of a press at the height `y` on a pad: 127 at the top, 1 at
/// the bottom, like the pads of FL Studio. Shift gives 127.
fn pad_velocity(rect: Rect, y: f32, shift: bool) -> u8 {
    if shift || rect.height() <= 0.0 {
        return 127;
    }
    let up = ((rect.bottom() - y) / rect.height()).clamp(0.0, 1.0);
    // The cast is exact: the value is 1 to 127.
    (1.0 + up * 126.0).round() as u8
}

/// Follow a press and a release on a widget that plays a pad.
///
/// Give `Some(true)` on the press, `Some(false)` on the release, `None`
/// otherwise. `held` keeps the key of the widget that is down now.
fn press_or_release<K: PartialEq + Copy>(
    ui: &Ui,
    response: &egui::Response,
    key: K,
    held: &mut Option<K>,
) -> Option<bool> {
    let down = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    if down && held.is_none() {
        *held = Some(key);
        Some(true)
    } else if !down && *held == Some(key) {
        *held = None;
        Some(false)
    } else {
        None
    }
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
    if let Some(index) = super::knob_link::wanted_instrument(ui.ctx(), track)
        && index < drums::VOLUME
    {
        selected = index / PAD_PARAMS;
    }
    ui.horizontal(|ui| {
        if ui.button("Load kit…").clicked() {
            actions.push(Action::OpenKitDialog(track, false));
        }
        if ui.button("Save kit…").clicked() {
            actions.push(Action::OpenKitDialog(track, true));
        }
    });
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            let look = (PAD_SIZE, &[false; PADS]);
            pads(
                ui,
                controller,
                track,
                instrument,
                &mut selected,
                look,
                actions,
            );
        });
        ui.separator();
        ui.vertical(|ui| pad_params(ui, controller, track, instrument, selected, actions));
    });
    ui.data_mut(|d| d.insert_temp(selected_id, selected));
}

/// Show the 4 x 4 pads. Pad 1 is at the bottom left.
///
/// `look` is the size of a pad and the pads that play now. A small pad
/// shows only its number: the hover text gives the name.
fn pads(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    instrument: &InstrumentModel,
    selected: &mut usize,
    look: (Vec2, &[bool; PADS]),
    actions: &mut Vec<Action>,
) {
    let (size, lit) = look;
    let small = size.x < PAD_SIZE.x;
    let clipboard_id = Id::unique("drum-pad-clipboard");
    let clipboard = ui.data(|d| d.get_temp::<(TrackId, usize)>(clipboard_id));
    let held_id = Id::unique(("drum-pad-held", track.0));
    let mut held = ui.data(|d| d.get_temp::<Option<usize>>(held_id)).flatten();
    let notes = controller.pad_notes(track).unwrap_or([0; PADS]);
    let palette = Palette::of_ui(ui);
    let mut rects = Vec::with_capacity(PADS);
    for row in (0..PADS / PAD_COLUMNS).rev() {
        ui.horizontal(|ui| {
            for column in 0..PAD_COLUMNS {
                let pad = row * PAD_COLUMNS + column;
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                rects.push((rect, track, pad));
                let fill = if lit[pad] || held == Some(pad) {
                    LIT_COLOR
                } else if pad == *selected {
                    SELECTED_COLOR
                } else {
                    palette.pad
                };
                ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                let name = pad_name(instrument, pad);
                let note = sounder_dsp::param::note_name(notes[pad]);
                let text = if small {
                    // The number and the start of the name: the hover gives all of it.
                    let room = ((size.x - 6.0) / SMALL_CHAR_WIDTH).max(1.0) as usize;
                    let short: String = name.chars().take(room).collect();
                    format!("{}\n{short}", pad + 1)
                } else {
                    format!("{} · {note}\n{name}", pad + 1)
                };
                let ink = if fill == palette.pad {
                    palette.pad_text
                } else {
                    on_color(fill)
                };
                ui.painter().text(
                    rect.left_top() + Vec2::new(4.0, 3.0),
                    egui::Align2::LEFT_TOP,
                    text,
                    egui::FontId::proportional(11.0),
                    ink,
                );
                let hover = format!(
                    "Pad {} · {note}: {name}. Click to play and select: the height of the click \
                     gives the velocity, Shift gives 127. Drop a sample, an effect or a device here. \
                     Right-click for the menu.",
                    pad + 1
                );
                match press_or_release(ui, &response, pad, &mut held) {
                    Some(true) => {
                        *selected = pad;
                        let (y, shift) = ui.input(|i| {
                            let y = i.pointer.press_origin().map_or(rect.center().y, |p| p.y);
                            (y, i.modifiers.shift)
                        });
                        let velocity = pad_velocity(rect, y, shift);
                        actions.push(Action::PreviewPad(track, pad, velocity));
                    }
                    Some(false) => actions.push(Action::PreviewPad(track, pad, 0)),
                    None => {}
                }
                let chain = sounder_model::ChainRef::Pad(track, pad);
                super::dnd::item_target(ui, &response, controller, Place::Pad(track, pad), actions);
                super::dnd::device_target(ui, &response, controller, chain, None, actions);
                response.hint(hover).context_menu(|ui| {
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
        None,
        None,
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
pub fn settings_of(midi: &MidiClip) -> StepSettings {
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

/// The pattern that the step view edits: the clip, its notes and its steps.
struct Pattern<'a> {
    clip: ClipRef,
    track: TrackId,
    midi: &'a MidiClip,
    settings: StepSettings,
    /// The MIDI note of each pad.
    pitches: [u8; PADS],
    /// The clip length in ticks.
    length: f64,
    /// The number of steps.
    count: usize,
}

impl Pattern<'_> {
    /// Make the action that sets new notes with the same length and settings.
    fn set(&self, notes: Vec<Note>, label: &'static str) -> Action {
        Action::SetSteps(self.clip, notes, self.length, self.settings.clone(), label)
    }

    /// Make the action that gives the pattern `count` steps. The steps after
    /// the old end repeat the old steps.
    fn resize(&self, count: usize, label: &'static str) -> Action {
        let new_length = count as f64 * self.settings.step;
        let notes = self.settings.convert(
            self.midi.notes(),
            &self.pitches,
            self.length,
            &self.settings,
            new_length,
        );
        Action::SetSteps(self.clip, notes, new_length, self.settings.clone(), label)
    }

    /// Make the action that writes the row of `pitch`.
    fn set_row(&self, pitch: u8, steps: &[Option<Step>], label: &'static str) -> Action {
        let notes = self
            .settings
            .write_row(self.midi.notes(), pitch, steps, self.length);
        self.set(notes, label)
    }

    /// Make the action that gives steps of the row `pitch` new velocities.
    fn set_velocities(&self, pitch: u8, velocities: &[(usize, u8)]) -> Action {
        let mut notes = self.midi.notes().to_vec();
        for &(index, velocity) in velocities {
            if let Some(step) = self.settings.read(&notes, pitch, index) {
                let step = Some(Step { velocity, ..step });
                notes = self.settings.write(&notes, pitch, index, step, self.length);
            }
        }
        self.set(notes, "Step velocity")
    }
}

/// A copy of a whole pattern for "Paste pattern".
#[derive(Clone)]
struct PatternCopy {
    /// The notes of the pads, by pad index and step.
    notes: Vec<(usize, Note)>,
    length: f64,
    settings: StepSettings,
}

/// The data of all step cells of one view.
struct CellView<'a> {
    pattern: &'a Pattern<'a>,
    /// The cell width in points.
    width: f32,
    /// The velocity of a new step.
    velocity: u8,
    /// The step that plays now (from 0, before the repeat of shorter rows), or `None`.
    playing: Option<usize>,
}

/// Show the step view of a MIDI clip on a drum track.
///
/// The pads are on the left: a click plays a pad and selects its row. Each
/// row of the grid is a pad, each column a step. A click sets or clears a
/// step, Shift+click changes the accent, Alt+drag changes the velocity, a
/// right-click opens the step settings. The lane under the grid shows the
/// velocities of the selected row.
pub fn step_view(
    ui: &mut Ui,
    controller: &Controller,
    view: &StepView,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let track = view.track;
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
    let pattern = Pattern {
        clip: view.clip,
        track,
        midi,
        count: settings.count(length),
        settings,
        pitches,
        length,
    };
    let selected_id = Id::unique(("drum-pad", track.0));
    let mut selected = ui.data(|d| d.get_temp::<usize>(selected_id)).unwrap_or(0);
    let lit = lit_pads(controller, midi, &pitches, view.play);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            pads(
                ui,
                controller,
                track,
                instrument,
                &mut selected,
                (SMALL_PAD_SIZE, &lit),
                actions,
            );
            repeat_button(ui, controller, &pattern, actions);
        });
        ui.separator();
        ui.vertical(|ui| {
            let velocity = toolbar(ui, &pattern, actions);
            grid(
                ui,
                view,
                &pattern,
                instrument,
                velocity,
                &mut selected,
                actions,
            );
        });
    });
    ui.data_mut(|d| d.insert_temp(selected_id, selected));
}

/// Tell for each pad if one of its notes started less than [`LIGHT_SECONDS`]
/// before the play position.
fn lit_pads(
    controller: &Controller,
    midi: &MidiClip,
    pitches: &[u8; PADS],
    play: Option<f64>,
) -> [bool; PADS] {
    let Some(play) = play else {
        return [false; PADS];
    };
    let window = LIGHT_SECONDS * controller.settings().tempo / 60.0 * f64::from(TICKS_PER_QUARTER);
    std::array::from_fn(|pad| {
        midi.notes()
            .iter()
            .any(|n| n.pitch == pitches[pad] && play >= n.start && play < n.start + window)
    })
}

/// Show the note repeat button. Its step is the step length of the view.
fn repeat_button(
    ui: &mut Ui,
    controller: &Controller,
    pattern: &Pattern<'_>,
    actions: &mut Vec<Action>,
) {
    let on = controller.note_repeat(pattern.track).is_some();
    let text = format!("Note repeat {}", resolution_name(pattern.settings.step));
    if ui
        .add_sized(
            [PAD_COLUMNS as f32 * (SMALL_PAD_SIZE.x + 4.0), 20.0],
            Button::selectable(on, text),
        )
        .hint(
            "Note repeat: hold a pad or a key and the note plays again at each step while the \
             transport plays. The step length of the view sets the rate.",
        )
        .clicked()
    {
        let rate = (!on).then_some(pattern.settings.step);
        actions.push(Action::NoteRepeat(pattern.track, rate));
    }
}

/// Give the name of a step length, for example "1/16".
fn resolution_name(step: f64) -> &'static str {
    let quarter = f64::from(TICKS_PER_QUARTER);
    RESOLUTIONS
        .iter()
        .find(|(_, d)| (quarter * 4.0 / f64::from(*d) - step).abs() < 1e-6)
        .map_or("other", |(name, _)| *name)
}

/// Show the toolbar of the step view: step length, step count, swing, the
/// velocity of new steps and the pattern menu. Give the velocity of new steps.
fn toolbar(ui: &mut Ui, pattern: &Pattern<'_>, actions: &mut Vec<Action>) -> u8 {
    let (track, settings, length) = (pattern.track, &pattern.settings, pattern.length);
    let notes = pattern.midi.notes();
    let velocity_id = Id::unique("drum-step-velocity");
    let mut velocity = ui.data(|d| d.get_temp::<u8>(velocity_id)).unwrap_or(100);
    ui.horizontal(|ui| {
        let quarter = f64::from(TICKS_PER_QUARTER);
        let current = resolution_name(settings.step);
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
                        let new_length = pattern.count as f64 * new.step;
                        let notes =
                            settings.convert(notes, &pattern.pitches, length, &new, new_length);
                        actions.push(Action::SetSteps(
                            pattern.clip,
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
            .selected_text(pattern.count.to_string())
            .show_ui(ui, |ui| {
                for new_count in STEP_COUNTS {
                    if ui
                        .selectable_label(pattern.count == new_count, new_count.to_string())
                        .clicked()
                    {
                        actions.push(pattern.resize(new_count, "Step count"));
                    }
                }
            });
        ui.label("Swing");
        let swing_id = Id::unique(("drum-swing", track.0));
        let mut swing = ui
            .data(|d| d.get_temp::<f32>(swing_id))
            .unwrap_or(settings.swing);
        // At most `50 %`.
        let text = format!("{:.0} %", swing * 100.0);
        let slider = Slider::new(&mut swing, 0.0..=MAX_SWING);
        let response = cell::slider_cell(ui, slider, &text, 4);
        if response.dragged() {
            ui.data_mut(|d| d.insert_temp(swing_id, swing));
        } else {
            ui.data_mut(|d| d.remove::<f32>(swing_id));
            if (swing - settings.swing).abs() > f32::EPSILON {
                let new = StepSettings {
                    swing,
                    ..settings.clone()
                };
                let notes = settings.convert(notes, &pattern.pitches, length, &new, length);
                actions.push(Action::SetSteps(pattern.clip, notes, length, new, "Swing"));
            }
        }
        ui.label("Velocity");
        ui.add(DragValue::new(&mut velocity).range(1..=127))
            .hint("The velocity of new steps");
        ui.menu_button("Pattern ⏷", |ui| pattern_menu(ui, pattern, actions));
    });
    ui.data_mut(|d| d.insert_temp(velocity_id, velocity));
    velocity
}

/// Show the pattern menu: copy, paste, clear, double and halve.
fn pattern_menu(ui: &mut Ui, pattern: &Pattern<'_>, actions: &mut Vec<Action>) {
    let clipboard_id = Id::unique("drum-pattern-clipboard");
    let clipboard = ui.data(|d| d.get_temp::<PatternCopy>(clipboard_id));
    let notes = pattern.midi.notes();
    let is_pad = |pitch: u8| pattern.pitches.contains(&pitch);
    if ui.button("Copy pattern").clicked() {
        let copy = PatternCopy {
            notes: notes
                .iter()
                .filter_map(|n| Some((pattern.pitches.iter().position(|&p| p == n.pitch)?, *n)))
                .collect(),
            length: pattern.length,
            settings: pattern.settings.clone(),
        };
        ui.data_mut(|d| d.insert_temp(clipboard_id, copy));
        ui.close();
    }
    if let Some(copy) = clipboard
        && ui
            .button("Paste pattern")
            .hint("Put the copied pattern in this clip. The pads keep their order.")
            .clicked()
    {
        let mut new: Vec<Note> = notes.iter().filter(|n| !is_pad(n.pitch)).copied().collect();
        new.extend(copy.notes.iter().map(|&(pad, note)| Note {
            pitch: pattern.pitches[pad],
            ..note
        }));
        actions.push(Action::SetSteps(
            pattern.clip,
            new,
            copy.length,
            copy.settings,
            "Paste pattern",
        ));
        ui.close();
    }
    if ui.button("Clear pattern").clicked() {
        let new = notes.iter().filter(|n| !is_pad(n.pitch)).copied().collect();
        actions.push(pattern.set(new, "Clear pattern"));
        ui.close();
    }
    ui.separator();
    let double = pattern.count * 2;
    if ui
        .add_enabled(double <= MAX_STEPS, Button::new("Double"))
        .why("Double: a pattern has at most 64 steps")
        .hint("Two times the steps: the new steps are a copy of the pattern")
        .clicked()
    {
        actions.push(pattern.resize(double, "Double pattern"));
        ui.close();
    }
    if ui
        .add_enabled(pattern.count >= 2, Button::new("Halve"))
        .why("Halve: the pattern has only one step")
        .hint("Keep the first half of the steps")
        .clicked()
    {
        actions.push(pattern.resize(pattern.count / 2, "Halve pattern"));
        ui.close();
    }
}

/// Show the step grid with the row names, the step count handle and the
/// velocity lane of the selected row.
fn grid(
    ui: &mut Ui,
    view: &StepView,
    pattern: &Pattern<'_>,
    instrument: &InstrumentModel,
    velocity: u8,
    selected: &mut usize,
    actions: &mut Vec<Action>,
) {
    let count = pattern.count;
    let area = ui.available_rect_before_wrap();
    let fixed = ROW_NAME_WIDTH + ROW_LENGTH_WIDTH + HANDLE_WIDTH + 40.0;
    let cells = CellView {
        pattern,
        width: ((area.width() - fixed) / count as f32).clamp(MIN_CELL, MAX_CELL),
        velocity,
        playing: view
            .play
            .map(|play| (play / pattern.settings.step).floor().max(0.0) as usize),
    };
    let rows_height = (area.height() - LANE_HEIGHT - 12.0).max(ROW_HEIGHT * 2.0);
    egui::ScrollArea::horizontal()
        .id_salt(("drum-grid", pattern.track.0))
        .show(ui, |ui| {
            let header = header_row(ui);
            let columns = egui::ScrollArea::vertical()
                .id_salt(("drum-rows", pattern.track.0))
                .max_height(rows_height)
                // Start at the bottom: pad 1 (often the kick) is the lowest row.
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let mut columns = Vec::new();
                    let mut grid = Rect::NOTHING;
                    for pad in (0..PADS).rev() {
                        let row = step_row(ui, view, &cells, instrument, pad, selected, actions);
                        grid = grid.union(row.iter().fold(Rect::NOTHING, |a, r| a.union(*r)));
                        if pad == *selected {
                            columns = row;
                        }
                    }
                    count_handle(ui, &cells, grid, actions);
                    columns
                })
                .inner;
            step_numbers(ui, header, &columns);
            let pad = *selected;
            velocity_lane(
                ui,
                &cells,
                pad,
                &pad_name(instrument, pad),
                &columns,
                actions,
            );
        });
}

/// Show the header of the step grid: "Row" and "Len" over the columns of
/// [`step_row`]. Give the rectangle of the header for [`step_numbers`].
fn header_row(ui: &mut Ui) -> Rect {
    ui.horizontal(|ui| {
        ui.add_sized([ROW_NAME_WIDTH, HEADER_HEIGHT], egui::Label::new("Row"))
            .hint("Click a row name to play the pad. Right-click for the row menu.");
        ui.add_sized([ROW_LENGTH_WIDTH, HEADER_HEIGHT], egui::Label::new("Len"))
            .hint("The length of the row in steps. A shorter row repeats.");
        ui.allocate_space(Vec2::new(ui.available_width(), HEADER_HEIGHT));
    })
    .response
    .rect
}

/// Paint the numbers of the steps at each beat in the header, over the step
/// cells `columns` of one row: the numbers stay over their cells.
fn step_numbers(ui: &Ui, header: Rect, columns: &[Rect]) {
    let text = ui.visuals().text_color();
    for (index, cell) in columns.iter().enumerate().step_by(4) {
        ui.painter().text(
            egui::pos2(cell.left() + 2.0, header.center().y),
            egui::Align2::LEFT_CENTER,
            (index + 1).to_string(),
            super::label_font(ui.style()),
            text,
        );
    }
}

/// Show one row of the step grid: the name with the row menu, the row
/// length and the steps. Give the rectangles of the steps.
fn step_row(
    ui: &mut Ui,
    view: &StepView,
    cells: &CellView<'_>,
    instrument: &InstrumentModel,
    pad: usize,
    selected: &mut usize,
    actions: &mut Vec<Action>,
) -> Vec<Rect> {
    let pattern = cells.pattern;
    let (track, settings, length) = (pattern.track, &pattern.settings, pattern.length);
    let pitch = pattern.pitches[pad];
    ui.horizontal(|ui| {
        let name = format!("{} {}", pad + 1, pad_name(instrument, pad));
        let label = ui
            .add_sized(
                [ROW_NAME_WIDTH, ROW_HEIGHT],
                Button::new(name).truncate().selected(pad == *selected),
            )
            .hint("Click to play the pad and select the row. Right-click for the row menu.");
        let held_id = Id::unique(("drum-row-held", track.0));
        let mut held = ui.data(|d| d.get_temp::<Option<usize>>(held_id)).flatten();
        match press_or_release(ui, &label, pad, &mut held) {
            Some(true) => {
                *selected = pad;
                let shift = ui.input(|i| i.modifiers.shift);
                let velocity = if shift { 127 } else { CLICK_VELOCITY };
                actions.push(Action::PreviewPad(track, pad, velocity));
            }
            // The release ends the note: with note repeat on, the pad repeats until then (D85).
            Some(false) => actions.push(Action::PreviewPad(track, pad, 0)),
            None => {}
        }
        ui.data_mut(|d| d.insert_temp(held_id, held));
        label.context_menu(|ui| row_menu(ui, cells, pitch, actions));
        let row = settings.row_length(pitch, pattern.count);
        let mut new_row = row;
        ui.add_sized(
            [ROW_LENGTH_WIDTH, ROW_HEIGHT],
            DragValue::new(&mut new_row).range(1..=pattern.count),
        )
        .hint("The row length in steps. A shorter row repeats (polymeter).");
        if new_row != row {
            let mut new = settings.clone();
            new.set_row_length(pitch, new_row, pattern.count);
            let notes = settings.convert(pattern.midi.notes(), &[pitch], length, &new, length);
            actions.push(Action::SetSteps(
                pattern.clip,
                notes,
                length,
                new,
                "Row length",
            ));
        }
        let rects = (0..pattern.count)
            .map(|index| {
                let (set, rect) = step_cell(ui, cells, pitch, index, row, actions);
                if let Some(velocity) = set.filter(|_| view.play_steps) {
                    // A step click is short: the release follows at once, so a
                    // note repeat stops after its first hit (D85).
                    actions.push(Action::PreviewPad(track, pad, velocity));
                    actions.push(Action::PreviewPad(track, pad, 0));
                }
                rect
            })
            .collect();
        // The room for the step count handle.
        ui.add_space(HANDLE_WIDTH);
        rects
    })
    .inner
}

/// Show the right-click menu of a row: copy, paste, clear, shift, fill,
/// random and Euclid.
fn row_menu(ui: &mut Ui, cells: &CellView<'_>, pitch: u8, actions: &mut Vec<Action>) {
    let pattern = cells.pattern;
    let clipboard_id = Id::unique("drum-row-clipboard");
    let row = pattern
        .settings
        .row(pattern.midi.notes(), pitch, pattern.length);
    let new_step = Step {
        velocity: cells.velocity,
        ..Step::default()
    };
    let mut push = |action: Action, ui: &mut Ui| {
        actions.push(action);
        ui.close();
    };
    if ui.button("Copy row").clicked() {
        ui.data_mut(|d| d.insert_temp(clipboard_id, row.clone()));
        ui.close();
    }
    if let Some(copy) = ui.data(|d| d.get_temp::<Vec<Option<Step>>>(clipboard_id))
        && ui.button("Paste row").clicked()
    {
        push(pattern.set_row(pitch, &copy, "Paste row"), ui);
    }
    if ui.button("Clear row").clicked() {
        push(pattern.set_row(pitch, &[], "Clear row"), ui);
    }
    ui.separator();
    if ui.button("Shift left").clicked() {
        push(
            pattern.set_row(pitch, &shift_row(&row, -1), "Shift row"),
            ui,
        );
    }
    if ui.button("Shift right").clicked() {
        push(pattern.set_row(pitch, &shift_row(&row, 1), "Shift row"), ui);
    }
    ui.separator();
    for every in [2, 3, 4] {
        if ui
            .button(format!("Fill every {every}"))
            .hint("Set each step of this number, from the first step. The other steps clear.")
            .clicked()
        {
            push(
                pattern.set_row(pitch, &fill_row(row.len(), every, new_step), "Fill row"),
                ui,
            );
        }
    }
    let chance_id = Id::unique("drum-row-random-chance");
    let mut chance = ui.data(|d| d.get_temp::<u8>(chance_id)).unwrap_or(50);
    ui.horizontal(|ui| {
        if ui
            .button("Random")
            .hint("Set each step with this chance. The other steps clear.")
            .clicked()
        {
            let seed = (ui.input(|i| i.time) * 1000.0) as u64;
            push(
                pattern.set_row(
                    pitch,
                    &random_row(row.len(), chance, seed, new_step),
                    "Random row",
                ),
                ui,
            );
        }
        ui.add(DragValue::new(&mut chance).range(1..=100).suffix(" %"));
    });
    ui.data_mut(|d| d.insert_temp(chance_id, chance));
    ui.menu_button("Euclid…", |ui| {
        let euclid_id = Id::unique("drum-row-euclid");
        let (mut pulses, mut rotation) = ui
            .data(|d| d.get_temp::<(usize, usize)>(euclid_id))
            .unwrap_or((4, 0));
        ui.add(
            DragValue::new(&mut pulses)
                .range(1..=row.len())
                .prefix("Hits "),
        );
        ui.add(
            DragValue::new(&mut rotation)
                .range(0..=row.len().saturating_sub(1))
                .prefix("Rotation "),
        );
        ui.data_mut(|d| d.insert_temp(euclid_id, (pulses, rotation)));
        if ui
            .button("Apply")
            .hint("Spread the hits as evenly as possible over the steps of the row")
            .clicked()
        {
            let steps = euclid_row(row.len(), pulses, rotation, new_step);
            push(pattern.set_row(pitch, &steps, "Euclid row"), ui);
        }
    });
}

/// Show the handle at the end of the grid: a drag changes the step count in
/// steps of 4.
fn count_handle(ui: &mut Ui, cells: &CellView<'_>, grid: Rect, actions: &mut Vec<Action>) {
    if !grid.is_positive() {
        return;
    }
    let pattern = cells.pattern;
    let rect = Rect::from_min_max(
        Pos2::new(grid.right() + 3.0, grid.top()),
        Pos2::new(grid.right() + HANDLE_WIDTH - 1.0, grid.bottom()),
    );
    let response = ui
        .interact(
            rect,
            Id::unique(("drum-count-handle", pattern.track.0)),
            Sense::drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .hint("Drag to change the number of steps in steps of 4");
    let column = cells.width + ui.spacing().item_spacing.x;
    let dragged = ui
        .input(|i| Some(i.pointer.interact_pos()? - i.pointer.press_origin()?))
        .filter(|_| response.dragged() || response.drag_stopped())
        .map(|delta| {
            let groups = (delta.x / (column * 4.0)).round() as isize;
            (pattern.count as isize + groups * 4).clamp(4, MAX_STEPS as isize) as usize
        });
    let painter = ui.painter();
    let active = response.hovered() || response.dragged();
    let palette = Palette::of_ui(ui);
    painter.rect_filled(
        rect,
        CornerRadius::same(2),
        palette.ink(if active { 150 } else { 80 }),
    );
    if let Some(new_count) = dragged {
        let x = grid.left() + new_count as f32 * column;
        painter.vline(x, grid.y_range(), Stroke::new(2.0, SELECTED_COLOR));
        painter.text(
            Pos2::new(x + 4.0, grid.top()),
            egui::Align2::LEFT_TOP,
            format!("{new_count} steps"),
            egui::FontId::proportional(12.0),
            palette.strong,
        );
        if response.drag_stopped() && new_count != pattern.count {
            actions.push(pattern.resize(new_count, "Step count"));
        }
    }
}

/// Show the velocity lane of the selected row under the grid. A drag sets
/// the velocities on a line from the press to the pointer, so one drag makes
/// a crescendo. `columns` are the step rectangles of the row.
fn velocity_lane(
    ui: &mut Ui,
    cells: &CellView<'_>,
    pad: usize,
    name: &str,
    columns: &[Rect],
    actions: &mut Vec<Action>,
) {
    let (Some(first), Some(last)) = (columns.first(), columns.last()) else {
        return;
    };
    let pattern = cells.pattern;
    let pitch = pattern.pitches[pad];
    let left = ui.cursor().left();
    let (row_rect, _) = ui.allocate_exact_size(
        Vec2::new(last.right() - left + HANDLE_WIDTH, LANE_HEIGHT),
        Sense::hover(),
    );
    let lane = Rect::from_x_y_ranges(first.left()..=last.right(), row_rect.y_range());
    let painter = ui.painter();
    let palette = Palette::of_ui(ui);
    painter.text(
        Pos2::new(left + 4.0, lane.top() + 2.0),
        egui::Align2::LEFT_TOP,
        format!("Velocity · {}", pad + 1),
        egui::FontId::proportional(11.0),
        palette.text,
    );
    painter.text(
        Pos2::new(left + 4.0, lane.top() + 16.0),
        egui::Align2::LEFT_TOP,
        name,
        egui::FontId::proportional(11.0),
        palette.text,
    );
    painter.rect_filled(lane, CornerRadius::same(2), palette.lane);
    let response = ui
        .interact(
            lane,
            Id::unique(("drum-velocity-lane", pattern.track.0)),
            Sense::drag(),
        )
        .hint("Drag on the bars to set the velocities. A drag over more steps draws a line.");
    let velocity_at = |y: f32| {
        (((lane.bottom() - y) / lane.height()) * 127.0)
            .round()
            .clamp(1.0, 127.0) as u8
    };
    // The new velocities while the drag runs: from the press to the pointer.
    let line = ui
        .input(|i| Some((i.pointer.press_origin()?, i.pointer.interact_pos()?)))
        .filter(|_| response.dragged() || response.drag_stopped())
        .map(|(from, to)| {
            let column_of = |x: f32| columns.iter().position(|r| x < r.right() + 1.0);
            let start = column_of(from.x).unwrap_or(columns.len() - 1);
            let end = column_of(to.x).unwrap_or(columns.len() - 1);
            let (low, high) = (start.min(end), start.max(end));
            (low..=high)
                .map(|index| {
                    let x = columns[index].center().x;
                    let part = if (to.x - from.x).abs() < 1.0 {
                        1.0
                    } else {
                        ((x - from.x) / (to.x - from.x)).clamp(0.0, 1.0)
                    };
                    (index, velocity_at(from.y + (to.y - from.y) * part))
                })
                .collect::<Vec<_>>()
        });
    let row = pattern.settings.row_length(pitch, pattern.count).max(1);
    let notes = pattern.midi.notes();
    for (index, column) in columns.iter().enumerate() {
        let Some(step) = pattern.settings.read(notes, pitch, index % row) else {
            continue;
        };
        let preview = line
            .as_ref()
            .and_then(|l| l.iter().find(|(i, _)| *i == index % row))
            .map(|(_, v)| *v);
        let velocity = preview.unwrap_or(step.velocity);
        let height = lane.height() * f32::from(velocity) / 127.0;
        let bar = Rect::from_min_max(
            Pos2::new(column.left() + 1.5, lane.bottom() - height),
            Pos2::new(column.right() - 1.5, lane.bottom()),
        );
        let alpha = if index >= row { 70 } else { 220 };
        let color =
            Color32::from_rgba_unmultiplied(STEP_COLOR.r(), STEP_COLOR.g(), STEP_COLOR.b(), alpha);
        painter.rect_filled(bar, CornerRadius::same(1), color);
        if preview.is_some() && index < row {
            painter.text(
                Pos2::new(column.center().x, bar.top() - 1.0),
                egui::Align2::CENTER_BOTTOM,
                velocity.to_string(),
                super::label_font(ui.style()),
                palette.strong,
            );
        }
    }
    if response.drag_stopped()
        && let Some(line) = line
    {
        // The copies of a shorter row change with their first step.
        let changes: Vec<(usize, u8)> = line.into_iter().filter(|(i, _)| *i < row).collect();
        if !changes.is_empty() {
            actions.push(pattern.set_velocities(pitch, &changes));
        }
    }
}

/// Show one step of the step view. `row` is the row length in steps. Give
/// the velocity of a step that a click set (else `None`), and the rectangle
/// of the step.
fn step_cell(
    ui: &mut Ui,
    view: &CellView<'_>,
    pitch: u8,
    index: usize,
    row: usize,
    actions: &mut Vec<Action>,
) -> (Option<u8>, Rect) {
    let pattern = view.pattern;
    let (settings, length) = (&pattern.settings, pattern.length);
    let notes = pattern.midi.notes();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(view.width, ROW_HEIGHT), Sense::click_and_drag());
    let step = settings.read(notes, pitch, index);
    let copy = index >= row;
    let playing = view.playing.is_some_and(|step| step % row.max(1) == index);
    // Alt+drag: the new velocity of the step while the drag runs.
    let drag_id = Id::unique(("drum-step-drag", pattern.track.0, pitch, index));
    let start_velocity = ui.data(|d| d.get_temp::<u8>(drag_id));
    let dragged_velocity = start_velocity.and_then(|start| {
        let delta = ui.input(|i| Some(i.pointer.interact_pos()? - i.pointer.press_origin()?))?;
        Some((f32::from(start) - delta.y).round().clamp(1.0, 127.0) as u8)
    });
    let beat = index.is_multiple_of(4);
    let palette = Palette::of_ui(ui);
    let background = match (playing, beat) {
        (true, _) => palette.step[2],
        (false, true) => palette.step[0],
        (false, false) => palette.step[1],
    };
    let painter = ui.painter();
    let inner = rect.shrink(1.5);
    painter.rect_filled(inner, CornerRadius::same(2), background);
    if let Some(step) = step {
        let velocity = dragged_velocity.unwrap_or(step.velocity);
        let alpha = (80.0 + 175.0 * f32::from(velocity) / 127.0) as u8;
        let alpha = if copy { alpha / 3 } else { alpha };
        let color =
            Color32::from_rgba_unmultiplied(STEP_COLOR.r(), STEP_COLOR.g(), STEP_COLOR.b(), alpha);
        painter.rect_filled(inner, CornerRadius::same(2), color);
        if velocity >= 120 {
            painter.rect_stroke(
                inner,
                2.0,
                palette.stroke(1.5, palette.selected),
                StrokeKind::Inside,
            );
        }
        let marks = match (step.ratchet > 1, step.chance < sounder_model::FULL_CHANCE) {
            (true, true) => format!("{}×?", step.ratchet),
            (true, false) => format!("{}×", step.ratchet),
            (false, true) => "?".to_owned(),
            (false, false) => String::new(),
        };
        let marks = dragged_velocity.map_or(marks, |v| v.to_string());
        if !marks.is_empty() {
            painter.text(
                inner.center(),
                egui::Align2::CENTER_CENTER,
                marks,
                super::label_font(ui.style()),
                Color32::BLACK,
            );
        }
    }
    if playing {
        painter.rect_stroke(
            rect.shrink(0.5),
            2.0,
            Stroke::new(1.5, palette.play),
            StrokeKind::Inside,
        );
    }
    if copy {
        // A copy of an earlier step of a shorter row: it changes with that step.
        return (None, rect);
    }
    let write = |new: Option<Step>, label: &'static str| {
        let notes = settings.write(notes, pitch, index, new, length);
        pattern.set(notes, label)
    };
    let mut set = None;
    if response.clicked() {
        let shift = ui.input(|i| i.modifiers.shift);
        if step.is_none() {
            set = Some(view.velocity);
        }
        actions.push(match (step, shift) {
            (Some(step), true) => {
                let velocity = if step.velocity >= 120 {
                    view.velocity.min(119)
                } else {
                    127
                };
                write(Some(Step { velocity, ..step }), "Accent")
            }
            (Some(_), false) => write(None, "Clear step"),
            (None, _) => write(
                Some(Step {
                    velocity: view.velocity,
                    ..Step::default()
                }),
                "Set step",
            ),
        });
    }
    let Some(step) = step else {
        return (set, rect);
    };
    if response.drag_started() && ui.input(|i| i.modifiers.alt) {
        ui.data_mut(|d| d.insert_temp(drag_id, step.velocity));
    }
    if response.drag_stopped() && start_velocity.is_some() {
        ui.data_mut(|d| d.remove::<u8>(drag_id));
        if let Some(velocity) = dragged_velocity.filter(|v| *v != step.velocity) {
            actions.push(write(Some(Step { velocity, ..step }), "Step velocity"));
        }
    }
    response
        .hint_with(|| {
            format!(
                "Velocity {}, chance {} %, ratchet {}. Shift+click: accent. Alt+drag: velocity. \
             Right-click: settings.",
                step.velocity, step.chance, step.ratchet
            )
        })
        .context_menu(|ui| {
            let mut changed = step;
            let velocity = Slider::new(&mut changed.velocity, 1..=127).text("Velocity");
            cell::slider_box(ui, velocity, 3);
            let nudge = Slider::new(&mut changed.nudge, 0.0..=MAX_NUDGE)
                .text("Nudge")
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0));
            cell::slider_box(ui, nudge, 4);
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
    (set, rect)
}

/// Draw a small picture of a MIDI clip in `rect`: the steps of each used
/// pad for a drum track (`pads` has the note of each pad), else the notes.
pub fn clip_picture(
    painter: &egui::Painter,
    rect: Rect,
    midi: &MidiClip,
    pads: Option<&[u8; PADS]>,
    color: Color32,
) {
    let notes = midi.notes();
    let length = midi.length().max(1.0);
    match pads {
        Some(pads) => {
            let settings = settings_of(midi);
            let count = settings.count(length);
            let used: Vec<u8> = pads
                .iter()
                .copied()
                .filter(|&p| notes.iter().any(|n| n.pitch == p))
                .collect();
            if used.is_empty() {
                return;
            }
            let row_height = rect.height() / used.len() as f32;
            let cell = rect.width() / count as f32;
            for (row, &pitch) in used.iter().enumerate() {
                // Pad 1 is at the bottom, as in the step view.
                let top = rect.bottom() - (row + 1) as f32 * row_height;
                for index in 0..count {
                    if settings.read(notes, pitch, index).is_some() {
                        let left = rect.left() + index as f32 * cell;
                        let step = Rect::from_min_size(
                            Pos2::new(left, top),
                            Vec2::new((cell - 1.0).max(1.0), row_height.max(1.0)),
                        );
                        painter.rect_filled(step, 0.0, color);
                    }
                }
            }
        }
        None => {
            let Some(low) = notes.iter().map(|n| n.pitch).min() else {
                return;
            };
            let high = notes.iter().map(|n| n.pitch).max().unwrap_or(low);
            let range = f32::from(high - low + 1);
            let height = (rect.height() / range).clamp(1.0, 3.0);
            let x_of = |tick: f64| rect.left() + (tick / length) as f32 * rect.width();
            for note in notes.iter().filter(|n| n.start < length) {
                let y = rect.bottom() - (f32::from(note.pitch - low) + 1.0) / range * rect.height();
                let right = x_of((note.start + note.length).min(length));
                let note_rect = Rect::from_min_max(
                    Pos2::new(x_of(note.start), y),
                    Pos2::new(right.max(x_of(note.start) + 1.0), y + height),
                );
                painter.rect_filled(note_rect, 0.0, color);
            }
        }
    }
}

#[cfg(test)]
mod velocity_tests {
    use super::*;

    #[test]
    fn the_press_height_gives_the_velocity() {
        let rect = Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(60.0, 50.0));
        assert_eq!(pad_velocity(rect, 100.0, false), 127);
        assert_eq!(pad_velocity(rect, 150.0, false), 1);
        assert_eq!(pad_velocity(rect, 125.0, false), 64);
        assert_eq!(pad_velocity(rect, 150.0, true), 127);
    }

    /// The name row of the step view and the pads share this helper: a click
    /// gives a press and then a release (D85).
    #[test]
    fn a_click_gives_a_press_and_then_a_release() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        use std::cell::RefCell;
        let log = RefCell::new(Vec::new());
        let held = RefCell::new(None::<usize>);
        let mut harness = Harness::new_ui(|ui| {
            let response = ui.add(egui::Button::new("1 Kick").sense(egui::Sense::click()));
            if let Some(press) = press_or_release(ui, &response, 0, &mut held.borrow_mut()) {
                log.borrow_mut().push(press);
            }
        });
        harness.run();
        let pos = harness.get_by_label("1 Kick").rect().center();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        harness
            .input_mut()
            .events
            .extend([egui::Event::PointerMoved(pos), button(true)]);
        harness.run();
        harness.input_mut().events.push(button(false));
        harness.run();
        assert_eq!(*log.borrow(), [true, false]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_names_match_step_lengths() {
        let quarter = f64::from(TICKS_PER_QUARTER);
        assert_eq!(resolution_name(quarter / 4.0), "1/16");
        assert_eq!(resolution_name(quarter / 8.0), "1/32");
        assert_eq!(resolution_name(quarter), "1/4");
        assert_eq!(resolution_name(100.0), "other");
    }
}
