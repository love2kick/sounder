//! The drum machine views: the pad view in the device panel and the step
//! view of a MIDI clip on a drum track.

use std::ops::Range;

use eframe::egui::{
    self, Align2, Button, Color32, ComboBox, CornerRadius, CursorIcon, DragValue, Id, Key,
    Modifiers, PointerButton, Pos2, Rect, RichText, Sense, Slider, Stroke, StrokeKind, TextStyle,
    Ui, Vec2,
};
use sounder_core::midi::OffsetKind;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::drums::{
    PADS, PadMutes, VOICE, VOICE_NAMES, Voice, mute_param, pad_of_param, pad_param, solo_param,
};
use sounder_model::{
    ChainRef, InstrumentModel, MAX_NUDGE, MAX_SWING, MidiClip, Note, Step, StepSettings, TrackId,
    TrackModel, euclid_row, fill_row, random_row, shift_row,
};
use sounder_ui::{cell, wheel};

use super::actions::Action;
use super::mixer::cut_text;
use super::theme::{Palette, on_color};
use super::track_controls::{MUTE_COLOR, SOLO_COLOR};
use crate::controller::{ClipRef, Controller, LearnTarget, PadUse, Place};
use crate::gui::info::Hint;

mod pad_editor;
mod pad_handles;

/// The size of a pad button in the device panel.
const PAD_SIZE: Vec2 = Vec2::new(72.0, 44.0);

/// The width of the device panel around the pads and the pad editor: the
/// margins of the box and the scroll bar, in points.
const PANEL_MARGIN: f32 = 28.0;

/// The height of the title row above the pads in the box of the drum machine,
/// with its margins, in points.
const TITLE_ROW: f32 = 38.0;

/// The height of the row with the routes and the kit buttons in points, when
/// the title row has no room for them.
const TOOLS_ROW: f32 = 24.0;

/// The longest text of a note without a pad in characters: "C#-1: no pad".
const LONE_NOTE_CHARS: usize = 12;

/// The buttons of the kit files.
const KIT_BUTTONS: [&str; 2] = ["Load kit…", "Save kit…"];

/// The size of a pad button next to the step view and in a narrow device panel.
const SMALL_PAD_SIZE: Vec2 = Vec2::new(36.0, 36.0);

/// The space between the edge of a pad and its two lines of text, in points.
const PAD_TEXT_MARGIN: Vec2 = Vec2::new(4.0, 3.0);

/// The height of the header row of the step grid, in points.
const HEADER_HEIGHT: f32 = 14.0;

/// The size of the marks "M" and "S" of a pad, on a large and on a small pad.
const MARK_SIZE: [f32; 2] = [12.0, 8.0];

/// The radius of the use mark of a pad and the distance of its center from the
/// bottom right corner, on a large and on a small pad.
const USE_MARK: [(f32, f32); 2] = [(3.0, 7.0), (2.3, 3.8)];

/// The part of its opacity that a step of a silent row keeps.
const SILENT_STEP: f32 = 0.35;

/// The number of pad columns.
const PAD_COLUMNS: usize = 4;

/// The color of a selected pad and of a step. A pad with a sound has the
/// `pad` token of the palette.
const SELECTED_COLOR: Color32 = Color32::from_rgb(230, 150, 50);
const STEP_COLOR: Color32 = Color32::from_rgb(230, 150, 50);

/// The color of a pad that plays.
pub(super) const LIT_COLOR: Color32 = Color32::from_rgb(250, 225, 120);

/// The smallest and the largest width of the row names of the step view: the
/// column fits the longest pad name.
const ROW_NAME_WIDTH: [f32; 2] = [60.0, 220.0];

/// The space between the columns of a step row in points. The steps have no space.
const COLUMN_GAP: f32 = 4.0;

/// The width of the row length field of the step view.
const ROW_LENGTH_WIDTH: f32 = 40.0;

/// The height of a step row.
const ROW_HEIGHT: f32 = 20.0;

/// The smallest and the largest width of a step cell. The page fits the
/// width with cells of at least `MIN_CELL` points, else it scrolls.
const MIN_CELL: f32 = 14.0;
const MAX_CELL: f32 = 32.0;

/// The width of the step count handle at the end of the grid.
const HANDLE_WIDTH: f32 = 12.0;

/// The height of the velocity lane under the step grid.
const LANE_HEIGHT: f32 = 56.0;

/// The width of the lane menu at the left of the lane in points.
const LANE_MENU_WIDTH: f32 = 84.0;

/// The bars of a page that the user can select.
const PAGE_BARS: [usize; 3] = [1, 2, 4];

/// The largest width of a bar button in points.
const BAR_WIDTH: f32 = 30.0;

/// The smallest width of a bar button with its number in points.
const BAR_NUMBER_WIDTH: f32 = 18.0;

/// The horizontal move in points after which a drag reaches other steps: a
/// click near the edge of a cell must not set the next step.
const PAINT_DRAG: f32 = 6.0;

/// The largest number of steps that the toolbar and the handle set.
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
/// the bottom. Shift gives 127.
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

/// Give the pads of a drum track that light now, and ask for a frame when a
/// light changes. While the transport plays, the window draws anyway.
pub fn lights(ui: &Ui, controller: &Controller, track: TrackId) -> [bool; PADS] {
    let lights = controller.pad_lights(track);
    if let Some(change) = lights.change.filter(|_| !controller.settings().playing) {
        ui.ctx().request_repaint_after(change);
    }
    lights.lit
}

fn open_clip_id() -> Id {
    Id::unique("sounder-drum-open-clip")
}

/// Keep the clip of the editor for the marks of the pads.
pub fn set_open_clip(ctx: &egui::Context, clip: Option<ClipRef>) {
    ctx.data_mut(|d| d.insert_temp(open_clip_id(), clip));
}

/// The kept result of [`Controller::pad_use`] with its project revision and open clip.
type PadUses = ((u64, Option<ClipRef>), [PadUse; PADS]);

/// Tell which clips use each pad of a drum track. The notes are read again
/// only after a change of the project or of the open clip.
fn pad_uses(ui: &Ui, controller: &Controller, track: TrackId) -> [PadUse; PADS] {
    let open = ui
        .data(|d| d.get_temp::<Option<ClipRef>>(open_clip_id()))
        .flatten();
    let key = (controller.project().revision(), open);
    let id = Id::unique(("drum-pad-uses", track.0));
    if let Some((kept, uses)) = ui.data(|d| d.get_temp::<PadUses>(id))
        && kept == key
    {
        return uses;
    }
    let uses = controller.pad_use(track, open);
    ui.data_mut(|d| d.insert_temp::<PadUses>(id, (key, uses)));
    uses
}

/// Paint the mark of the clips that use a pad at its bottom right corner: a
/// dot for the open clip, a ring for only other clips.
fn use_mark(painter: &egui::Painter, rect: Rect, small: bool, used: PadUse, ink: Color32) {
    let (radius, inset) = USE_MARK[usize::from(small)];
    let center = rect.right_bottom() - Vec2::splat(inset);
    match used {
        PadUse::None => {}
        PadUse::Open => {
            painter.circle_filled(center, radius, ink);
        }
        PadUse::Other => {
            painter.circle_stroke(center, radius, Stroke::new(1.0, ink));
        }
    }
}

/// Tell which clips use a pad, for its hover text.
fn use_text(used: PadUse) -> &'static str {
    match used {
        PadUse::None => "",
        PadUse::Open => " Dot: the open clip uses this pad.",
        PadUse::Other => " Ring: only other clips of this track use this pad.",
    }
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

/// Give the place of the selected pad of a track in the egui memory. The
/// device panel and the step view share it.
fn selected_id(track: TrackId) -> Id {
    Id::unique(("drum-pad", track.0))
}

/// Give the width of the MIDI routes and of [`kit_tools`] in points.
pub fn tools_width(ui: &Ui, track: &TrackModel) -> f32 {
    let kit = KIT_BUTTONS.map(|text| super::button_width(ui, text, TextStyle::Button));
    let font = super::small_mono(ui.style());
    let note = cell::chars_width(ui, &font, LONE_NOTE_CHARS);
    super::routing::compact_width(ui, track)
        + kit.iter().sum::<f32>()
        + note
        + 3.0 * ui.spacing().item_spacing.x
}

/// Tell if `width` more points fit into the title row `ui` of a drum machine
/// without a scroll of the device panel.
pub fn title_has_room(ui: &Ui, width: f32) -> bool {
    let used = ui.min_rect().width() + ui.spacing().item_spacing.x;
    used + width <= ui.clip_rect().width() - PANEL_MARGIN
}

/// Show the buttons that load and save the kit of a drum machine, and the last
/// note that no pad plays.
pub fn kit_tools(ui: &mut Ui, controller: &Controller, track: TrackId, actions: &mut Vec<Action>) {
    if ui
        .button(KIT_BUTTONS[0])
        .hint("Load the samples and the settings of all pads from a kit file")
        .clicked()
    {
        actions.push(Action::OpenKitDialog(track, false));
    }
    if ui
        .button(KIT_BUTTONS[1])
        .hint("Save the samples and the settings of all pads to a kit file")
        .clicked()
    {
        actions.push(Action::OpenKitDialog(track, true));
    }
    let lone = controller.note_without_pad(track);
    if let Some((_, left)) = lone {
        ui.ctx().request_repaint_after(left);
    }
    let text = lone.map_or_else(String::new, |(note, _)| {
        format!("{}: no pad", sounder_dsp::param::note_name(note))
    });
    cell::small_value_text(ui, &text, LONE_NOTE_CHARS)
        .hint("The last note that no pad plays. Set the note of a pad with its Note knob.");
}

/// Give the width of the pads of `size` in points.
fn pads_width(ui: &Ui, size: Vec2) -> f32 {
    let columns = PAD_COLUMNS as f32;
    columns * size.x + (columns - 1.0) * ui.spacing().item_spacing.x
}

/// Show the drum machine of a track: the pads and the editor of the selected
/// pad. Add the actions of the user to `actions`.
///
/// The pads are small in a narrow view: the editor gets the width.
/// `tools_row` tells that the routes and the kit buttons have their own row.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    instrument: &InstrumentModel,
    tools_row: bool,
    actions: &mut Vec<Action>,
) {
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(selected_id(track)))
        .unwrap_or(0);
    if let Some(index) = super::knob_link::wanted_instrument(ui.ctx(), track)
        && let Some(pad) = pad_of_param(index)
    {
        selected = pad;
    }
    // The size of the view, not the place in it: a scroll changes nothing.
    let view = ui.clip_rect().size();
    let spacing = ui.spacing().item_spacing.x;
    let room = |pads: Vec2| view.x - PANEL_MARGIN - pads_width(ui, pads) - 6.0 - 2.0 * spacing;
    let size = if room(PAD_SIZE) >= pad_editor::wide_width() {
        PAD_SIZE
    } else {
        SMALL_PAD_SIZE
    };
    let rows = TITLE_ROW + if tools_row { TOOLS_ROW } else { 0.0 };
    let room = Vec2::new(room(size), view.y - rows);
    sounder_ui::widgets::parts_row(ui, |ui, lines| {
        ui.vertical(|ui| {
            let look = (size, &lights(ui, controller, track));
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
        lines.next(ui);
        ui.vertical(|ui| {
            pad_editor::show(ui, controller, (track, selected), instrument, room, actions);
        });
    });
    ui.data_mut(|d| d.insert_temp(selected_id(track), selected));
}

/// Show the 4 x 4 pads. Pad 1 is at the bottom left.
///
/// `look` is the size of a pad and the pads that light now. A small pad
/// shows its number and the start of its name: the hover text gives the name.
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
    let mutes = PadMutes::of(&instrument.params);
    let silent = mutes.silent();
    let uses = pad_uses(ui, controller, track);
    let mut rects = Vec::with_capacity(PADS);
    for row in (0..PADS / PAD_COLUMNS).rev() {
        ui.horizontal(|ui| {
            for column in 0..PAD_COLUMNS {
                let pad = row * PAD_COLUMNS + column;
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                rects.push((rect, track, pad));
                let fill = if lit[pad] || held == Some(pad) {
                    LIT_COLOR
                } else if silent[pad] {
                    palette.pad_silent
                } else if pad == *selected {
                    SELECTED_COLOR
                } else {
                    palette.pad
                };
                ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                if silent[pad] && pad == *selected {
                    // The fill tells the silence, the frame the selection.
                    let frame = Stroke::new(2.0, SELECTED_COLOR);
                    ui.painter()
                        .rect_stroke(rect, 4.0, frame, StrokeKind::Inside);
                }
                let name = pad_name(instrument, pad);
                let note = sounder_dsp::param::note_name(notes[pad]);
                let ink = if fill == palette.pad {
                    palette.pad_text
                } else if fill == palette.pad_silent {
                    palette.pad_silent_text
                } else {
                    on_color(fill)
                };
                pad_text(ui, rect, small, (pad, &note, &name), &mutes, ink);
                let mark = MARK_SIZE[usize::from(small)];
                // On a small pad the two marks have just the room after the number "16".
                let corner = rect.right_top() + Vec2::new(-1.0, 2.0);
                mute_marks(ui.painter(), corner, mark, &mutes, pad);
                use_mark(ui.painter(), rect, small, uses[pad], ink);
                let used = use_text(uses[pad]);
                let state = match silent_reason(&mutes, pad) {
                    Some(reason) => format!(" {reason} A click still plays it."),
                    None => String::new(),
                };
                let hover = format!(
                    "Pad {} · {note}: {name}.{state}{used} Click to play and select: the height of the click \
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
                    pad_menu(
                        ui,
                        controller,
                        (track, pad),
                        instrument,
                        (clipboard, clipboard_id),
                        actions,
                    );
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

/// Paint the two lines of a pad: its number with its `note`, and its `name`. A small pad has
/// no room for the note. A line that is too long ends with "…": the hint has all of it.
fn pad_text(
    ui: &Ui,
    rect: Rect,
    small: bool,
    (pad, note, name): (usize, &str, &str),
    mutes: &PadMutes,
    ink: Color32,
) {
    let mut font = super::label_font(ui.style());
    let mut head = rect.shrink2(PAD_TEXT_MARGIN);
    let number = if small {
        (pad + 1).to_string()
    } else {
        font.size += 1.0;
        // "S" is next to the corner, "M" is on its left.
        let marks = match (mutes.muted[pad], mutes.soloed[pad]) {
            (true, _) => 2.0,
            (false, true) => 1.0,
            (false, false) => 0.0,
        };
        head.max.x = head
            .right()
            .min(rect.right() - 1.0 - marks * (MARK_SIZE[0] + 1.0));
        format!("{} · {note}", pad + 1)
    };
    let look = (font, ink);
    let line = cut_text(ui, head, &number, look.clone(), Align2::LEFT_TOP);
    let below = rect.shrink2(PAD_TEXT_MARGIN).with_min_y(line.bottom());
    cut_text(ui, below, name, look, Align2::LEFT_TOP);
}

/// Paint the marks "M" (mute) and "S" (solo) of a pad: each mark has its own
/// place to the left of `corner` (the top right corner), so no mark moves.
fn mute_marks(painter: &egui::Painter, corner: Pos2, size: f32, mutes: &PadMutes, pad: usize) {
    for (on, place, text, color) in [
        (mutes.muted[pad], 2.0, "M", MUTE_COLOR),
        (mutes.soloed[pad], 1.0, "S", SOLO_COLOR),
    ] {
        if on {
            let left = corner.x - place * (size + 1.0);
            let rect = Rect::from_min_size(Pos2::new(left, corner.y), Vec2::splat(size));
            painter.rect_filled(rect, 2.0, color);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(size - 1.0),
                Color32::BLACK,
            );
        }
    }
}

/// Tell why the notes of a pad are silent, or `None` if they play.
fn silent_reason(mutes: &PadMutes, pad: usize) -> Option<&'static str> {
    if mutes.muted[pad] {
        Some("Muted: its notes are silent.")
    } else if mutes.silent()[pad] {
        Some("Silent: another pad has a solo.")
    } else {
        None
    }
}

/// Show the menu items "Mute" and "Solo" of a pad, and "Clear all mutes and
/// solos" when a pad of the drum machine has one.
fn mute_items(
    ui: &mut Ui,
    (track, pad): (TrackId, usize),
    mutes: &PadMutes,
    actions: &mut Vec<Action>,
) {
    let (mut mute, mut solo) = (mutes.muted[pad], mutes.soloed[pad]);
    if ui
        .checkbox(&mut mute, "Mute")
        .hint("The notes of this pad are silent, also in exports")
        .changed()
    {
        actions.push(Action::PadMute(track, pad, mute));
        ui.close();
    }
    if ui
        .checkbox(&mut solo, "Solo")
        .hint("Only the pads with a solo play, also in exports")
        .changed()
    {
        actions.push(Action::PadSolo(track, pad, solo));
        ui.close();
    }
    if mutes.any() && ui.button("Clear all mutes and solos").clicked() {
        actions.push(Action::ClearPadMutes(track));
        ui.close();
    }
    ui.separator();
}

/// Show the right-click menu of a pad. `clipboard` is the copied pad and the
/// ID of its place in the memory.
fn pad_menu(
    ui: &mut Ui,
    controller: &Controller,
    (track, pad): (TrackId, usize),
    instrument: &InstrumentModel,
    (clipboard, clipboard_id): (Option<(TrackId, usize)>, Id),
    actions: &mut Vec<Action>,
) {
    let mutes = PadMutes::of(&instrument.params);
    mute_items(ui, (track, pad), &mutes, actions);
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
        .hint(super::browser::SAMPLE_SWAP_HINT)
        .clicked()
    {
        let name = controller.chain_name(ChainRef::Pad(track, pad));
        actions.push(Action::HotSwap(Place::Pad(track, pad), name));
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
    ui.menu_button("Map mute and solo", |ui| {
        for (param, text) in [
            (mute_param(pad), "MIDI learn: mute"),
            (solo_param(pad), "MIDI learn: solo"),
        ] {
            let target = LearnTarget::Instrument(track, param);
            super::session::learn_items(ui, controller, target, text, actions);
        }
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
    /// The length of a bar in ticks.
    pub bar: f64,
    /// Tells if the page follows the play position ("Follow").
    pub follow: bool,
}

/// The bars of a pattern and its pages. A step belongs to the bar of its start.
#[derive(Debug, Clone, Copy)]
struct Pages {
    /// The steps in a bar. A step length that does not divide the bar gives a fraction.
    bar_steps: f64,
    /// The steps of the pattern.
    count: usize,
    /// The bars of a page.
    size: usize,
}

impl Pages {
    /// The number of bars of the pattern. The last bar can be shorter.
    fn bars(&self) -> usize {
        ((self.count as f64 / self.bar_steps) - 1e-6)
            .ceil()
            .max(1.0) as usize
    }

    /// The first step of `bar` (from 0), at most the end of the pattern.
    fn start(&self, bar: usize) -> usize {
        let step = (bar as f64 * self.bar_steps - 1e-6).ceil().max(0.0);
        (step as usize).min(self.count)
    }

    /// The bar of `step`.
    fn bar_of(&self, step: usize) -> usize {
        ((step as f64 + 1e-6) / self.bar_steps) as usize
    }

    /// The first bar of the page with `bar`.
    fn first(&self, bar: usize) -> usize {
        bar.min(self.bars() - 1) / self.size * self.size
    }

    /// The steps of the page with `bar`.
    fn steps(&self, bar: usize) -> Range<usize> {
        let first = self.first(bar);
        self.start(first)..self.start(first + self.size)
    }

    /// The step columns of a full page: all pages have cells of one width.
    fn columns(&self) -> usize {
        self.steps(0).len().max(1)
    }
}

/// The page of the step view of one clip.
#[derive(Debug, Clone, Copy, Default)]
struct PageState {
    /// A bar of the page that shows.
    bar: usize,
    /// The first bar of the page that played in the last frame, or `None`.
    played: Option<usize>,
    /// The rows that "Used rows" shows. A row does not go away while the user
    /// clears its last step.
    rows: [bool; PADS],
}

impl PageState {
    /// Turn the page when the song goes to another page. A page that the user
    /// selects stays until then. While a mouse button is down the page does
    /// not turn: a click or a drag goes to the steps under the pointer.
    fn follow(&mut self, ui: &Ui, pages: &Pages, playing: Option<usize>) {
        if ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            return;
        }
        let page = playing.map(|step| pages.first(pages.bar_of(step)));
        if let Some(first) = page.filter(|_| page != self.played) {
            self.bar = first;
        }
        self.played = page;
    }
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

    /// Make the action that gives steps of the row `pitch` new values of `lane`.
    fn set_lane(&self, pitch: u8, lane: StepLane, values: &[(usize, i8)]) -> Action {
        let mut notes = self.midi.notes().to_vec();
        for &(index, value) in values {
            notes = self
                .settings
                .change(&notes, pitch, index, self.length, |note| {
                    lane.set(note, value);
                });
        }
        self.set(notes, lane.label())
    }
}

/// The value that the lane under the steps shows and edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum StepLane {
    /// The velocity: a bar from the bottom.
    #[default]
    Velocity,
    /// A change against the pad: a bar from the middle line.
    Offset(OffsetKind),
}

impl StepLane {
    /// All lanes, in the order of the menu.
    const ALL: [Self; 4] = [
        Self::Velocity,
        Self::Offset(OffsetKind::Pitch),
        Self::Offset(OffsetKind::Pan),
        Self::Offset(OffsetKind::Decay),
    ];

    /// The name in the menu.
    fn name(self) -> &'static str {
        match self {
            Self::Velocity => "Velocity",
            Self::Offset(kind) => kind.name(),
        }
    }

    /// The name of the undo step.
    fn label(self) -> &'static str {
        match self {
            Self::Velocity => "Step velocity",
            Self::Offset(OffsetKind::Pitch) => "Step pitch",
            Self::Offset(OffsetKind::Pan) => "Step pan",
            Self::Offset(OffsetKind::Decay) => "Step decay",
        }
    }

    /// What the lane does, for the hint.
    fn hint(self) -> &'static str {
        match self {
            Self::Velocity => {
                "Drag on the bars to set the velocities. A drag over more steps draws a line. \
                 A double-click gives a step the velocity of new steps."
            }
            Self::Offset(OffsetKind::Pitch) => {
                "Drag to set the pitch of each step, at most 24 semitones up or down from the pad. \
                 A drag over more steps draws a line. A double-click resets a step."
            }
            Self::Offset(OffsetKind::Pan) => {
                "Drag to set the pan of each step against the pan of the pad: up is right, down is \
                 left. A drag over more steps draws a line. A double-click resets a step."
            }
            Self::Offset(OffsetKind::Decay) => {
                "Drag to set the decay of each step: from a quarter of the decay of the pad to 4 \
                 times. A drag over more steps draws a line. A double-click resets a step."
            }
        }
    }

    /// Give the value of a step.
    fn get(self, step: &Step) -> i8 {
        match self {
            Self::Velocity => step.velocity.min(127) as i8,
            Self::Offset(kind) => step.offsets.get(kind),
        }
    }

    /// Set the value of a note.
    fn set(self, note: &mut Note, value: i8) {
        match self {
            Self::Velocity => note.velocity = value.max(1) as u8,
            Self::Offset(kind) => note.offsets = note.offsets.with(kind, value),
        }
    }

    /// Give the value at `part` of the lane height, from 0 at the bottom to 1 at the top.
    fn value_at(self, part: f32) -> i8 {
        match self {
            Self::Velocity => (part * 127.0).round().clamp(1.0, 127.0) as i8,
            Self::Offset(kind) => {
                let max = f32::from(kind.max());
                ((part * 2.0 - 1.0) * max).round().clamp(-max, max) as i8
            }
        }
    }

    /// Give the part of the lane height where a value is, from 0 to 1.
    fn part_of(self, value: i8) -> f32 {
        match self {
            Self::Velocity => f32::from(value) / 127.0,
            Self::Offset(kind) => 0.5 + 0.5 * f32::from(value) / f32::from(kind.max()),
        }
    }

    /// Give the text of a value.
    fn text(self, value: i8) -> String {
        match self {
            Self::Velocity => value.to_string(),
            Self::Offset(kind) => kind.text(value),
        }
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

/// A drag over the step cells: it sets the steps from the first cell to the
/// last cell that the pointer reached, or it clears them. The first cell tells
/// which: a drag that starts on a step clears.
///
/// The drag stays in its row. A row is only [`ROW_HEIGHT`] points high, and a
/// hand that moves to the right also moves a little up or down: a hit of the
/// next pad would be an accident.
#[derive(Debug, Clone, Copy, PartialEq)]
struct StepPaint {
    clip: ClipRef,
    pad: usize,
    /// Tells if the drag sets steps (`true`) or clears them.
    set: bool,
    /// The horizontal place of the press in points.
    origin: f32,
    /// The first and the last step of the drag.
    first: usize,
    last: usize,
    /// The pass that drew the drag last: a drag of a closed view does not come back.
    pass: u64,
}

impl StepPaint {
    /// The place of the drag in the egui memory.
    fn id() -> Id {
        Id::unique("drum-step-paint")
    }

    /// Reach the step `index`. The steps between the pointer places get the
    /// drag too, so a fast pointer leaves no hole.
    fn reach(&mut self, index: usize) {
        self.first = self.first.min(index);
        self.last = self.last.max(index);
    }

    /// Give step `index` of `pad` as the drag leaves it. A step that is set
    /// keeps its values, a new step gets `velocity`.
    fn step(&self, (pad, index): (usize, usize), step: Option<Step>, velocity: u8) -> Option<Step> {
        if pad != self.pad || !(self.first..=self.last).contains(&index) {
            return step;
        }
        self.set.then(|| {
            step.unwrap_or(Step {
                velocity,
                ..Step::default()
            })
        })
    }

    /// Give the notes of the pattern after the drag.
    fn notes(&self, pattern: &Pattern<'_>, velocity: u8) -> Vec<Note> {
        let (settings, pitch) = (&pattern.settings, pattern.pitches[self.pad]);
        let mut notes = pattern.midi.notes().to_vec();
        for index in self.first..=self.last {
            let old = settings.read(&notes, pitch, index);
            let new = self.step((self.pad, index), old, velocity);
            if new != old {
                notes = settings.write(&notes, pitch, index, new, pattern.length);
            }
        }
        notes
    }
}

/// Move the drag over the step cells to the pointer and give it. The release
/// changes the clip: one undo step and one new render graph. Escape ends the
/// drag without a change. `left` is the left edge of the first step of the page.
fn step_paint(
    ui: &Ui,
    cells: &CellView<'_>,
    left: f32,
    actions: &mut Vec<Action>,
) -> Option<StepPaint> {
    let pattern = cells.pattern;
    let pass = ui.ctx().cumulative_pass_nr();
    let mut paint = ui
        .data(|d| d.get_temp::<StepPaint>(StepPaint::id()))
        .filter(|p| p.clip == pattern.clip && pass <= p.pass + 2)?;
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        ui.data_mut(|d| d.remove::<StepPaint>(StepPaint::id()));
        return None;
    }
    let (down, pointer) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
    if let Some(pointer) = pointer.filter(|p| (p.x - paint.origin).abs() >= PAINT_DRAG) {
        let x = ui.clip_rect().x_range().clamp(pointer.x);
        let column = ((x - left) / cells.width).floor().max(0.0) as usize;
        let row = (pattern.settings).row_length(pattern.pitches[paint.pad], pattern.count);
        let end = cells.page.end.min(row);
        paint.reach((cells.page.start + column).min(end.saturating_sub(1)));
    }
    paint.pass = pass;
    if down {
        ui.data_mut(|d| d.insert_temp(StepPaint::id(), paint));
    } else {
        ui.data_mut(|d| d.remove::<StepPaint>(StepPaint::id()));
        let label = if paint.set {
            "Set steps"
        } else {
            "Clear steps"
        };
        actions.push(pattern.set(paint.notes(pattern, cells.velocity), label));
    }
    Some(paint)
}

/// The data of all step cells of one view.
struct CellView<'a> {
    pattern: &'a Pattern<'a>,
    /// The steps of the page.
    page: Range<usize>,
    /// The width of the row names in points.
    names: f32,
    /// The cell width in points.
    width: f32,
    /// The velocity of a new step.
    velocity: u8,
    /// The step that plays now (from 0, before the repeat of shorter rows), or `None`.
    playing: Option<usize>,
    /// The mutes and the solos of the pads.
    mutes: PadMutes,
    /// The pads whose notes are silent.
    silent: [bool; PADS],
    /// The pads that light now.
    lit: [bool; PADS],
    /// The drag over the cells, or `None`.
    paint: Option<StepPaint>,
}

impl CellView<'_> {
    /// The distance from the left edge of a row to its first step.
    fn left(&self) -> f32 {
        self.names + ROW_LENGTH_WIDTH + 2.0 * COLUMN_GAP
    }

    /// The width of a row with a full page of `columns` steps.
    fn row_width(&self, columns: usize) -> f32 {
        self.left() + columns as f32 * self.width + HANDLE_WIDTH
    }
}

/// Show the step view of a MIDI clip on a drum track.
///
/// The pads are on the left: a click plays a pad and selects its row. Each
/// row of the grid is a pad, each column a step. A click sets or clears a
/// step, a drag sets or clears the steps of a row ([`StepPaint`]), Shift+click changes the accent, Alt+drag changes the velocity, a
/// right-click opens the step settings. The lane under the grid shows the
/// velocities, the pitches, the pans or the decays of the selected row. A long clip shows one page of its bars
/// ([`Pages`]).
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
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(selected_id(track)))
        .unwrap_or(0);
    let lit = lights(ui, controller, track);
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
                (instrument, lit),
                velocity,
                &mut selected,
                actions,
            );
        });
    });
    ui.data_mut(|d| d.insert_temp(selected_id(track), selected));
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
    ui.horizontal_wrapped(|ui| {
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
        let response = cell::slider_cell(ui, &mut swing, 0.0..=MAX_SWING, &text, 4);
        // The clip gets the value at the end of the movement: one undo step.
        if response.dragged() || wheel::is_turning(ui.ctx(), response.id) {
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

/// Show the page row: the bars of a page, "Used rows" and a button for each
/// bar. Give the pages and tell if only the used rows show.
///
/// `room` is the width for the steps in points: "Auto" takes the largest page
/// with cells of at least [`MIN_CELL`] points.
fn page_row(
    ui: &mut Ui,
    view: &StepView,
    pattern: &Pattern<'_>,
    room: f32,
    state: &mut PageState,
) -> (Pages, bool) {
    let pages = |size| Pages {
        bar_steps: (view.bar / pattern.settings.step).max(1.0),
        count: pattern.count,
        size,
    };
    let size_id = Id::unique("drum-page-bars");
    let used_id = Id::unique("drum-used-rows");
    let mut choice = ui.data(|d| d.get_temp::<usize>(size_id)).unwrap_or(0);
    let mut used = ui.data(|d| d.get_temp::<bool>(used_id)).unwrap_or(false);
    let playing = view
        .play
        .map(|play| (play / pattern.settings.step).max(0.0) as usize);
    let chosen = ui
        .horizontal(|ui| {
            ui.label("Page");
            ui.selectable_value(&mut choice, 0, "Auto")
                .hint("Show as many bars as fit: 4, 2 or 1");
            for bars in PAGE_BARS {
                let hint = if bars == 1 {
                    "Show 1 bar on a page"
                } else {
                    "Show this number of bars on a page"
                };
                ui.selectable_value(&mut choice, bars, bars.to_string())
                    .hint(hint);
            }
            ui.label("bars");
            ui.separator();
            let fits = |size: &&usize| pages(**size).columns() as f32 * MIN_CELL <= room;
            let auto = PAGE_BARS.iter().rev().find(fits).copied().unwrap_or(1);
            let pages = pages(if choice == 0 { auto } else { choice });
            if ui
                .selectable_label(used, "Used rows")
                .hint(
                    "Show only the pads with steps in this clip and the selected pad. \
                     Click a pad at the left to add its row.",
                )
                .clicked()
            {
                used = !used;
                state.rows = [false; PADS];
            }
            ui.separator();
            if view.follow {
                state.follow(ui, &pages, playing);
            }
            bar_buttons(ui, pattern, &pages, playing, state);
            pages
        })
        .inner;
    ui.data_mut(|d| {
        d.insert_temp(size_id, choice);
        d.insert_temp(used_id, used);
    });
    (chosen, used)
}

/// Show a button for each bar: the bars of the page have a frame, a bar with
/// steps has a mark, and the bar that plays is lighter. A click shows the page of the bar.
fn bar_buttons(
    ui: &mut Ui,
    pattern: &Pattern<'_>,
    pages: &Pages,
    playing: Option<usize>,
    state: &mut PageState,
) {
    let bars = pages.bars();
    let mut marks = vec![false; bars];
    for note in pattern.midi.notes() {
        let bar = pages.bar_of((note.start / pattern.settings.step).max(0.0) as usize);
        if bar < bars && pattern.pitches.contains(&note.pitch) {
            marks[bar] = true;
        }
    }
    let height = ui.spacing().interact_size.y;
    let width = (ui.available_width() / bars as f32).min(BAR_WIDTH);
    let (area, _) = ui.allocate_exact_size(Vec2::new(width * bars as f32, height), Sense::hover());
    let palette = Palette::of_ui(ui);
    // A narrow bar has no room for its number: then each 4th or 16th bar has one.
    let every = [1, 4, 16]
        .into_iter()
        .find(|every| width * *every as f32 >= BAR_NUMBER_WIDTH)
        .unwrap_or(bars);
    for (bar, marked) in marks.into_iter().enumerate() {
        let left = area.left() + bar as f32 * width;
        let rect = Rect::from_min_size(Pos2::new(left, area.top()), Vec2::new(width, height));
        let id = Id::unique(("drum-bar", pattern.track.0, bar));
        let response = ui.interact(rect, id, Sense::click());
        let shown = pages.first(state.bar) == pages.first(bar);
        response.widget_info(|| {
            let label = format!("Bar {}", bar + 1);
            egui::WidgetInfo::selected(egui::Role::Button, true, shown, label)
        });
        let response = response.hint(
            "Show the page with this bar. A bar with steps has a mark. \"Follow\" turns the page \
             while the clip plays.",
        );
        let plays = playing.is_some_and(|step| pages.bar_of(step) == bar);
        let fill = if plays {
            palette.step[2]
        } else {
            palette.step[usize::from(!shown)]
        };
        let inner = rect.shrink2(Vec2::new(1.0_f32.min(width / 8.0), 1.0));
        let painter = ui.painter();
        painter.rect_filled(inner, CornerRadius::same(2), fill);
        if marked {
            let mark = inner.with_min_y(inner.bottom() - 3.0);
            painter.rect_filled(mark, 0.0, STEP_COLOR);
        }
        if shown || response.hovered() {
            let color = if shown {
                palette.selected
            } else {
                palette.text
            };
            painter.rect_stroke(inner, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
        }
        if bar.is_multiple_of(every) {
            painter.text(
                Pos2::new(inner.left() + 4.0, inner.center().y - 1.0),
                Align2::LEFT_CENTER,
                (bar + 1).to_string(),
                super::label_font(ui.style()),
                palette.text,
            );
        }
        if response.clicked() {
            state.bar = bar;
        }
    }
}

/// The width of the place for the marks "M" and "S" after a row name, in points.
fn marks_width() -> f32 {
    2.0 * (MARK_SIZE[0] + 1.0) + COLUMN_GAP
}

/// Give the width of the column with the row names: the longest name fits.
fn names_width(ui: &Ui, names: &[String]) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let widest = names
        .iter()
        .map(|name| {
            let galley = ui
                .painter()
                .layout_no_wrap(name.clone(), font.clone(), Color32::WHITE);
            galley.size().x
        })
        .fold(0.0, f32::max);
    let width = widest + 2.0 * ui.spacing().button_padding.x + 2.0;
    width.ceil().clamp(ROW_NAME_WIDTH[0], ROW_NAME_WIDTH[1])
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

/// Show the page row, the step grid with the row names, the step count handle
/// and the lane of the selected row. `lit` tells the pads that light now.
fn grid(
    ui: &mut Ui,
    view: &StepView,
    pattern: &Pattern<'_>,
    (instrument, lit): (&InstrumentModel, [bool; PADS]),
    velocity: u8,
    selected: &mut usize,
    actions: &mut Vec<Action>,
) {
    let state_id = Id::unique(("drum-page", view.clip));
    let mut state = ui
        .data(|d| d.get_temp::<PageState>(state_id))
        .unwrap_or_default();
    let names: Vec<String> = (0..PADS)
        .map(|pad| format!("{} {}", pad + 1, pad_name(instrument, pad)))
        .collect();
    let names_width = names_width(ui, &names) + marks_width();
    let mutes = PadMutes::of(&instrument.params);
    let fixed = names_width + ROW_LENGTH_WIDTH + 2.0 * COLUMN_GAP + HANDLE_WIDTH;
    let room = ui.available_width() - fixed - ui.spacing().scroll.allocated_width();
    let (pages, only_used) = page_row(ui, view, pattern, room, &mut state);
    let columns = pages.columns();
    let mut cells = CellView {
        pattern,
        page: pages.steps(state.bar),
        names: names_width,
        width: (room / columns as f32).floor().clamp(MIN_CELL, MAX_CELL),
        velocity,
        playing: view
            .play
            .map(|play| (play / pattern.settings.step).floor().max(0.0) as usize),
        mutes,
        silent: mutes.silent(),
        lit,
        paint: None,
    };
    for (shown, pitch) in state.rows.iter_mut().zip(&pattern.pitches) {
        *shown |= pattern.midi.notes().iter().any(|n| n.pitch == *pitch);
    }
    ui.data_mut(|d| d.insert_temp(state_id, state));
    let used = state.rows;
    let area = ui.available_rect_before_wrap();
    let rows_height = (area.height() - LANE_HEIGHT - HEADER_HEIGHT - 12.0).max(ROW_HEIGHT * 2.0);
    egui::ScrollArea::horizontal()
        .id_salt(("drum-grid", pattern.track.0))
        .show(ui, |ui| {
            let header = header_row(ui, names_width);
            let left = header.left() + cells.left();
            step_numbers(ui, header, left, &cells);
            cells.paint = step_paint(ui, &cells, left, actions);
            egui::ScrollArea::vertical()
                .id_salt(("drum-rows", pattern.track.0))
                .max_height(rows_height)
                // Start at the bottom: pad 1 (often the kick) is the lowest row.
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let top = ui.cursor().top();
                    for pad in (0..PADS).rev() {
                        if only_used && !used[pad] && pad != *selected {
                            continue;
                        }
                        let size = Vec2::new(cells.row_width(columns), ROW_HEIGHT);
                        let rect = Rect::from_min_size(ui.cursor().min, size);
                        if ui.is_rect_visible(rect) {
                            step_row(ui, view, &cells, (pad, &names[pad]), selected, actions);
                        } else {
                            ui.allocate_exact_size(size, Sense::hover());
                        }
                    }
                    let bottom = ui.cursor().top() - ui.spacing().item_spacing.y;
                    if cells.page.end == pattern.count {
                        let right = left + cells.page.len() as f32 * cells.width;
                        let grid = Rect::from_x_y_ranges(left..=right, top..=bottom);
                        count_handle(ui, &cells, grid, actions);
                    }
                });
            let pad = *selected;
            step_lane(ui, &cells, pad, &pad_name(instrument, pad), left, actions);
        });
}

/// Show the header of the step grid: "Row" and "Len" over the columns of
/// [`step_row`]. Give the rectangle of the header for [`step_numbers`].
fn header_row(ui: &mut Ui, names: f32) -> Rect {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        ui.add_sized(
            [names - marks_width(), HEADER_HEIGHT],
            egui::Label::new("Row"),
        )
        .hint("Click a row name to play the pad. Right-click for the row menu.");
        ui.allocate_space(Vec2::new(marks_width() - COLUMN_GAP, HEADER_HEIGHT));
        ui.add_sized([ROW_LENGTH_WIDTH, HEADER_HEIGHT], egui::Label::new("Len"))
            .hint("The length of the row in steps. A shorter row repeats.");
        ui.allocate_space(Vec2::new(ui.available_width(), HEADER_HEIGHT));
    })
    .response
    .rect
}

/// Paint the numbers of the steps at each beat in the header, over the step
/// cells from `left`: the numbers stay over their cells.
fn step_numbers(ui: &Ui, header: Rect, left: f32, cells: &CellView<'_>) {
    let text = ui.visuals().text_color();
    for (column, index) in cells.page.clone().enumerate() {
        if !index.is_multiple_of(4) {
            continue;
        }
        ui.painter().text(
            Pos2::new(left + column as f32 * cells.width + 2.0, header.center().y),
            Align2::LEFT_CENTER,
            (index + 1).to_string(),
            super::label_font(ui.style()),
            text,
        );
    }
}

/// Show one row of the step grid: the name of the `pad` with the row menu, the
/// row length and the steps of the page.
fn step_row(
    ui: &mut Ui,
    view: &StepView,
    cells: &CellView<'_>,
    (pad, name): (usize, &str),
    selected: &mut usize,
    actions: &mut Vec<Action>,
) {
    let pattern = cells.pattern;
    let (track, settings, length) = (pattern.track, &pattern.settings, pattern.length);
    let pitch = pattern.pitches[pad];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        let palette = Palette::of_ui(ui);
        let silent = cells.silent[pad];
        let button = if cells.lit[pad] {
            let text = RichText::new(name).color(on_color(LIT_COLOR));
            Button::new(text).fill(LIT_COLOR)
        } else if silent {
            let text = RichText::new(name).color(palette.pad_silent_text);
            Button::new(text).fill(palette.pad_silent)
        } else {
            Button::new(name).selected(pad == *selected)
        };
        let size = [cells.names - marks_width(), ROW_HEIGHT];
        let label = ui.add_sized(size, button.truncate()).hint(format!(
            "{name}. {}Click to play the pad and select the row. Right-click for the row menu.",
            silent_reason(&cells.mutes, pad)
                .map_or_else(String::new, |reason| format!("{reason} "))
        ));
        if (silent || cells.lit[pad]) && pad == *selected {
            let frame = Stroke::new(2.0, ui.visuals().selection.bg_fill);
            ui.painter()
                .rect_stroke(label.rect, 2.0, frame, StrokeKind::Inside);
        }
        let marks = Vec2::new(marks_width() - COLUMN_GAP, ROW_HEIGHT);
        let (marks, marks_response) = ui.allocate_exact_size(marks, Sense::click());
        let corner = Pos2::new(marks.right() + 1.0, marks.center().y - MARK_SIZE[0] / 2.0);
        mute_marks(ui.painter(), corner, MARK_SIZE[0], &cells.mutes, pad);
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
        label
            .union(marks_response)
            .context_menu(|ui| row_menu(ui, cells, pad, actions));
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
        ui.spacing_mut().item_spacing.x = 0.0;
        // The cells read only the notes of their row: a long clip has many notes.
        let notes: Vec<Note> = pattern
            .midi
            .notes()
            .iter()
            .filter(|n| n.pitch == pitch)
            .copied()
            .collect();
        for index in cells.page.clone() {
            let step = settings.read(&notes, pitch, index);
            // A copy in a shorter row changes at the release.
            let step = (cells.paint.filter(|_| index < row))
                .map_or(step, |p| p.step((pad, index), step, cells.velocity));
            let set = step_cell(ui, cells, (pad, index, row), step, actions);
            if let Some(velocity) = set.filter(|_| view.play_steps) {
                // A step click is short: the release follows at once, so a
                // note repeat stops after its first hit (D85).
                actions.push(Action::PreviewPad(track, pad, velocity));
                actions.push(Action::PreviewPad(track, pad, 0));
            }
        }
        // The room for the step count handle.
        ui.add_space(HANDLE_WIDTH);
    });
}

/// Show the right-click menu of the row of a pad: mute, solo, copy, paste,
/// clear, shift, fill, random and Euclid.
fn row_menu(ui: &mut Ui, cells: &CellView<'_>, pad: usize, actions: &mut Vec<Action>) {
    let pattern = cells.pattern;
    let pitch = pattern.pitches[pad];
    mute_items(ui, (pattern.track, pad), &cells.mutes, actions);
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

/// Give the press position and the pointer position of a drag of `response`, also
/// in the frame of the release: egui has no press position there any more.
fn drag_span(ui: &Ui, response: &egui::Response) -> Option<(Pos2, Pos2)> {
    let id = response.id.with("press");
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        ui.data_mut(|d| d.insert_temp(id, origin));
    }
    if !response.dragged() && !response.drag_stopped() {
        return None;
    }
    let from = ui.data(|d| d.get_temp::<Pos2>(id))?;
    Some((from, ui.input(|i| i.pointer.interact_pos())?))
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
    let column = cells.width;
    let dragged = drag_span(ui, &response).map(|(from, to)| {
        let groups = ((to.x - from.x) / (column * 4.0)).round() as isize;
        // A longer clip keeps its steps when the drag does not move.
        let most = MAX_STEPS.max(pattern.count) as isize;
        (pattern.count as isize + groups * 4).clamp(4, most) as usize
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
        // An end before the page shows at the left edge.
        let x = grid.left() + new_count.saturating_sub(cells.page.start) as f32 * column;
        painter.vline(x, grid.y_range(), Stroke::new(2.0, SELECTED_COLOR));
        painter.text(
            Pos2::new(x + 4.0, grid.top()),
            Align2::LEFT_TOP,
            format!("{new_count} steps"),
            egui::FontId::proportional(12.0),
            palette.strong,
        );
        if response.drag_stopped() && new_count != pattern.count {
            actions.push(pattern.resize(new_count, "Step count"));
        }
    }
}

/// Show the menu of the lane under the grid. Give the lane.
fn lane_menu(ui: &mut Ui, rect: Rect) -> StepLane {
    let id = Id::unique("drum-step-lane");
    let mut lane = ui.data(|d| d.get_temp::<StepLane>(id)).unwrap_or_default();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    ComboBox::from_id_salt("drum-lane-menu")
        .width(LANE_MENU_WIDTH)
        .selected_text(lane.name())
        .show_ui(&mut child, |ui| {
            for choice in StepLane::ALL {
                ui.selectable_value(&mut lane, choice, choice.name());
            }
        })
        .response
        .hint(
            "What the lane under the steps sets: the velocity, the pitch, the pan or the decay of \
             each step of the selected row",
        );
    ui.data_mut(|d| d.insert_temp(id, lane));
    lane
}

/// Show the lane of the selected row under the grid with its menu. A drag
/// sets the values on a line from the press to the pointer, so one drag makes
/// a crescendo. A double-click resets one step. `steps_left` is the left edge
/// of the first step of the page.
fn step_lane(
    ui: &mut Ui,
    cells: &CellView<'_>,
    pad: usize,
    name: &str,
    steps_left: f32,
    actions: &mut Vec<Action>,
) {
    let pattern = cells.pattern;
    let pitch = pattern.pitches[pad];
    let left = ui.cursor().left();
    let right = steps_left + cells.page.len() as f32 * cells.width;
    let (row_rect, _) = ui.allocate_exact_size(
        Vec2::new(right - left + HANDLE_WIDTH, LANE_HEIGHT),
        Sense::hover(),
    );
    let lane = Rect::from_x_y_ranges(steps_left..=right, row_rect.y_range());
    let kind = lane_menu(
        ui,
        Rect::from_min_max(row_rect.min, Pos2::new(steps_left, row_rect.bottom())),
    );
    let center =
        |index: usize| steps_left + ((index - cells.page.start) as f32 + 0.5) * cells.width;
    let y_of = |value: i8| lane.bottom() - lane.height() * kind.part_of(value);
    let painter = ui.painter();
    let palette = Palette::of_ui(ui);
    cut_text(
        ui,
        Rect::from_x_y_ranges(
            left + 4.0..=steps_left - COLUMN_GAP,
            lane.top()..=lane.bottom() - 2.0,
        ),
        &format!("{} · {name}", pad + 1),
        (super::label_font(ui.style()), palette.text),
        Align2::LEFT_BOTTOM,
    );
    painter.rect_filled(lane, CornerRadius::same(2), palette.lane);
    let response = ui
        .interact(
            lane,
            Id::unique(("drum-step-lane", pattern.track.0)),
            Sense::click_and_drag(),
        )
        .hint(kind.hint());
    let step_at = |x: f32| {
        let column = ((x - steps_left) / cells.width).max(0.0) as usize;
        cells.page.start + column.min(cells.page.len().saturating_sub(1))
    };
    let value_at = |y: f32| kind.value_at((lane.bottom() - y) / lane.height());
    let pointer = response.interact_pointer_pos();
    // A click sets one step, like a drag that does not move.
    let span = drag_span(ui, &response)
        .or_else(|| pointer.filter(|_| response.clicked()).map(|at| (at, at)));
    // The new values while the drag runs: from the press to the pointer.
    let line = span.map(|(from, to)| {
        let (start, end) = (step_at(from.x), step_at(to.x));
        let (low, high) = (start.min(end), start.max(end));
        (low..=high)
            .map(|index| {
                let x = center(index);
                let part = if (to.x - from.x).abs() < 1.0 {
                    1.0
                } else {
                    ((x - from.x) / (to.x - from.x)).clamp(0.0, 1.0)
                };
                (index, value_at(from.y + (to.y - from.y) * part))
            })
            .collect::<Vec<_>>()
    });
    let base = match kind {
        StepLane::Velocity => lane.bottom(),
        StepLane::Offset(_) => {
            painter.hline(
                lane.x_range(),
                y_of(0),
                palette.stroke(1.0, palette.grid_line),
            );
            y_of(0)
        }
    };
    let row = pattern.settings.row_length(pitch, pattern.count).max(1);
    let notes = pattern.midi.notes();
    // The step whose value shows as text: over the narrow cells, more texts do not fit.
    let named = span.map(|(_, to)| step_at(to.x));
    for index in cells.page.clone() {
        let Some(step) = pattern.settings.read(notes, pitch, index % row) else {
            continue;
        };
        let preview = line
            .as_ref()
            .and_then(|l| l.iter().find(|(i, _)| *i == index % row))
            .map(|(_, v)| *v);
        let value = preview.unwrap_or(kind.get(&step));
        // A step without a change shows a thin bar on the middle line.
        let (top, bottom) = (y_of(value).min(base - 1.0), y_of(value).max(base));
        let half = cells.width / 2.0 - 1.5;
        let bar = Rect::from_x_y_ranges(center(index) - half..=center(index) + half, top..=bottom);
        let alpha = if index >= row { 70 } else { 220 };
        let color = step_color(alpha, cells.silent[pad]);
        painter.rect_filled(bar, CornerRadius::same(1), color);
        let shows = match kind {
            StepLane::Velocity => preview.is_some() && index < row,
            StepLane::Offset(_) => named == Some(index),
        };
        if shows {
            // The text of an offset is on the other side of the middle line, in the lane.
            let (y, align) = match kind {
                StepLane::Velocity => (bar.top() - 1.0, Align2::CENTER_BOTTOM),
                StepLane::Offset(_) if value > 0 => (base + 2.0, Align2::CENTER_TOP),
                StepLane::Offset(_) => (base - 2.0, Align2::CENTER_BOTTOM),
            };
            painter.text(
                Pos2::new(center(index), y),
                align,
                kind.text(value),
                super::label_font(ui.style()),
                palette.strong,
            );
        }
    }
    if response.double_clicked()
        && let Some(at) = pointer
    {
        let value = match kind {
            StepLane::Velocity => cells.velocity.min(127) as i8,
            StepLane::Offset(_) => 0,
        };
        actions.push(pattern.set_lane(pitch, kind, &[(step_at(at.x) % row, value)]));
    } else if (response.drag_stopped() || response.clicked())
        && let Some(line) = line
    {
        // The copies of a shorter row change with their first step.
        let changes: Vec<(usize, i8)> = line.into_iter().filter(|(i, _)| *i < row).collect();
        if !changes.is_empty() {
            actions.push(pattern.set_lane(pitch, kind, &changes));
        }
    }
}

/// Give the color of a step with the opacity `alpha`: the steps of a silent
/// pad are dim.
fn step_color(alpha: u8, silent: bool) -> Color32 {
    let part = if silent { SILENT_STEP } else { 1.0 };
    let [r, g, b, _] = STEP_COLOR.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (f32::from(alpha) * part) as u8)
}

/// Paint a mark at the bottom of a step for each value that its note changes:
/// the pitch at the left, the pan in the middle, the decay at the right.
fn offset_marks(painter: &egui::Painter, cell: Rect, step: &Step, ink: Color32) {
    let width = cell.width() / 3.0;
    for (column, kind) in OffsetKind::ALL.into_iter().enumerate() {
        if step.offsets.get(kind) != 0 {
            let left = cell.left() + column as f32 * width;
            let mark = Rect::from_x_y_ranges(
                left + 0.75..=left + width - 0.75,
                cell.bottom() - 3.5..=cell.bottom() - 1.0,
            );
            painter.rect_filled(mark, 0.0, ink);
        }
    }
}

/// Show the step `index` of the row of `pad`, or an empty cell. `row` is the row
/// length in steps. Give the velocity of a step that a click set, else `None`.
fn step_cell(
    ui: &mut Ui,
    view: &CellView<'_>,
    (pad, index, row): (usize, usize, usize),
    step: Option<Step>,
    actions: &mut Vec<Action>,
) -> Option<u8> {
    let pattern = view.pattern;
    let (settings, length) = (&pattern.settings, pattern.length);
    let (pitch, silent) = (pattern.pitches[pad], view.silent[pad]);
    let notes = pattern.midi.notes();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(view.width, ROW_HEIGHT), Sense::click_and_drag());
    let copy = index >= row;
    let playing = view.playing.is_some_and(|step| step % row.max(1) == index);
    // Alt+drag: the new velocity of the step while the drag runs.
    let drag_id = Id::unique(("drum-step-drag", pattern.track.0, pitch, index));
    let start = ui.data(|d| d.get_temp::<(u8, f32)>(drag_id));
    let dragged_velocity = start.and_then(|(start, y)| {
        let pointer = ui.input(|i| i.pointer.interact_pos())?;
        Some(
            (f32::from(start) - (pointer.y - y))
                .round()
                .clamp(1.0, 127.0) as u8,
        )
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
        painter.rect_filled(inner, CornerRadius::same(2), step_color(alpha, silent));
        // The text on a dim step has the color of the text on the panel.
        let (ink, accent) = if silent {
            (palette.text, palette.selected.gamma_multiply(SILENT_STEP))
        } else {
            (Color32::BLACK, palette.selected)
        };
        if velocity >= 120 {
            painter.rect_stroke(inner, 2.0, palette.stroke(1.5, accent), StrokeKind::Inside);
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
                Align2::CENTER_CENTER,
                marks,
                super::label_font(ui.style()),
                ink,
            );
        }
        offset_marks(painter, inner, &step, ink);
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
        return None;
    }
    let write = |new: Option<Step>, label: &'static str| {
        let notes = settings.write(notes, pitch, index, new, length);
        pattern.set(notes, label)
    };
    let mut set = None;
    // egui also calls a short drag that leaves its cell a click.
    if response.clicked() && view.paint.is_none() {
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
    if response.drag_started_by(PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin().filter(|_| !i.modifiers.any()))
    {
        let paint = StepPaint {
            clip: pattern.clip,
            pad,
            set: step.is_none(),
            origin: origin.x,
            first: index,
            last: index,
            pass: ui.ctx().cumulative_pass_nr(),
        };
        ui.data_mut(|d| d.insert_temp(StepPaint::id(), paint));
        ui.ctx().request_repaint();
        if paint.set {
            set = Some(view.velocity);
        }
    }
    let Some(step) = step else {
        return set;
    };
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin().filter(|_| i.modifiers.alt))
    {
        ui.data_mut(|d| d.insert_temp(drag_id, (step.velocity, origin.y)));
    }
    if response.drag_stopped() && start.is_some() {
        ui.data_mut(|d| d.remove::<(u8, f32)>(drag_id));
        // egui ends a drag at Escape too: then the velocity stays.
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if let Some(velocity) = dragged_velocity.filter(|v| *v != step.velocity && !escape) {
            actions.push(write(Some(Step { velocity, ..step }), "Step velocity"));
        }
    }
    response
        .hint_with(|| {
            let offsets: String = OffsetKind::ALL
                .into_iter()
                .filter(|kind| step.offsets.get(*kind) != 0)
                .map(|kind| {
                    let text = kind.text(step.offsets.get(kind));
                    format!(", {} {text}", kind.name().to_lowercase())
                })
                .collect();
            format!(
                "Velocity {}, chance {} %, ratchet {}{offsets}. Drag: clear \
                 steps, or set steps from an empty step. Shift+click: accent. Alt+drag: velocity. \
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
    set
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
    fn a_step_drag_fills_its_range_and_keeps_the_values_of_set_steps() {
        let mut paint = StepPaint {
            clip: ClipRef::Slot(TrackId(1), 0),
            pad: 2,
            set: true,
            origin: 0.0,
            first: 4,
            last: 4,
            pass: 0,
        };
        paint.reach(9);
        paint.reach(6);
        assert_eq!((paint.first, paint.last), (4, 9));
        let old = Step {
            velocity: 33,
            ..Step::default()
        };
        assert_eq!(paint.step((2, 5), Some(old), 100), Some(old));
        assert_eq!(paint.step((2, 9), None, 100).unwrap().velocity, 100);
        assert_eq!(paint.step((2, 10), None, 100), None);
        assert_eq!(paint.step((3, 5), None, 100), None);
        paint.set = false;
        assert_eq!(paint.step((2, 5), Some(old), 100), None);
        assert_eq!(paint.step((3, 5), Some(old), 100), Some(old));
    }

    #[test]
    fn resolution_names_match_step_lengths() {
        let quarter = f64::from(TICKS_PER_QUARTER);
        assert_eq!(resolution_name(quarter / 4.0), "1/16");
        assert_eq!(resolution_name(quarter / 8.0), "1/32");
        assert_eq!(resolution_name(quarter), "1/4");
        assert_eq!(resolution_name(100.0), "other");
    }

    #[test]
    fn pages_divide_the_steps_at_the_bars() {
        let pages = |bar_steps, count, size| Pages {
            bar_steps,
            count,
            size,
        };
        let long = pages(16.0, 128, 2);
        assert_eq!(long.bars(), 8);
        assert_eq!(long.steps(0), 0..32);
        assert_eq!(
            long.steps(5),
            64..96,
            "bar 6 is on the page of the bars 5 and 6"
        );
        assert_eq!((long.first(5), long.bar_of(95), long.columns()), (4, 5, 32));
        // The last page is shorter, and a lost bar gives the last page.
        let odd = pages(16.0, 40, 2);
        assert_eq!(
            (odd.bars(), odd.steps(2), odd.steps(9)),
            (3, 32..40, 32..40)
        );
        // A short clip has one page with its own steps.
        assert_eq!(
            (pages(16.0, 8, 4).columns(), pages(16.0, 8, 4).bars()),
            (8, 1)
        );
        // 7/8 with steps of 1/4: a bar has 3.5 steps.
        let uneven = pages(3.5, 14, 1);
        let starts: Vec<usize> = (0..=4).map(|bar| uneven.start(bar)).collect();
        assert_eq!(starts, [0, 4, 7, 11, 14]);
        assert!((0..14).all(|s| uneven.steps(uneven.bar_of(s)).contains(&s)));
    }
}
