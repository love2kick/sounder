//! The MIDI tools of the piano roll: the items of the "Transform" menu with a value field,
//! and the clip operations of the "…" menu.

use eframe::egui::{self, ComboBox, DragValue, Ui};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::ProjectScale;
use sounder_model::transform::ArpOrder;

use super::again::NoteCommand;
use super::open_clip::OpenClip;
use super::{ClipEditorUi, again};
use crate::controller::NoteTool;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};

/// The values of the tools with settings. The menu keeps them between uses.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ToolSettings {
    stretch: f64,
    strum: f64,
    arp_step: f64,
    arp_order: ArpOrder,
    chop: usize,
    ramp: (u8, u8),
    spread: f64,
    humanize: (f64, u8, f64),
    velocity_range: i8,
    /// The largest change of the "Humanize" item at the top of the menu: ticks and velocity.
    pub(super) menu_humanize: (f64, u8),
}

impl Default for ToolSettings {
    fn default() -> Self {
        let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
        Self {
            stretch: 2.0,
            strum: 30.0,
            arp_step: sixteenth,
            arp_order: ArpOrder::Up,
            chop: 2,
            ramp: (40, 120),
            spread: 0.5,
            humanize: (20.0, 10, 0.1),
            velocity_range: -20,
            menu_humanize: (20.0, 10),
        }
    }
}

/// The scale of the tools: the project scale, or C major without one.
pub(super) fn tool_scale(state: &ClipEditorUi) -> ProjectScale {
    if state.scale.on {
        ProjectScale {
            root: state.scale.root,
            scale: state.scale.scale,
        }
    } else {
        crate::controller::DEFAULT_SCALE
    }
}

/// Change the selected notes (or all notes without a selection) with a tool.
pub(super) fn apply_tool(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    tool: NoteTool,
    actions: &mut Vec<Action>,
) {
    // Each use gives other random amounts.
    let seed = ui.input(|i| i.time.to_bits());
    again::run(
        state,
        clip.id,
        clip.midi,
        NoteCommand::Tool(tool),
        seed,
        actions,
    );
}

/// A menu item: a button that closes the menu. Give `true` after a click.
fn item(ui: &mut Ui, text: &str, hint: &str) -> bool {
    let clicked = ui.button(text).hint(hint).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The items of the "Transform" menu with a value field, and the items of the project scale.
pub(super) fn transform_items(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let settings = &mut state.tools;
    // A click is on one item: at most one of the groups gives a tool.
    let groups = [
        order_items(ui),
        time_items(ui, settings),
        part_items(ui, settings),
        velocity_items(ui, settings),
    ];
    if let Some(tool) = groups.into_iter().flatten().next() {
        apply_tool(ui, state, clip, tool, actions);
    }
}

/// The items that change the pitches and the order of the notes.
fn order_items(ui: &mut Ui) -> Option<NoteTool> {
    let mut tool = None;
    ui.horizontal(|ui| {
        if item(
            ui,
            "Scale step up",
            "Move the notes up one note of the project scale",
        ) {
            tool = Some(NoteTool::TransposeInScale(1));
        }
        if item(
            ui,
            "down",
            "Move the notes down one note of the project scale",
        ) {
            tool = Some(NoteTool::TransposeInScale(-1));
        }
    });
    if item(
        ui,
        "Invert",
        "Mirror the pitches: the highest note becomes the lowest",
    ) {
        tool = Some(NoteTool::Invert);
    }
    if item(ui, "Reverse", "Play the notes from the last to the first") {
        tool = Some(NoteTool::Reverse);
    }
    tool
}

/// The items that spread the notes in time.
fn time_items(ui: &mut Ui, s: &mut ToolSettings) -> Option<NoteTool> {
    let mut tool = None;
    ui.horizontal(|ui| {
        if item(
            ui,
            "Stretch",
            "Multiply the time and the lengths (2 is twice as slow)",
        ) {
            tool = Some(NoteTool::Stretch(s.stretch));
        }
        ui.add(
            DragValue::new(&mut s.stretch)
                .range(0.125..=8.0)
                .speed(0.01)
                .prefix("× "),
        );
    });
    ui.horizontal(|ui| {
        if item(
            ui,
            "Strum",
            "Play the notes of each chord one after the other",
        ) {
            tool = Some(NoteTool::Strum(s.strum));
        }
        ui.add(
            DragValue::new(&mut s.strum)
                .range(-480.0..=480.0)
                .suffix(" ticks"),
        )
        .hint("A negative value strums down");
    });
    ui.horizontal(|ui| {
        if item(ui, "Arpeggiate", "Play each chord as an arpeggio") {
            tool = Some(NoteTool::Arpeggiate(s.arp_step, s.arp_order));
        }
        ui.add(
            DragValue::new(&mut s.arp_step)
                .range(10.0..=3_840.0)
                .suffix(" ticks"),
        );
        ComboBox::from_id_salt("arp order")
            .selected_text(arp_name(s.arp_order))
            .show_ui(ui, |ui| {
                for order in [
                    ArpOrder::Up,
                    ArpOrder::Down,
                    ArpOrder::UpDown,
                    ArpOrder::Random(1),
                ] {
                    ui.selectable_value(&mut s.arp_order, order, arp_name(order));
                }
            });
    });
    tool
}

/// The items that cut and join notes, and "Humanize".
fn part_items(ui: &mut Ui, s: &mut ToolSettings) -> Option<NoteTool> {
    let mut tool = None;
    ui.horizontal(|ui| {
        if item(ui, "Chop", "Cut each note into parts") {
            tool = Some(NoteTool::Chop(s.chop));
        }
        ui.add(DragValue::new(&mut s.chop).range(2..=16).suffix(" parts"));
    });
    if item(ui, "Join", "Join touching notes of the same pitch") {
        tool = Some(NoteTool::Join);
    }
    ui.horizontal(|ui| {
        if item(
            ui,
            "Humanize",
            "Move the notes and change velocities and lengths by chance",
        ) {
            let (timing, velocity, length) = s.humanize;
            tool = Some(NoteTool::Humanize {
                timing,
                velocity,
                length,
            });
        }
        ui.add(
            DragValue::new(&mut s.humanize.0)
                .range(0.0..=240.0)
                .suffix(" ticks"),
        );
        ui.add(
            DragValue::new(&mut s.humanize.1)
                .range(0..=64)
                .prefix("vel ±"),
        );
        ui.add(
            DragValue::new(&mut s.humanize.2)
                .range(0.0..=0.5)
                .speed(0.01)
                .prefix("len ±")
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
        );
    });
    tool
}

/// The items that change the velocities.
fn velocity_items(ui: &mut Ui, s: &mut ToolSettings) -> Option<NoteTool> {
    let mut tool = None;
    ui.separator();
    ui.horizontal(|ui| {
        if item(
            ui,
            "Velocity ramp",
            "Velocities in a line from the first to the last note",
        ) {
            tool = Some(NoteTool::VelocityRamp(s.ramp.0, s.ramp.1));
        }
        ui.add(DragValue::new(&mut s.ramp.0).range(1..=127));
        ui.label("→");
        ui.add(DragValue::new(&mut s.ramp.1).range(1..=127));
    });
    ui.horizontal(|ui| {
        if item(
            ui,
            "Velocity spread",
            "Under 1 compresses the velocities, over 1 expands them",
        ) {
            tool = Some(NoteTool::VelocitySpread(s.spread));
        }
        ui.add(
            DragValue::new(&mut s.spread)
                .range(0.0..=3.0)
                .speed(0.01)
                .prefix("× "),
        );
    });
    ui.horizontal(|ui| {
        if item(
            ui,
            "Velocity range",
            "Each play gives a random velocity in this range",
        ) {
            tool = Some(NoteTool::VelocityRange(s.velocity_range));
        }
        ui.add(DragValue::new(&mut s.velocity_range).range(-127..=127));
    });
    tool
}

/// The name of an order of the arpeggio.
fn arp_name(order: ArpOrder) -> &'static str {
    match order {
        ArpOrder::Up => "Up",
        ArpOrder::Down => "Down",
        ArpOrder::UpDown => "Up and down",
        ArpOrder::Random(_) => "Random",
    }
}

/// The clip operations of the "…" menu: loop to selection, crop, duplicate
/// the loop, insert and delete time at the insert marker.
pub(super) fn clip_items(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            !state.selection.is_empty(),
            menu_button("Loop to selection", KeyCommand::LoopNotes),
        )
        .why("Loop to selection: select notes first")
        .clicked()
    {
        loop_to_selection(state, clip, actions);
        ui.close();
    }
    if item(ui, "Crop to loop", "Remove the part before the loop start") {
        actions.push(MidiClipAction::Crop(clip.id).into());
    }
    if item(
        ui,
        "Duplicate loop",
        "Copy the loop after the clip end: the loop gets twice as long",
    ) {
        actions.push(MidiClipAction::DuplicateLoop(clip.id).into());
    }
    let bar = f64::from(clip.signature.ticks_per_bar());
    if item(
        ui,
        "Insert one bar at the marker",
        "Move the notes after the insert marker one bar later",
    ) {
        actions.push(MidiClipAction::ShiftTime(clip.id, state.insert, bar).into());
    }
    let can_delete = state.insert + bar <= clip.midi.length();
    if ui
        .add_enabled(
            can_delete,
            egui::Button::new("Delete one bar at the marker"),
        )
        .why("Delete one bar: the marker is in the last bar of the clip")
        .hint("Remove the notes of one bar from the insert marker and move the later notes earlier")
        .clicked()
    {
        actions.push(MidiClipAction::ShiftTime(clip.id, state.insert, -bar).into());
        ui.close();
    }
}

/// Set the clip loop to the range of the selected notes, on whole beats.
pub(super) fn loop_to_selection(
    state: &ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let Some((start, end)) = sounder_model::transform::span(&state.selection) else {
        return;
    };
    let beat = f64::from(clip.signature.ticks_per_beat());
    let start = (start / beat).floor() * beat;
    let end = ((end / beat).ceil() * beat).max(start + beat);
    actions.push(MidiClipAction::Loop(clip.id, start, end).into());
}
