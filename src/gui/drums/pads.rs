//! The pads of the drum machine: the grid of the pads, their marks, menus and hits.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use sounder_dsp::drums::{PADS, PadMutes, VOICE, VOICE_NAMES, mute_param, pad_param, solo_param};
use sounder_model::{ChainRef, InstrumentModel, TrackId};

use super::{LIT_COLOR, PAD_SIZE, SELECTED_COLOR, open_clip_id, pad_name};
use crate::controller::{ClipRef, Controller, LearnTarget, PadUse, Place};
use crate::gui::actions::{Action, BrowserAction, DialogAction, InstrumentAction, SampleAction};
use crate::gui::info::Hint;
use crate::gui::mixer::cut_text;
use crate::gui::theme::{Palette, on_color};
use crate::gui::track_controls::{MUTE_COLOR, SOLO_COLOR};

/// The size of a pad button next to the step view and in a narrow device panel.
pub(super) const SMALL_PAD_SIZE: Vec2 = Vec2::new(36.0, 36.0);

/// The space between the edge of a pad and its two lines of text, in points.
const PAD_TEXT_MARGIN: Vec2 = Vec2::new(4.0, 3.0);

/// The size of the marks "M" and "S" of a pad, on a large and on a small pad.
pub(super) const MARK_SIZE: [f32; 2] = [12.0, 8.0];

/// The radius of the use mark of a pad and the distance of its center from the
/// bottom right corner, on a large and on a small pad.
const USE_MARK: [(f32, f32); 2] = [(3.0, 7.0), (2.3, 3.8)];

/// The number of pad columns.
pub(super) const PAD_COLUMNS: usize = 4;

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
pub(in crate::gui) fn pad_rect(ctx: &egui::Context, track: TrackId, pad: usize) -> Option<Rect> {
    ctx.data(|data| data.get_temp::<PadRects>(pad_rects_id()))?
        .rects
        .into_iter()
        .find(|(_, t, p)| *t == track && *p == pad)
        .map(|(rect, ..)| rect)
}

/// The velocity of a pad click without a position: the name row of the step view.
pub(super) const CLICK_VELOCITY: u8 = 100;

/// Give the velocity of a press at the height `y` on a pad: 127 at the top, 1 at
/// the bottom. Shift gives 127.
pub(super) fn pad_velocity(rect: Rect, y: f32, shift: bool) -> u8 {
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
pub(super) fn press_or_release<K: PartialEq + Copy>(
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

/// Give the width of the pads of `size` in points.
pub(super) fn pads_width(ui: &Ui, size: Vec2) -> f32 {
    let columns = PAD_COLUMNS as f32;
    columns * size.x + (columns - 1.0) * ui.spacing().item_spacing.x
}

/// The drum machine that a view shows.
#[derive(Clone, Copy)]
pub(super) struct Kit<'a> {
    pub(super) controller: &'a Controller,
    pub(super) track: TrackId,
    pub(super) instrument: &'a InstrumentModel,
}

/// Show the 4 x 4 pads. Pad 1 is at the bottom left.
///
/// `look` is the size of a pad and the pads that light now. A small pad
/// shows its number and the start of its name: the hover text gives the name.
pub(super) fn pads(
    ui: &mut Ui,
    kit: Kit<'_>,
    selected: &mut usize,
    look: (Vec2, &[bool; PADS]),
    actions: &mut Vec<Action>,
) {
    let grid = PadGrid::new(ui, kit, look);
    let held_id = Id::unique(("drum-pad-held", kit.track.0));
    let mut held = ui.data(|d| d.get_temp::<Option<usize>>(held_id)).flatten();
    let mut rects = Vec::with_capacity(PADS);
    for row in (0..PADS / PAD_COLUMNS).rev() {
        ui.horizontal(|ui| {
            for column in 0..PAD_COLUMNS {
                let pad = row * PAD_COLUMNS + column;
                let (rect, response) = ui.allocate_exact_size(grid.size, Sense::click());
                rects.push((rect, kit.track, pad));
                let hover = grid.paint(ui, rect, pad, (pad == *selected, held == Some(pad)));
                if let Some(velocity) = grid.hit(ui, (rect, &response), pad, &mut held) {
                    if velocity > 0 {
                        *selected = pad;
                    }
                    actions.push(SampleAction::PreviewPad(kit.track, pad, velocity).into());
                }
                grid.take_drops(ui, &response, pad, actions);
                response
                    .hint(hover)
                    .context_menu(|ui| grid.menu(ui, pad, actions));
            }
        });
    }
    ui.data_mut(|d| d.insert_temp(held_id, held));
    keep_rects(ui, rects);
}

/// Keep the places of the pads of this pass for [`pad_at`].
fn keep_rects(ui: &Ui, rects: Vec<(Rect, TrackId, usize)>) {
    // Read the pass number outside the lock of the memory: the context lock is not reentrant.
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| {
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

/// The pads of one view and what all of them need.
struct PadGrid<'a> {
    kit: Kit<'a>,
    /// The size of a pad.
    size: Vec2,
    /// The pads that light now.
    lit: &'a [bool; PADS],
    /// The MIDI note of each pad.
    notes: [u8; PADS],
    mutes: PadMutes,
    /// The pads whose notes are silent.
    silent: [bool; PADS],
    /// The clips that use each pad.
    uses: [PadUse; PADS],
    palette: Palette,
    /// The copied pad.
    clipboard: Option<(TrackId, usize)>,
}

impl<'a> PadGrid<'a> {
    /// Read the state of all pads.
    fn new(ui: &Ui, kit: Kit<'a>, (size, lit): (Vec2, &'a [bool; PADS])) -> Self {
        let mutes = PadMutes::of(&kit.instrument.params);
        Self {
            kit,
            size,
            lit,
            notes: kit.controller.pad_notes(kit.track).unwrap_or([0; PADS]),
            mutes,
            silent: mutes.silent(),
            uses: pad_uses(ui, kit.controller, kit.track),
            palette: Palette::of_ui(ui),
            clipboard: ui.data(|d| d.get_temp(clipboard_id())),
        }
    }

    /// Paint a pad with its texts and marks. Give its hover text.
    fn paint(&self, ui: &Ui, rect: Rect, pad: usize, (selected, held): (bool, bool)) -> String {
        let (palette, silent) = (&self.palette, self.silent[pad]);
        let small = self.size.x < PAD_SIZE.x;
        let fill = if self.lit[pad] || held {
            LIT_COLOR
        } else if silent {
            palette.pad_silent
        } else if selected {
            SELECTED_COLOR
        } else {
            palette.pad
        };
        ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
        if silent && selected {
            // The fill tells the silence, the frame the selection.
            let frame = Stroke::new(2.0, SELECTED_COLOR);
            ui.painter()
                .rect_stroke(rect, 4.0, frame, StrokeKind::Inside);
        }
        let name = pad_name(self.kit.instrument, pad);
        let note = sounder_dsp::param::note_name(self.notes[pad]);
        let ink = if fill == palette.pad {
            palette.pad_text
        } else if fill == palette.pad_silent {
            palette.pad_silent_text
        } else {
            on_color(fill)
        };
        pad_text(ui, rect, small, (pad, &note, &name), &self.mutes, ink);
        let mark = MARK_SIZE[usize::from(small)];
        // On a small pad the two marks have just the room after the number "16".
        let corner = rect.right_top() + Vec2::new(-1.0, 2.0);
        mute_marks(ui.painter(), corner, mark, &self.mutes, pad);
        use_mark(ui.painter(), rect, small, self.uses[pad], ink);
        self.hover_text(pad, &note, &name)
    }

    /// Give the hover text of a pad.
    fn hover_text(&self, pad: usize, note: &str, name: &str) -> String {
        let used = use_text(self.uses[pad]);
        let state = match silent_reason(&self.mutes, pad) {
            Some(reason) => format!(" {reason} A click still plays it."),
            None => String::new(),
        };
        format!(
            "Pad {} · {note}: {name}.{state}{used} Click to play and select: the height of the click \
             gives the velocity, Shift gives 127. Drop a sample, an effect or a device here. \
             Right-click for the menu.",
            pad + 1
        )
    }

    /// Give the velocity of a press on a pad, 0 for its release, else `None`.
    fn hit(
        &self,
        ui: &Ui,
        (rect, response): (Rect, &egui::Response),
        pad: usize,
        held: &mut Option<usize>,
    ) -> Option<u8> {
        if !press_or_release(ui, response, pad, held)? {
            return Some(0);
        }
        let (y, shift) = ui.input(|i| {
            let y = i.pointer.press_origin().map_or(rect.center().y, |p| p.y);
            (y, i.modifiers.shift)
        });
        Some(pad_velocity(rect, y, shift))
    }

    /// Take a browser item or a device that the pointer drops on a pad.
    fn take_drops(
        &self,
        ui: &Ui,
        response: &egui::Response,
        pad: usize,
        actions: &mut Vec<Action>,
    ) {
        let (controller, track) = (self.kit.controller, self.kit.track);
        let place = Place::Pad(track, pad);
        crate::gui::dnd::item_target(ui, response, controller, place, actions);
        let chain = ChainRef::Pad(track, pad);
        crate::gui::dnd::device_target(ui, response, controller, chain, None, actions);
    }

    /// Show the right-click menu of a pad.
    fn menu(&self, ui: &mut Ui, pad: usize, actions: &mut Vec<Action>) {
        let track = self.kit.track;
        mute_items(ui, (track, pad), &self.mutes, actions);
        self.sample_items(ui, pad, actions);
        ui.separator();
        if ui.button("Copy pad").clicked() {
            ui.data_mut(|d| d.insert_temp(clipboard_id(), (track, pad)));
            ui.close();
        }
        if let Some(from) = self.clipboard
            && ui.button("Paste pad").clicked()
        {
            actions.push(SampleAction::CopyPad(from, (track, pad)).into());
            ui.close();
        }
        ui.separator();
        ui.menu_button("Voice", |ui| self.voice_items(ui, pad, actions));
        ui.menu_button("Map mute and solo", |ui| {
            for (param, text) in [
                (mute_param(pad), "MIDI learn: mute"),
                (solo_param(pad), "MIDI learn: solo"),
            ] {
                let target = LearnTarget::Instrument(track, param);
                crate::gui::session::learn_items(ui, self.kit.controller, target, text, actions);
            }
        });
    }

    /// Show the menu items for the sample of a pad.
    fn sample_items(&self, ui: &mut Ui, pad: usize, actions: &mut Vec<Action>) {
        let track = self.kit.track;
        if ui.button("Load sample…").clicked() {
            actions.push(DialogAction::Sample(track, pad).into());
            ui.close();
        }
        if self.kit.instrument.sample(pad).is_some() && ui.button("Clear sample").clicked() {
            actions.push(SampleAction::Clear(track, pad).into());
            ui.close();
        }
        if ui
            .button("Hot-swap sample")
            .hint(crate::gui::browser::SAMPLE_SWAP_HINT)
            .clicked()
        {
            let name = self.kit.controller.chain_name(ChainRef::Pad(track, pad));
            actions.push(BrowserAction::HotSwap(Place::Pad(track, pad), name).into());
            ui.close();
        }
    }

    /// Show the voices of a pad.
    fn voice_items(&self, ui: &mut Ui, pad: usize, actions: &mut Vec<Action>) {
        let param = pad_param(pad, VOICE);
        let current = self.kit.instrument.params.get(param).copied();
        for (index, name) in VOICE_NAMES.iter().enumerate() {
            let value = index as f32;
            if ui.selectable_label(current == Some(value), *name).clicked() {
                actions.push(InstrumentAction::Param(self.kit.track, param, value).into());
                ui.close();
            }
        }
    }
}

/// The place of the copied pad in the egui memory.
fn clipboard_id() -> Id {
    Id::unique("drum-pad-clipboard")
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
    let mut font = crate::gui::label_font(ui.style());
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
pub(super) fn mute_marks(
    painter: &egui::Painter,
    corner: Pos2,
    size: f32,
    mutes: &PadMutes,
    pad: usize,
) {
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
pub(super) fn silent_reason(mutes: &PadMutes, pad: usize) -> Option<&'static str> {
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
pub(super) fn mute_items(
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
        actions.push(SampleAction::PadMute(track, pad, mute).into());
        ui.close();
    }
    if ui
        .checkbox(&mut solo, "Solo")
        .hint("Only the pads with a solo play, also in exports")
        .changed()
    {
        actions.push(SampleAction::PadSolo(track, pad, solo).into());
        ui.close();
    }
    if mutes.any() && ui.button("Clear all mutes and solos").clicked() {
        actions.push(SampleAction::ClearPadMutes(track).into());
        ui.close();
    }
    ui.separator();
}
