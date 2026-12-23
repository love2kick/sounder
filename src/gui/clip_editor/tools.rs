//! The toolbar of the piano roll, its menus, the right-click menus of the
//! notes and the quantize settings window.

use eframe::egui::{
    self, Align, Button, ComboBox, Layout, Popup, Rect, RichText, Slider, Ui, Vec2,
};
use sounder_core::midi::{ControlKind, NOTE_NAMES, Scale};
use sounder_core::time::TimeSignature;
use sounder_model::{MidiClip, Note, Quantization};

use super::edits::{NoteEdit, edit_notes};
use super::{ClipEditorUi, EditGrid, Fold, KEY_WIDTH, Lane, quantize_selection, replace_notes};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The controller lanes that the lane menu always offers after "Bend" and "Mod".
const MORE_LANES: [ControlKind; 2] = [ControlKind::Cc(64), ControlKind::ChannelPressure];

/// The toolbar above the notes: one row, or two rows in a narrow editor.
pub(super) fn toolbar(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    ui.horizontal_wrapped(|ui| {
        grid_menu(ui, state, "editor grid");
        ui.checkbox(&mut state.snap, "Snap")
            .hint("Positions and lengths snap to the grid. Ctrl+Alt and a click or a drag add a note without snap.");
        ui.toggle_value(&mut state.draw, "✏ Draw").hint(
            "On: a click adds a note, a drag paints a note on each grid step, Shift+drag draws one \
             long note, a click on a note removes it (B). Off: a drag draws one note. \
             Ctrl+drag selects notes in a box.",
        );
        ui.menu_button(scale_text(state), |ui| scale_items(ui, state, actions))
            .response
            .hint("The project scale, the snap to the scale and the fold of the rows");
        ui.menu_button(format!("Lane: {}", lane_name(state.lane)), |ui| {
            lane_choices(ui, state, midi);
        })
        .response
        .hint("The lane under the notes");
        super::super::line_light::separator(ui);
        let can_quantize = state.step(signature).is_some() && !midi.notes().is_empty();
        if ui
            .add_enabled(can_quantize, Button::new("Quantize"))
            .why("Quantize: set a grid and add notes first")
            .hint("Move the selected notes (or all notes) toward the grid (Ctrl+U)")
            .clicked()
        {
            quantize_selection(state, clip, midi, signature, actions);
        }
        ui.menu_button("⏷", |ui| {
            quantize_controls(ui, state);
            super::super::line_light::separator(ui);
            if ui.button("Quantize settings… (Ctrl+Shift+U)").clicked() {
                state.quantize_window = true;
                ui.close();
            }
        })
        .response
        .hint("The quantize strength, swing and note ends");
        ui.menu_button("Transform", |ui| transform_items(ui, state, clip, midi, actions))
            .response
            .hint("Change the selected notes, or all notes without a selection");
        if ui
            .button("Generate…")
            .hint("Fill the loop (or the range of the selection) with a rhythm, chords, a melody or a bass line")
            .clicked()
        {
            state.generate.open = true;
        }
        if ui
            .toggle_value(&mut state.step_input, "Step")
            .hint(
                "Step input (Ctrl+Shift+E): while the transport stops, the notes that you play \
                 go in at the insert marker, one grid step at a time. Keys held together make a \
                 chord. Right adds a rest, Left goes back, Backspace goes back and removes.",
            )
            .changed()
            && state.step_input
            && state.insert >= midi.length()
        {
            state.insert = 0.0;
        }
        ui.menu_button("…", |ui| {
            ui.checkbox(&mut state.ghosts, "Other clips")
                .hint("Show the notes of the other clips of the track in grey. A click on a grey note opens its clip.");
            ui.checkbox(&mut state.other_tracks, "Clips of other tracks")
                .hint("Show the notes of the other MIDI tracks in purple: the same scene, or the same time on the timeline. A click on such a note opens its clip.");
            super::super::line_light::separator(ui);
            super::midi_tools::clip_items(ui, state, clip, midi, signature, actions);
            super::super::line_light::separator(ui);
            if ui.button("Export MIDI…").clicked() {
                actions.push(Action::OpenMidiExportDialog(clip));
                ui.close();
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            note_counter(ui, midi.notes().len(), state.selection.len());
            let pitches: Vec<u8> = state.selection.iter().map(|n| n.pitch).collect();
            if let Some(chord) = sounder_model::transform::chord_name(&pitches)
                && fits(ui, &chord)
            {
                ui.label(RichText::new(chord).strong())
                    .hint("The chord of the selected notes");
            }
        });
    });
}

/// Show the count of the notes and of the selected notes. In a narrow
/// toolbar the text is short, and without room it does not show: it never
/// covers a control.
fn note_counter(ui: &mut Ui, notes: usize, selected: usize) {
    let texts = [
        format!("{notes} notes, {selected} selected"),
        format!("{notes} / {selected}"),
    ];
    if let Some(text) = texts.into_iter().find(|text| fits(ui, text)) {
        ui.weak(text)
            .hint("The notes of the clip, and the selected notes");
    }
}

/// Tell if `text` in the body style has room in the rest of the row of `ui`.
fn fits(ui: &Ui, text: &str) -> bool {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, ui.visuals().text_color());
    galley.size().x <= ui.available_width()
}

/// The grid menu: the grid steps, "Auto" and the triplet switch.
fn grid_menu(ui: &mut Ui, state: &mut ClipEditorUi, salt: &str) {
    let before = (state.grid, state.triplet);
    let points_per_tick = state.points_per_tick();
    let auto = EditGrid::auto(points_per_tick, state.triplet);
    let text = state.grid.label(auto, state.triplet);
    ComboBox::from_id_salt(salt)
        .selected_text(format!("Grid {text}"))
        .show_ui(ui, |ui| {
            for grid in EditGrid::ALL {
                let label = grid.label(auto, state.triplet);
                ui.selectable_value(&mut state.grid, grid, label);
            }
            ui.separator();
            ui.checkbox(&mut state.triplet, "Triplets")
                .hint("Three steps in the time of two");
        })
        .response
        .hint("The grid of the notes. \"Auto\" follows the zoom.");
    if (state.grid, state.triplet) != before {
        // A new grid gives new notes one grid step again.
        state.new_note_length = None;
    }
}

/// The text of the scale button.
fn scale_text(state: &ClipEditorUi) -> String {
    if state.scale_on {
        format!(
            "Scale: {} {}",
            NOTE_NAMES[usize::from(state.root % 12)],
            state.scale.name()
        )
    } else {
        "Scale".to_owned()
    }
}

/// The items of the scale button: the project scale (on or off, root,
/// mode), the snap of new notes and the fold.
fn scale_items(ui: &mut Ui, state: &mut ClipEditorUi, actions: &mut Vec<Action>) {
    let before = (state.scale_on, state.root, state.scale);
    ui.checkbox(&mut state.scale_on, "Project scale")
        .hint("The scale of the project. The rows of the scale are lighter, a note outside the scale gets an orange edge, and the MIDI tools use it.");
    ui.horizontal(|ui| {
        ComboBox::from_id_salt("editor root")
            .width(44.0)
            .selected_text(NOTE_NAMES[usize::from(state.root % 12)])
            .show_ui(ui, |ui| {
                for (root, name) in NOTE_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut state.root, root as u8, *name);
                }
            });
        ComboBox::from_id_salt("editor scale")
            .selected_text(state.scale.name())
            .show_ui(ui, |ui| {
                for scale in Scale::ALL {
                    ui.selectable_value(&mut state.scale, scale, scale.name());
                }
            });
    });
    let after = (state.scale_on, state.root, state.scale);
    if after != before {
        // A root or scale choice turns the scale on.
        if (after.1, after.2) != (before.1, before.2) {
            state.scale_on = true;
        }
        let scale = state.scale_on.then_some(sounder_model::ProjectScale {
            root: state.root,
            scale: state.scale,
        });
        actions.push(Action::ProjectScale(scale));
    }
    ui.checkbox(&mut state.scale_snap, "Snap new notes to the scale")
        .hint("A new note goes to the nearest note of the scale");
    ui.separator();
    ui.radio_value(&mut state.fold, Fold::All, "All rows");
    ui.radio_value(&mut state.fold, Fold::Notes, "Fold: rows with notes");
    ui.radio_value(&mut state.fold, Fold::Scale, "Fold: rows of the scale");
}

/// The name of a lane for the menus.
pub(super) fn lane_name(lane: Lane) -> String {
    match lane {
        Lane::Velocity => "Velocity".to_owned(),
        Lane::Chance => "Chance".to_owned(),
        Lane::Control(kind) => kind.name(),
    }
}

/// The lane choices: velocity, chance and the controllers.
pub(super) fn lane_choices(ui: &mut Ui, state: &mut ClipEditorUi, midi: &MidiClip) {
    ui.selectable_value(&mut state.lane, Lane::Velocity, "Velocity");
    ui.selectable_value(&mut state.lane, Lane::Chance, "Chance")
        .hint("The chance that a note plays at each pass");
    let mut kinds = vec![ControlKind::PitchBend, ControlKind::Cc(1)];
    kinds.extend(MORE_LANES);
    for kind in midi.control_kinds() {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    for kind in kinds {
        let mark = if midi.controls().iter().any(|c| c.kind == kind) {
            "● "
        } else {
            ""
        };
        ui.selectable_value(
            &mut state.lane,
            Lane::Control(kind),
            format!("{mark}{}", kind.name()),
        );
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut state.cc)
                .range(0..=127)
                .prefix("CC "),
        );
        if ui
            .small_button("Show")
            .hint("Show the lane of this controller number")
            .clicked()
        {
            state.lane = Lane::Control(ControlKind::Cc(state.cc));
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut state.pressure_key)
                .range(0..=127)
                .custom_formatter(|value, _| sounder_dsp::param::note_name(value.round() as u8)),
        );
        if ui
            .small_button("Key pressure")
            .hint("Show the polyphonic aftertouch lane of this key")
            .clicked()
        {
            state.lane = Lane::Control(ControlKind::PolyPressure(state.pressure_key));
        }
    });
}

/// The column of lane buttons left of the lane: "Vel", "Chance", "Bend",
/// "Mod" and "CC…" (a menu with the other controllers).
pub(super) fn lane_buttons(ui: &mut Ui, lane: Rect, state: &mut ClipEditorUi, midi: &MidiClip) {
    // A small padding: the names fit the narrow column. No minimum button
    // height: a button higher than its row goes below the lane, and the
    // detail area then grows a little in each frame.
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(2.0, 0.0);
        ui.spacing_mut().interact_size.y = 0.0;
        lane_button_column(ui, lane, state, midi);
    });
}

/// Show the buttons of [`lane_buttons`].
fn lane_button_column(ui: &mut Ui, lane: Rect, state: &mut ClipEditorUi, midi: &MidiClip) {
    let column = Rect::from_min_max(
        egui::pos2(lane.left() - KEY_WIDTH + 2.0, lane.top() + 2.0),
        egui::pos2(lane.left() - 2.0, lane.bottom() - 2.0),
    );
    let choices = [
        ("Vel", Lane::Velocity, "The note velocities"),
        ("Chance", Lane::Chance, "The chance that a note plays"),
        ("Bend", Lane::Control(ControlKind::PitchBend), "Pitch bend"),
        (
            "Mod",
            Lane::Control(ControlKind::Cc(1)),
            "The mod wheel (CC 1)",
        ),
    ];
    let height = (column.height() / 5.0).min(16.0);
    let size = Vec2::new(column.width(), height - 1.0);
    for (index, (text, choice, hint)) in choices.into_iter().enumerate() {
        let rect = Rect::from_min_size(column.min + Vec2::new(0.0, index as f32 * height), size);
        let button = Button::selectable(state.lane == choice, RichText::new(text).size(8.5))
            .frame_when_inactive(true)
            .truncate();
        if ui.put(rect, button).hint(hint).clicked() {
            state.lane = choice;
        }
    }
    let other = matches!(state.lane, Lane::Control(kind)
        if kind != ControlKind::PitchBend && kind != ControlKind::Cc(1));
    let text = match state.lane {
        Lane::Control(ControlKind::Cc(number)) if other => format!("CC{number}"),
        _ => "CC…".to_owned(),
    };
    let rect = Rect::from_min_size(column.min + Vec2::new(0.0, 4.0 * height), size);
    let response = ui
        .put(
            rect,
            Button::selectable(other, RichText::new(text).size(8.5))
                .frame_when_inactive(true)
                .truncate(),
        )
        .hint("The other controllers: sustain, pressure and any CC number");
    Popup::menu(&response).show(|ui| lane_choices(ui, state, midi));
}

/// The strength, swing and ends of the quantization.
fn quantize_controls(ui: &mut Ui, state: &mut ClipEditorUi) {
    let percent = |v: f64, _| format!("{:.0} %", v * 100.0);
    let strength = Slider::new(&mut state.strength, 0.0..=1.0)
        .custom_formatter(percent)
        .text("strength");
    sounder_ui::cell::slider_box(ui, strength, 5).hint("How far the notes move toward the grid");
    let swing = Slider::new(&mut state.swing, 0.0..=1.0)
        .custom_formatter(percent)
        .text("swing");
    sounder_ui::cell::slider_box(ui, swing, 5)
        .hint("Move each second grid step later, up to half a step");
    ui.checkbox(&mut state.ends, "Note ends")
        .hint("Also move the note ends to the grid");
}

/// The quantize settings window (Ctrl+Shift+U): grid, strength, swing, ends
/// and the quantization of MIDI recordings.
pub(super) fn quantize_window(
    ui: &Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let mut open = state.quantize_window;
    if !open {
        return;
    }
    egui::Window::new("Quantize settings")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            grid_menu(ui, state, "quantize window grid");
            quantize_controls(ui, state);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Also when you record");
                let mut quantization = controller.record_quantization();
                ComboBox::from_id_salt("record_quantization")
                    .selected_text(quantization.to_string())
                    .show_ui(ui, |ui| {
                        for value in Quantization::ALL {
                            if ui
                                .selectable_value(&mut quantization, value, value.to_string())
                                .clicked()
                            {
                                actions.push(Action::RecordQuantization(quantization));
                            }
                        }
                    })
                    .response
                    .hint("Move the recorded notes to this grid when a MIDI recording ends");
            });
            ui.separator();
            if ui
                .add_enabled(
                    state.step(signature).is_some() && !midi.notes().is_empty(),
                    Button::new("Quantize now"),
                )
                .why("Quantize now: set a grid and add notes first")
                .clicked()
            {
                quantize_selection(state, clip, midi, signature, actions);
            }
        });
    state.quantize_window = open;
}

/// Apply an edit to the selected notes, or to all notes without a selection.
pub(super) fn apply_edit(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    edit: NoteEdit,
    actions: &mut Vec<Action>,
) {
    let targets: Vec<Note> = if state.selection.is_empty() {
        midi.notes().to_vec()
    } else {
        state.selection.clone()
    };
    if targets.is_empty() {
        return;
    }
    let changed = edit_notes(&targets, edit, midi.length());
    if changed == targets {
        return;
    }
    let notes = replace_notes(midi.notes(), &targets, &changed);
    if !state.selection.is_empty() {
        state.selection = changed;
    }
    if let NoteEdit::Velocity(velocity) = edit {
        state.new_velocity = velocity;
    }
    actions.push(Action::SetNotes(clip, notes, edit.label().into()));
}

/// Show a menu button and close the menu after a click.
fn item(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> bool {
    let clicked = ui.button(text).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The items of the "Transform" menu.
fn transform_items(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let mut edit = None;
    if item(ui, "Legato") {
        edit = Some(NoteEdit::Legato);
    }
    ui.horizontal(|ui| {
        if ui
            .button("Humanize")
            .hint("Move the notes and change their velocities by chance")
            .clicked()
        {
            humanize(ui, state, clip, midi, actions);
            ui.close();
        }
        ui.add(
            egui::DragValue::new(&mut state.humanize.0)
                .range(0.0..=240.0)
                .suffix(" ticks"),
        )
        .hint("The largest time change of a humanize (960 ticks are a quarter note)");
        ui.add(
            egui::DragValue::new(&mut state.humanize.1)
                .range(0..=64)
                .prefix("vel ±"),
        )
        .hint("The largest velocity change of a humanize");
    });
    ui.separator();
    if item(ui, "Length × 2") {
        edit = Some(NoteEdit::ScaleLength(2.0));
    }
    if item(ui, "Length ÷ 2") {
        edit = Some(NoteEdit::ScaleLength(0.5));
    }
    if item(ui, "Octave up (Shift+Up)") {
        edit = Some(NoteEdit::Transpose(12));
    }
    if item(ui, "Octave down (Shift+Down)") {
        edit = Some(NoteEdit::Transpose(-12));
    }
    if item(ui, "Split at the insert marker (Ctrl+E)") {
        edit = Some(NoteEdit::Split(state.insert));
    }
    if let Some(edit) = edit {
        apply_edit(state, clip, midi, edit, actions);
    }
    ui.separator();
    super::midi_tools::transform_items(ui, state, clip, midi, actions);
}

/// Humanize the selected notes, or all notes without a selection.
fn humanize(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let targets: Vec<Note> = if state.selection.is_empty() {
        midi.notes().to_vec()
    } else {
        state.selection.clone()
    };
    let seed = ui.input(|i| i.time.to_bits());
    let (timing, velocity) = state.humanize;
    let changed = sounder_model::humanize_notes(&targets, timing, velocity, seed, midi.length());
    let notes = replace_notes(midi.notes(), &targets, &changed);
    if !state.selection.is_empty() {
        state.selection = changed;
    }
    actions.push(Action::SetNotes(clip, notes, "Humanize".into()));
}

/// The right-click menu of a note or of the selected notes.
pub(super) fn note_menu(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let mut edit = None;
    if item(ui, "Quantize (Ctrl+U)") {
        quantize_selection(state, clip, midi, signature, actions);
    }
    if item(ui, "Quantize settings… (Ctrl+Shift+U)") {
        state.quantize_window = true;
    }
    if item(ui, "Legato") {
        edit = Some(NoteEdit::Legato);
    }
    if item(ui, "Duplicate (Ctrl+D)") {
        super::duplicate_selection(state, clip, midi, signature, actions);
    }
    if item(ui, "Delete (Delete)") {
        super::delete_selection(state, clip, midi, actions);
    }
    let muted = !state.selection.is_empty() && state.selection.iter().all(|n| n.muted);
    if item(
        ui,
        if muted {
            "Unmute (Alt+click)"
        } else {
            "Mute (Alt+click)"
        },
    ) {
        super::midi_tools::apply_tool(
            ui,
            state,
            clip,
            midi,
            crate::controller::NoteTool::Mute(!muted),
            actions,
        );
    }
    ui.separator();
    ui.menu_button("Velocity", |ui| {
        for velocity in [127, 100, 80, 64, 40] {
            if item(ui, format!("Set {velocity}")) {
                edit = Some(NoteEdit::Velocity(velocity));
            }
        }
        ui.separator();
        for (factor, text) in [
            (0.5, "50 %"),
            (0.75, "75 %"),
            (1.25, "125 %"),
            (1.5, "150 %"),
        ] {
            if item(ui, format!("Scale {text}")) {
                edit = Some(NoteEdit::ScaleVelocity(factor));
            }
        }
        ui.weak("Keys 1 to 9 and 0 also set the velocity.");
    });
    ui.menu_button("Chance", |ui| {
        for chance in [100, 75, 50, 25, 10] {
            if item(ui, format!("{chance} %")) {
                edit = Some(NoteEdit::Chance(chance));
            }
        }
    });
    ui.menu_button("Length", |ui| {
        if item(ui, "× 2") {
            edit = Some(NoteEdit::ScaleLength(2.0));
        }
        if item(ui, "÷ 2") {
            edit = Some(NoteEdit::ScaleLength(0.5));
        }
    });
    ui.menu_button("Transpose", |ui| {
        if item(ui, "Octave up") {
            edit = Some(NoteEdit::Transpose(12));
        }
        if item(ui, "Octave down") {
            edit = Some(NoteEdit::Transpose(-12));
        }
    });
    ui.menu_button("Transform", |ui| {
        transform_items(ui, state, clip, midi, actions)
    });
    if let Some(edit) = edit {
        apply_edit(state, clip, midi, edit, actions);
    }
}

/// The right-click menu of an empty place of the piano roll.
pub(super) fn empty_menu(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            !state.clipboard.is_empty(),
            Button::new("Paste here (Ctrl+V)"),
        )
        .why("Paste: no notes are copied. Copy notes first (Ctrl+C)")
        .clicked()
    {
        super::paste(state, clip, midi, actions);
        ui.close();
    }
    if item(ui, "Select all (Ctrl+A)") {
        state.selection = midi.notes().to_vec();
    }
    if item(ui, "Quantize all notes") {
        state.selection.clear();
        quantize_selection(state, clip, midi, signature, actions);
    }
    if item(ui, "Quantize settings… (Ctrl+Shift+U)") {
        state.quantize_window = true;
    }
    if item(ui, "Generate…") {
        state.generate.open = true;
    }
}
