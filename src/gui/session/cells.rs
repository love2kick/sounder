//! The texts and the menus of the cells of the Session grid.

use crate::gui::actions::{
    AskNameAction, ClipAction, DialogAction, SceneAction, SelectAction, ShowAction, SlotAction,
};
use sounder_model::ClipRepeat;

use super::*;
use crate::controller::ArrangePlace;

/// The lengths in bars that the menus of a line and of a clip show.
const LENGTHS: [u32; 6] = [1, 2, 4, 8, 16, 32];

/// The numbers of repeats that the menu of a line shows.
const REPEATS: [u32; 5] = [1, 2, 3, 4, 8];

/// The least width of the slot menu in points: the names of the "Duplicate" item differ.
const MENU_WIDTH: f32 = 200.0;

/// Give a number of bars for people: "4 bars", "1 bar", "2 beats", "1.5 bars".
/// `beats` is the number of beats in a bar.
pub(super) fn bars_text(bars: f64, beats: u32) -> String {
    let near = |value: f64| (value - value.round()).abs() < 0.02 && value.round() >= 1.0;
    let count = |value: f64, unit: &str| {
        let plural = if value == 1.0 { "" } else { "s" };
        format!("{value} {unit}{plural}")
    };
    let in_beats = bars * f64::from(beats);
    if near(bars) {
        count(bars.round(), "bar")
    } else if bars < 1.0 && near(in_beats) {
        count(in_beats.round(), "beat")
    } else if bars < 0.1 {
        "short".to_owned()
    } else {
        count((bars * 10.0).round() / 10.0, "bar")
    }
}

/// Give the length text of a cell: "4 bars", with the repeats of a shorter loop in its
/// line ("2 bars ×2"), or "2 bars, once" for a clip that does not loop. `line` is the length of
/// the line and `step` the time from one repeat to the next, in bars. The button of the slot
/// shows a number of times.
pub(super) fn length_text(
    bars: f64,
    beats: u32,
    repeat: ClipRepeat,
    line: f64,
    step: Option<f64>,
) -> String {
    let text = bars_text(bars, beats);
    match repeat {
        ClipRepeat::Once => return format!("{text}, once"),
        ClipRepeat::Times(_) => return text,
        ClipRepeat::Fill | ClipRepeat::Loop => {}
    }
    let repeats = line / step.unwrap_or(bars).max(1e-6);
    if repeats < 1.02 {
        text
    } else if (repeats - repeats.round()).abs() < 0.02 * repeats {
        format!("{text} ×{:.0}", repeats.round())
    } else {
        format!("{text} ×{repeats:.1}")
    }
}

/// The beats in a bar of a line.
pub(super) fn line_beats(controller: &Controller, scene: usize) -> u32 {
    let own = (controller.project().scenes().get(scene)).and_then(SceneModel::time_signature);
    u32::from(
        own.unwrap_or(controller.settings().time_signature)
            .numerator(),
    )
}

/// Give the length text of the clip in a slot (see [`length_text`]).
pub(super) fn slot_length_text(
    controller: &Controller,
    (track, scene): Cell,
    slot: &sounder_model::SlotModel,
) -> String {
    length_text(
        controller.slot_bars(track, scene).unwrap_or(0.0),
        line_beats(controller, scene),
        slot.repeat(),
        f64::from(controller.line_bars(scene)),
        controller.slot_repeat_step(track, scene),
    )
}

/// The texts of a cell that records or waits for its recording.
pub(super) struct RecordText {
    /// The state: "3…", "◌ in 5 beats", "● bar 2 / 4", "● 3 bars".
    pub state: String,
    /// What a click does.
    pub click: &'static str,
    /// The part of the recording that is over, or `None` without a length.
    pub part: Option<f32>,
}

/// Give the texts of a slot that records or waits for it, or `None` for
/// a slot without a recording.
pub(super) fn record_text(
    controller: &Controller,
    track: TrackId,
    slot_state: SlotState,
) -> Option<RecordText> {
    let lane = controller.lane_status(track);
    match slot_state {
        SlotState::Recording => {
            let (bar, length) = controller.slot_record_bars(track).unwrap_or((1, None));
            let ticks = controller.slot_record_length(track).unwrap_or(0.0);
            let whole = lane.and_then(|lane| lane.record_length);
            Some(RecordText {
                state: match length {
                    Some(length) => format!("● bar {bar} / {length}"),
                    None if bar == 1 => "● 1 bar".to_owned(),
                    None => format!("● {bar} bars"),
                },
                click: "click: end early",
                part: whole.map(|whole| (ticks / whole).clamp(0.0, 1.0) as f32),
            })
        }
        SlotState::Queued => {
            let beats = controller.count_in_beats();
            let left = lane.map_or(0.0, |lane| lane.fires_at - controller.play_position());
            let state = if beats > 0 {
                format!("{beats}…")
            } else if controller.settings().playing && left > 0.0 {
                let left = (left / f64::from(sounder_core::time::TICKS_PER_QUARTER)).ceil();
                format!("◌ in {left} beats")
            } else {
                "◌ waits".to_owned()
            };
            Some(RecordText {
                state,
                click: "click: cancel",
                part: None,
            })
        }
        _ => None,
    }
}

/// Give the hover text of the launch button of a full slot: what a click does.
pub(super) fn launch_hover(mode: LaunchMode, state: SlotState) -> String {
    let click = match (mode, state) {
        (LaunchMode::Toggle, SlotState::Playing) => "Stop the clip at the next grid step.",
        (LaunchMode::Toggle, SlotState::Queued) => "Cancel the launch.",
        (LaunchMode::Toggle, SlotState::Stopping) => "Cancel the stop: the clip plays on.",
        (LaunchMode::Trigger, SlotState::Playing) => "Launch the clip again from its start.",
        (LaunchMode::Gate, _) => "Launch the clip. It plays while you hold the button.",
        (LaunchMode::Repeat, _) => {
            "Launch the clip. It starts again at each grid step while you hold the button."
        }
        _ => "Launch the clip. The transport starts too.",
    };
    format!("{click} The clip is {}.", state_text(state))
}

/// Show the lengths of a line: the longest clip, or a number of bars.
pub(super) fn line_length_items(
    ui: &mut Ui,
    controller: &Controller,
    scene: usize,
    model: &SceneModel,
    actions: &mut Vec<Action>,
) {
    let fixed = model.fixed_bars();
    let auto = if fixed.is_none() {
        let now = f64::from(controller.line_bars(scene));
        format!("Longest clip (now {})", bars_text(now, 4))
    } else {
        "Longest clip".to_owned()
    };
    let mut item = |ui: &mut Ui, text: String, bars: Option<u32>| {
        if ui.radio(fixed == bars, text).clicked() {
            actions.push(SceneAction::Bars(scene, bars).into());
            ui.close();
        }
    };
    item(ui, auto, None);
    // A length from the console or an agent that is not in the list.
    let other = fixed.filter(|bars| !LENGTHS.contains(bars));
    for bars in LENGTHS.into_iter().chain(other) {
        item(ui, bars_text(f64::from(bars), 4), Some(bars));
    }
    ui.separator();
    ui.weak("New clips and recordings get this length.");
    ui.weak("It cuts no clip.");
    ui.separator();
    ui.label("Repeats in order and in the song");
    let now = model.repeat_count();
    let other = Some(now).filter(|n| !REPEATS.contains(n));
    ui.horizontal(|ui| {
        for repeats in REPEATS.into_iter().chain(other) {
            if ui
                .selectable_label(now == repeats, format!("×{repeats}"))
                .clicked()
            {
                actions.push(SceneAction::Repeats(scene, repeats).into());
                ui.close();
            }
        }
    });
}

/// Show the names for a line, each with the action that `action` gives.
pub(super) fn line_name_items(
    ui: &mut Ui,
    action: impl Fn(&str) -> Action,
    actions: &mut Vec<Action>,
) {
    for name in sounder_model::LINE_NAMES {
        if ui.button(name).clicked() {
            actions.push(action(name));
            ui.close();
        }
    }
}

/// Show the names for a new line at the end of the lines, in the first free row.
pub(super) fn new_line_items(ui: &mut Ui, scene: usize, actions: &mut Vec<Action>) {
    let insert = |name: &str| Action::Scene(SceneAction::InsertNamed(scene, name.to_owned()));
    line_name_items(ui, insert, actions);
    ui.separator();
    if ui.button("Other name…").clicked() {
        actions.push(SceneAction::AddUntil(scene + 1).into());
        actions.push(AskNameAction::Scene(scene).into());
        ui.close();
    }
}

/// Show the two menu items that copy a part of the grid into the arrangement.
pub(super) fn to_arrangement_items(
    ui: &mut Ui,
    enabled: bool,
    part: &GridPart,
    actions: &mut Vec<Action>,
) {
    let end = "Copy it to the end of the song, on its tracks. All values of the clips go along.";
    let head = "Copy it to the play head. It replaces the clips in its range.";
    for (text, hint, place) in [
        ("To the arrangement, at the end", end, ArrangePlace::End),
        (
            "To the arrangement, at the play head",
            head,
            ArrangePlace::PlayHead,
        ),
    ] {
        if ui
            .add_enabled(enabled, Button::new(text))
            .hint(hint)
            .clicked()
        {
            actions.push(SceneAction::ToArrangement(part.clone(), place).into());
            ui.close();
        }
    }
}

/// Show the lengths of the clip in a slot.
fn clip_length_items(
    ui: &mut Ui,
    controller: &Controller,
    (track, scene): Cell,
    midi: bool,
    actions: &mut Vec<Action>,
) {
    let now = controller.slot_bars(track, scene).unwrap_or(0.0);
    let line = controller.line_bars(scene);
    for bars in LENGTHS {
        let mut text = bars_text(f64::from(bars), 4);
        if bars == line {
            text.push_str(" (as the line)");
        }
        let current = (now - f64::from(bars)).abs() < 0.02;
        if ui.radio(current, text).clicked() {
            actions.push(SlotAction::Bars(track, scene, bars).into());
            ui.close();
        }
    }
    ui.separator();
    ui.weak(if midi {
        "The notes after the end stay in the clip."
    } else {
        "Warp changes the speed to this length."
    });
}

/// Show a menu item with its keys. Tell if the user clicked it.
fn item(ui: &mut Ui, text: impl Into<egui::WidgetText>, keys: &str) -> bool {
    let clicked = ui.add(Button::new(text).shortcut_text(keys)).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Show the menu of a slot: the usual actions first, all others under "More".
pub(super) fn slot_menu(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    ui.set_min_width(MENU_WIDTH);
    let cell = (track_model.id, scene);
    match controller.project().slot(cell.0, scene) {
        Some(slot) => full_menu(ui, controller, track_model, cell, slot, state, actions),
        None => {
            let slot_state = controller.slot_state(cell.0, scene);
            match record_text(controller, cell.0, slot_state) {
                Some(_) => record_menu(ui, cell, slot_state, actions),
                None => empty_menu(ui, controller, track_model, cell, state, actions),
            }
        }
    }
}

/// The menu of a slot with a clip.
fn full_menu(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    cell: Cell,
    slot: &sounder_model::SlotModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let (track, scene) = cell;
    let clip = ClipRef::Slot(track, scene);
    let midi = slot.clip.midi().is_some();
    ui.label(RichText::new(&slot.name).strong());
    if item(ui, "Edit", "") {
        actions.push(ShowAction::Editor(clip).into());
    }
    if midi {
        let (text, hint) = if controller.clip_overdub() == Some(cell) {
            ("End the overdub", END_OVERDUB_HINT)
        } else {
            ("● Overdub", OVERDUB_HINT)
        };
        let button = Button::new(text).shortcut_text("R");
        if ui.add(button).hint(hint).clicked() {
            actions.push(SlotAction::Overdub(track, scene).into());
            ui.close();
        }
    }
    ui.menu_button("Length", |ui| {
        clip_length_items(ui, controller, cell, midi, actions);
    });
    ui.menu_button("Loop", |ui| {
        super::repeat::repeat_items(ui, controller, cell, slot, state, actions);
    });
    if item(ui, "Rename…", "") {
        actions.push(AskNameAction::Clip(clip).into());
    }
    ui.menu_button("Color", |ui| {
        menus::color_items(
            ui,
            slot.color,
            "Track color",
            |color| Action::Clip(ClipAction::Color(clip, color)),
            actions,
        );
    });
    ui.separator();
    // The edits act on all selected slots when this slot is one of them.
    let block = state.block_with(cell);
    let several = block.is_some();
    let (tracks, rows) = block.unwrap_or_else(|| (vec![track], scene..scene + 1));
    if item(ui, "Copy", "Ctrl+C") {
        actions.push(SlotAction::CopyBlock(tracks.clone(), rows.clone()).into());
    }
    paste_item(ui, controller, cell, actions);
    // The copy replaces no clip and makes no line between others: the text tells
    // the line that it gets.
    let to = controller.duplicate_row(&tracks, rows.clone());
    let new = if to >= controller.project().scenes().len() {
        "new "
    } else {
        ""
    };
    if item(ui, format!("Duplicate to {new}line {}", to + 1), "Ctrl+D") {
        duplicate(controller, state, &tracks, &rows, actions);
    }
    let text = if several { "Delete clips" } else { "Delete" };
    if item(ui, text, "Del") {
        actions.push(SlotAction::ClearBlock(tracks.clone(), rows.clone()).into());
    }
    ui.separator();
    let part = GridPart::Cells(block_cells(controller, &tracks, &rows));
    to_arrangement_items(ui, true, &part, actions);
    ui.separator();
    ui.menu_button("More", |ui| {
        ui.set_min_width(MENU_WIDTH);
        ui.menu_button("Launch mode", |ui| {
            for mode in LaunchMode::ALL {
                if ui.radio(slot.mode == mode, mode.label()).clicked() {
                    actions.push(SlotAction::Mode(track, scene, mode).into());
                    ui.close();
                }
            }
        });
        if ui
            .button("Launch settings…")
            .hint("Launch grid, legato, velocity and follow action of the clip")
            .clicked()
        {
            state.launch_window = Some(cell);
            ui.close();
        }
        learn_items(
            ui,
            controller,
            LearnTarget::LaunchSlot(track, scene),
            "MIDI learn: launch this slot",
            actions,
        );
        ui.separator();
        if let Some(audio) = slot.clip.audio() {
            let on = audio.warp.is_none();
            if item(ui, if on { "Warp on" } else { "Warp off" }, "W") {
                actions.push(crate::gui::audio_panel::warp_action(clip, on));
            }
            if item(ui, "Open in the Clip tab", "Ctrl+Shift+W") {
                actions.push(ShowAction::Editor(clip).into());
            }
        }
        menus::open_tab_item(
            ui,
            "Open as a tab",
            crate::settings::ViewTab::SlotClip(track, scene),
            actions,
        );
        if midi {
            menus::freeze_clip_item(ui, controller, track, actions);
        }
        ui.separator();
        if midi
            && ui
                .button("Put on timeline (bar 1, 4 times)")
                .hint("Copy the clip to the arrangement of the track")
                .clicked()
        {
            actions.push(SlotAction::PutOnTimeline(track, scene).into());
            ui.close();
        }
        from_arrangement_item(ui, controller, track_model, scene, actions);
        if item(ui, "Load another file…", "") {
            actions.push(DialogAction::Slot(track, scene).into());
        }
        if item(ui, "Cut", "Ctrl+X") {
            actions.push(SlotAction::CutBlock(tracks, rows).into());
        }
    });
}

/// The menu of an empty slot that records or waits for it.
fn record_menu(
    ui: &mut Ui,
    (track, scene): Cell,
    slot_state: SlotState,
    actions: &mut Vec<Action>,
) {
    if slot_state == SlotState::Recording && item(ui, "End at the next bar", "R") {
        actions.push(SlotAction::Press(track, scene).into());
    }
    if item(ui, "Cancel the recording", "Del") {
        actions.push(SlotAction::CancelRecord(track).into());
    }
}

/// The menu of an empty slot.
fn empty_menu(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    cell: Cell,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let (track, scene) = cell;
    let midi = track_model.is_midi();
    if track_model.routing.group {
        ui.weak("A group has no clips.");
        if item(ui, "Stop the group", "") {
            actions.push(SlotAction::StopClips(Some(track)).into());
        }
        return;
    }
    if midi {
        let length = bars_text(f64::from(controller.line_bars(scene)), 4);
        if item(ui, format!("New clip, {length}"), "N") {
            new_clip(cell, state, actions);
        }
        if item(ui, format!("● Record {length}"), "R") {
            state.select(cell);
            actions.push(SlotAction::Record(track, scene).into());
        }
    }
    let keys = if midi { "" } else { "N" };
    if item(ui, "Load sample or MIDI file…", keys) {
        actions.push(DialogAction::Slot(track, scene).into());
    }
    paste_item(ui, controller, cell, actions);
    ui.separator();
    ui.menu_button("More", |ui| {
        ui.set_min_width(MENU_WIDTH);
        if midi {
            if ui
                .button("Record without a length")
                .hint("Record until you click the cell again. The other clips of the line do not start.")
                .clicked()
            {
                state.select(cell);
                actions.push(SlotAction::RecordOpen(track, scene).into());
                ui.close();
            }
            if ui
                .button("Capture MIDI here")
                .hint("Make a clip of the notes that you played on this track while the transport ran")
                .clicked()
            {
                actions.push(SlotAction::CaptureMidi(track, scene).into());
                actions.push(ShowAction::Editor(ClipRef::Slot(track, scene)).into());
                ui.close();
            }
        }
        from_arrangement_item(ui, controller, track_model, scene, actions);
    });
}

fn paste_item(
    ui: &mut Ui,
    controller: &Controller,
    (track, scene): Cell,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            controller.has_slot_clipboard(),
            Button::new("Paste").shortcut_text("Ctrl+V"),
        )
        .why("Paste: no clip is copied. Copy a clip first (Ctrl+C)")
        .clicked()
    {
        actions.push(SlotAction::Paste(track, scene).into());
        ui.close();
    }
}

fn from_arrangement_item(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    actions: &mut Vec<Action>,
) {
    let at = controller.settings().position;
    let tempo = controller.settings().tempo;
    let under_head = track_model
        .clips
        .iter()
        .any(|c| c.start() <= at && at < c.end(tempo));
    if ui
        .add_enabled(under_head, Button::new("Copy from the Arrangement"))
        .why("Copy from the Arrangement: the track has no clip at the play head. Move the play head onto a clip first")
        .hint("Put a copy of the timeline clip under the play head into this slot")
        .clicked()
    {
        actions.push(SlotAction::FromArrangement(track_model.id, scene).into());
        ui.close();
    }
}

/// Make an empty MIDI clip with the length of its line and open it. Its track gets
/// the keys, so that the person hears its sound at once.
pub(super) fn new_clip(cell: Cell, state: &mut SessionUi, actions: &mut Vec<Action>) {
    state.select(cell);
    actions.push(SelectAction::Track(cell.0).into());
    actions.push(SlotAction::InsertMidiClip(cell.0, cell.1).into());
    actions.push(SceneAction::Select(cell.1).into());
    actions.push(ShowAction::Editor(ClipRef::Slot(cell.0, cell.1)).into());
}

/// Duplicate a block of slots and select the copy: the next duplicate goes on from there.
pub(super) fn duplicate(
    controller: &Controller,
    state: &mut SessionUi,
    tracks: &[TrackId],
    rows: &Range<usize>,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let full = |row: usize| tracks.iter().any(|&t| project.slot(t, row).is_some());
    actions.push(SlotAction::DuplicateBlock(tracks.to_vec(), rows.clone()).into());
    if rows.clone().any(full) {
        let to = controller.duplicate_row(tracks, rows.clone());
        state.select_block(tracks, to..to + rows.len());
        state.scroll_to_slot = tracks.first().map(|&track| (track, to));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_shows_its_length_and_its_repeats() {
        let text = |bars, repeat, line| length_text(bars, 4, repeat, line, None);
        assert_eq!(text(4.0, ClipRepeat::Loop, 4.0), "4 bars");
        assert_eq!(text(1.0, ClipRepeat::Loop, 1.0), "1 bar");
        assert_eq!(text(2.0, ClipRepeat::Loop, 4.0), "2 bars ×2");
        assert_eq!(text(2.003, ClipRepeat::Loop, 4.0), "2 bars ×2");
        assert_eq!(text(3.0, ClipRepeat::Loop, 4.0), "3 bars ×1.3");
        assert_eq!(
            text(8.0, ClipRepeat::Loop, 4.0),
            "8 bars",
            "longer than its line"
        );
        assert_eq!(text(0.5, ClipRepeat::Loop, 1.0), "2 beats ×2");
        assert_eq!(text(0.25, ClipRepeat::Once, 4.0), "1 beat, once");
        assert_eq!(text(1.52, ClipRepeat::Once, 4.0), "1.5 bars, once");
        assert_eq!(text(0.01, ClipRepeat::Once, 4.0), "short, once");
        let step = |step| length_text(1.3, 4, ClipRepeat::Fill, 4.0, Some(step));
        assert_eq!(step(2.0), "1.3 bars ×2", "with silence between");
        let times = length_text(1.0, 4, ClipRepeat::Times(3), 4.0, Some(1.0));
        assert_eq!(times, "1 bar", "the button has the number");
    }

    #[test]
    fn the_launch_hint_tells_what_a_click_does() {
        let hint = launch_hover;
        assert!(hint(LaunchMode::Toggle, SlotState::Playing).starts_with("Stop the clip"));
        assert!(hint(LaunchMode::Toggle, SlotState::Queued).starts_with("Cancel the launch"));
        assert!(hint(LaunchMode::Toggle, SlotState::Stopping).starts_with("Cancel the stop"));
        assert!(hint(LaunchMode::Trigger, SlotState::Playing).contains("again"));
        assert!(hint(LaunchMode::Toggle, SlotState::Stopped).starts_with("Launch the clip"));
    }
}
