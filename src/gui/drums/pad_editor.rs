//! The editor of the selected drum pad: the pictures of its sound (waveform
//! and spectrogram), its controls in groups and its effects.
//!
//! The pictures show the real render of the pad (see
//! [`Controller::pad_picture`]). A worker thread makes them: the last
//! picture stays until the new one is ready. The handles on the pictures are
//! in [`super::pad_handles`].

use eframe::egui::{
    self, Align2, Button, Color32, ColorImage, Id, Mesh, Pos2, Rect, RichText, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_dsp::drums::{
    self, ATTACK, CUTOFF, DECAY, END, FILTER, MODE, OUTPUT, PAD_PARAMS, PITCH_AMOUNT, PITCH_TIME,
    PadMutes, RELEASE, RESONANCE, REVERSE, SEND, SEND_TO, START, SUSTAIN, TONE, TUNE,
    VELOCITY_FILTER, VOICE, Voice, mute_param, pad_param, solo_param,
};
use sounder_dsp::spectrogram::{Spectrogram, place_of};
use sounder_engine::TrackId;
use sounder_model::{ChainRef, InstrumentModel};
use sounder_ui::knob::{KNOB_CELL, KnobStyle};

use super::super::actions::{Action, DialogAction, InstrumentAction, SampleAction};
use super::super::params::{self, Knobs, ParamTarget, Section};
use super::super::theme::Palette;
use super::super::track_controls::{MUTE_COLOR, SOLO_COLOR, learn_menu};
use super::super::{browser, dnd, label_font, label_mono, layouts, racks};
use super::pad_handles::{self, Handles, STRIP_MARGIN};
use crate::controller::{Controller, LearnTarget, Place};
use crate::gui::info::Hint;
use crate::pad_picture::PadPicture;
use crate::settings::Theme;

/// The scale of the knob cells: eight knobs fit next to the pictures.
const KNOB_SCALE: f32 = 0.9;

/// The knobs, the groups and the width in points of a row of controls.
///
/// A wide row has Level, Sound, Drive and Pitch envelope, a narrow one has the first
/// three. So the main controls take two rows or three rows.
const WIDE_ROW: f32 = row_width(8.0, 4.0);
const NARROW_ROW: f32 = row_width(6.0, 3.0);

/// The space between two knobs of a group in points.
const CELL_GAP: f32 = 4.0;

/// The space between two groups and between the columns in points.
const GROUP_GAP: f32 = 12.0;

/// The size of the envelope graph in points.
const ENVELOPE_SIZE: Vec2 = Vec2::new(228.0, KNOB_CELL.y * KNOB_SCALE);

/// The smallest and the largest width of the pictures in points.
const PICTURE_WIDTH: [f32; 2] = [200.0, 640.0];

/// The smallest and the largest height of the pictures in points.
const PICTURE_HEIGHT: [f32; 2] = [140.0, 420.0];

/// The height of the pictures above the controls in a narrow view.
const LOW_PICTURE: f32 = 150.0;

/// The height of the header and of the effects row in points.
const EDITOR_ROWS: f32 = 56.0;

/// The width of the pad name in the header in points, in a wide and in a narrow view.
const NAME_WIDTH: [f32; 2] = [124.0, 80.0];

/// The size of the "M" and "S" buttons in points.
const SWITCH_SIZE: Vec2 = Vec2::new(22.0, 0.0);

/// The width of the frequency numbers at the left of the pictures in points.
const AXIS_WIDTH: f32 = 24.0;

/// The height of the strip with the whole sample in points.
const STRIP_HEIGHT: f32 = 22.0;

/// The part of the height below the strip that the waveform takes.
const WAVE_PART: f32 = 0.4;

/// The frequencies with a line and a number.
const MARKS: [(f64, &str); 3] = [(100.0, "100"), (1_000.0, "1k"), (10_000.0, "10k")];

/// The level of the brightest color in dB and the range of the colors below it.
const TOP_DB: f32 = -18.0;
const RANGE_DB: f32 = 66.0;

/// The velocity of the play button: the velocity of the picture.
const VELOCITY: u8 = 100;

/// The steps between the numbers of the time axis in seconds.
const TIME_STEPS: [f64; 9] = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0];

/// The most steps of the time axis.
const MAX_TIME_STEPS: f64 = 5.0;

/// Give the width in points of a row with `knobs` knobs in `groups` groups.
const fn row_width(knobs: f32, groups: f32) -> f32 {
    let gaps = (knobs - groups) * CELL_GAP + (groups - 1.0) * GROUP_GAP;
    // The part of a point is for rounding errors.
    knobs * KNOB_CELL.x * KNOB_SCALE + gaps + 0.5
}

/// Give the smallest width of the editor with the pictures next to wide rows of controls.
pub(super) fn wide_width() -> f32 {
    PICTURE_WIDTH[0] + GROUP_GAP + WIDE_ROW
}

/// Give the width of the pictures next to the controls in a room of `width`
/// points, or `None` if the pictures must be above the controls.
fn picture_width(width: f32) -> Option<f32> {
    let free = |row: f32| width - GROUP_GAP - row;
    let free = [WIDE_ROW, NARROW_ROW]
        .map(free)
        .into_iter()
        .find(|free| *free >= PICTURE_WIDTH[0])?;
    Some(free.min(PICTURE_WIDTH[1]).floor())
}

/// The pad that the editor shows.
struct Editor<'a> {
    controller: &'a Controller,
    track: TrackId,
    pad: usize,
    instrument: &'a InstrumentModel,
    /// The pad parameters without the pad number in the names.
    infos: &'a [ParamInfo],
    /// The values of the pad parameters, then the volume of the drum machine.
    values: Vec<f32>,
}

/// Tell why pad parameter `param` does nothing with the pad values `values`,
/// or give `None` if it changes the sound.
pub(super) fn no_effect(values: &[f32], param: usize) -> Option<&'static str> {
    let voice = Voice::from_value(values[VOICE]);
    let sample = voice == Voice::Sample;
    match param {
        TONE if sample => {
            Some("Tone does nothing now: it changes only the synthesized voices, not a sample.")
        }
        TONE if matches!(voice, Voice::Rim | Voice::Noise) => {
            Some("Tone does nothing now: this voice has no tone.")
        }
        TUNE | PITCH_AMOUNT | PITCH_TIME if voice == Voice::Noise => {
            Some("This does nothing now: the voice \"Noise\" has no pitch.")
        }
        PITCH_TIME if values[PITCH_AMOUNT] == 0.0 => {
            Some("This does nothing now: the amount of the pitch envelope is 0. Turn Amount first.")
        }
        START | END | REVERSE if !sample => Some(
            "This does nothing now: only a sample has a start, an end and a direction. Select the \
             voice \"Sample\" first.",
        ),
        // The pitch and the drum part of the snare and the rim follow the decay.
        DECAY if values[SUSTAIN] >= 1.0 && !matches!(voice, Voice::Snare | Voice::Rim) => Some(
            "Decay does nothing now: at Sustain 100 % the level does not fall. Turn down \
             Sustain first.",
        ),
        CUTOFF | RESONANCE | VELOCITY_FILTER if values[FILTER] < 0.5 => {
            Some("This does nothing now: the filter is off. Select a filter type first.")
        }
        SEND_TO if values[SEND] <= 0.0 => {
            Some("This does nothing now: the send is 0 %. Turn up Send first.")
        }
        RELEASE if values[MODE] < 0.5 && sample => Some(
            "Release does nothing now: a one-shot sample plays to its end. Set Mode to \"Gate\" \
             to end the sound with the note.",
        ),
        RELEASE if values[MODE] < 0.5 && values[SUSTAIN] <= 0.0 => Some(
            "Release does nothing now: at Sustain 0 % the sound is silent after the decay. \
             Turn up Sustain first.",
        ),
        _ => None,
    }
}

/// Give the label of a pad parameter in its group, if it is not its name.
fn short_label(param: usize, name: &'static str) -> &'static str {
    match param {
        drums::VELOCITY_LEVEL => "Velocity",
        VELOCITY_FILTER => "To filter",
        PITCH_AMOUNT => "Amount",
        PITCH_TIME => "Time",
        _ => name,
    }
}

/// Show the editor of pad `pad` of the drum machine of a track.
///
/// `room` is the size of the visible area for the editor. With enough width,
/// the pictures are at the left of the controls, else above them.
pub(super) fn show(
    ui: &mut Ui,
    controller: &Controller,
    (track, pad): (TrackId, usize),
    instrument: &InstrumentModel,
    room: Vec2,
    actions: &mut Vec<Action>,
) {
    let infos = drums::params();
    let index_of = |local: usize| {
        if local < PAD_PARAMS {
            pad_param(pad, local)
        } else {
            drums::VOLUME
        }
    };
    // The pad parameters without the pad number (the header shows the pad), then the volume.
    let pad_infos: Vec<ParamInfo> = (0..=PAD_PARAMS)
        .map(|local| {
            let info = infos[index_of(local)];
            let name = info.name.splitn(3, ' ').nth(2).unwrap_or(info.name);
            ParamInfo { name, ..info }
        })
        .collect();
    let values: Vec<f32> = (0..=PAD_PARAMS)
        .map(|local| {
            let index = index_of(local);
            let value = instrument.params.get(index).copied();
            value.unwrap_or(infos[index].default)
        })
        .collect();
    let target = ParamTarget {
        learn: |local| Some(LearnTarget::Instrument(track, index_of(local))),
        action: |local, value| {
            Action::Instrument(InstrumentAction::Param(track, index_of(local), value))
        },
        favorites_of: None,
        favorites: Vec::new(),
        mapping: None,
    };
    let reasons = |local: usize| no_effect(&values, local);
    let id = Id::unique(("drum-pad", track.0, pad));
    let knobs = Knobs::new(controller, id, &pad_infos, &values, &target)
        .styled(KnobStyle::Ring, KNOB_SCALE)
        .with_reasons(&reasons);
    let sections = params::sections(&pad_infos, Some(layouts::PAD));
    let editor = Editor {
        controller,
        track,
        pad,
        instrument,
        infos: &pad_infos,
        values: values.clone(),
    };
    let beside = picture_width(room.x);
    ui.horizontal(|ui| {
        let name_width = NAME_WIDTH[usize::from(beside.is_none())];
        editor.header(ui, name_width, actions, |ui, actions| {
            knobs.bare().control(ui, VOICE, "", actions);
        });
    });
    // The first section, the voice, is in the header. The last group before
    // the routing is the shape of the envelope: it has no knobs.
    let mut groups = sections;
    groups.remove(0);
    let shape = Section {
        name: "Shape",
        params: Vec::new(),
    };
    groups.insert(groups.len().saturating_sub(1), shape);
    let mut jump = None;
    if let Some(width) = beside {
        let height = (room.y - EDITOR_ROWS).clamp(PICTURE_HEIGHT[0], PICTURE_HEIGHT[1]);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GROUP_GAP;
            ui.vertical(|ui| {
                ui.set_width(width);
                editor.pictures(ui, vec2(width, height), actions);
                jump = editor.effects_row(ui, actions);
            });
            ui.vertical(|ui| {
                show_groups(ui, &knobs, &groups, room.x - width - GROUP_GAP, actions);
            });
        });
    } else {
        let width = room.x.max(PICTURE_WIDTH[0]);
        ui.vertical(|ui| {
            ui.set_width(width);
            editor.pictures(ui, vec2(width, LOW_PICTURE), actions);
            jump = editor.effects_row(ui, actions);
        });
        show_groups(ui, &knobs, &groups, width, actions);
    }
    let chain = instrument.pad_chain(pad);
    if !chain.is_empty() {
        ui.add_space(4.0);
        let boxes = ui
            .horizontal_top(|ui| {
                let owner = ChainRef::Pad(track, pad);
                racks::chain_boxes(ui, controller, owner, chain, false, actions)
            })
            .inner;
        if let Some(rect) = jump.and_then(|index: usize| boxes.get(index)) {
            ui.scroll_to_rect(*rect, None);
        }
    }
}

/// Show the groups of controls in rows of at most `width` points. A group
/// that is wider than a row gets more knob rows.
fn show_groups<L, A>(
    ui: &mut Ui,
    knobs: &Knobs<'_, L, A>,
    groups: &[Section],
    width: f32,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let lines: Vec<Vec<&[usize]>> = groups
        .iter()
        .map(|group| knob_lines(&group.params, width, |index| knobs.size(ui, index).x))
        .collect();
    let widths: Vec<f32> = lines
        .iter()
        .map(|lines| match lines.first() {
            Some(line) => line_width(line, |index| knobs.size(ui, index).x),
            None => ENVELOPE_SIZE.x,
        })
        .collect();
    let mut next = 0;
    while next < groups.len() {
        let start = next;
        let mut used = widths[start];
        next += 1;
        while next < groups.len() && used + GROUP_GAP + widths[next] <= width {
            used += GROUP_GAP + widths[next];
            next += 1;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GROUP_GAP;
            for index in start..next {
                show_group(ui, knobs, &groups[index], &lines[index], actions);
            }
        });
    }
}

/// Divide the controls `params` into lines of at most `width` points.
fn knob_lines(params: &[usize], width: f32, size: impl Fn(usize) -> f32) -> Vec<&[usize]> {
    let mut lines = Vec::new();
    let mut rest = params;
    while !rest.is_empty() {
        let count = (1..=rest.len())
            .rev()
            .find(|&count| line_width(&rest[..count], &size) <= width)
            .unwrap_or(1);
        let (line, next) = rest.split_at(count);
        lines.push(line);
        rest = next;
    }
    lines
}

/// Give the width of a line of controls in points.
fn line_width(line: &[usize], size: impl Fn(usize) -> f32) -> f32 {
    let gaps = line.len().saturating_sub(1) as f32 * CELL_GAP;
    line.iter().map(|&index| size(index)).sum::<f32>() + gaps
}

/// Show one group: its name and its lines of controls. A group without
/// controls shows the shape of the envelope.
fn show_group<L, A>(
    ui: &mut Ui,
    knobs: &Knobs<'_, L, A>,
    group: &Section,
    lines: &[&[usize]],
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let infos = drums::params();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(group.name).small().strong());
        for line in lines {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = CELL_GAP;
                for &param in *line {
                    // The names of pad 1 without "Pad 1 ".
                    if param < PAD_PARAMS {
                        let name = infos[pad_param(0, param)].name;
                        let name = name.splitn(3, ' ').nth(2).unwrap_or(name);
                        knobs.control_labeled(ui, param, short_label(param, name), actions);
                    } else {
                        knobs.control(ui, param, "", actions);
                    }
                }
            });
        }
        if lines.is_empty() {
            let stages = [ATTACK, DECAY, SUSTAIN, RELEASE];
            knobs.envelope(ui, ENVELOPE_SIZE, stages, actions);
        }
    });
}

/// The places of the two pictures and of the strip with the whole sample. The
/// two pictures have the same time axis.
#[derive(Debug, Clone, Copy)]
pub(super) struct Plot {
    /// The whole sample, without the room for the handles at its sides.
    pub strip: Option<Rect>,
    pub wave: Rect,
    pub spectrogram: Rect,
    /// The length of the time axis in seconds.
    pub seconds: f64,
}

impl Plot {
    /// Divide `rect`: the numbers of the axes at the left and at the bottom,
    /// and the strip at the top if `strip` is `true`.
    pub fn new(rect: Rect, text_height: f32, strip: bool) -> Self {
        let mut area = Rect::from_min_max(
            rect.min + vec2(AXIS_WIDTH, 0.0),
            rect.max - vec2(0.0, text_height),
        );
        let strip = strip.then(|| {
            let strip = area.with_max_y(area.top() + STRIP_HEIGHT);
            area.min.y = strip.bottom() + 3.0;
            strip.shrink2(vec2(STRIP_MARGIN, 0.0))
        });
        let split = (area.top() + area.height() * WAVE_PART).round();
        Self {
            strip,
            wave: area.with_max_y(split - 1.0),
            spectrogram: area.with_min_y(split + 1.0),
            seconds: 1.0,
        }
    }

    /// Give the x of a time in seconds.
    pub fn x(&self, time: f64) -> f32 {
        self.wave.left() + (time / self.seconds) as f32 * self.wave.width()
    }

    /// Give the time in seconds at `x`.
    pub fn time(&self, x: f32) -> f64 {
        f64::from((x - self.wave.left()) / self.wave.width()) * self.seconds
    }

    /// Give the part of `rect` that a picture of `seconds` takes. It can be
    /// wider than `rect` while a drag keeps the time axis.
    fn part(&self, rect: Rect, seconds: f64) -> Rect {
        rect.with_max_x(self.x(seconds))
    }
}

impl Editor<'_> {
    /// Tell if the pad has the voice "Sample" and no sample.
    fn needs_sample(&self) -> bool {
        Voice::from_value(self.values[VOICE]) == Voice::Sample
            && self.instrument.sample(self.pad).is_none()
    }

    /// Tell if the picture has the button "Load sample…" and not the header.
    fn button_in_picture(&self) -> bool {
        self.needs_sample() || (self.controller.pad_sample_problem(self.track, self.pad)).is_some()
    }

    fn load_sample_button(&self) -> Button<'static> {
        Button::new("Load sample…")
    }

    /// Show the header: the play button, the name, the hot-swap, the voice, mute, solo and
    /// "Load sample…". `voice` shows the menu of the voice.
    fn header(
        &self,
        ui: &mut Ui,
        name_width: f32,
        actions: &mut Vec<Action>,
        voice: impl FnOnce(&mut Ui, &mut Vec<Action>),
    ) {
        let (track, pad) = (self.track, self.pad);
        let held_id = Id::unique(("drum-pad-editor-held", track.0));
        let mut held = ui.data(|d| d.get_temp::<Option<usize>>(held_id)).flatten();
        let play = ui.button("▶").hint(
            "Play the pad with the velocity 100, as in the picture. A pad in the mode \"Gate\" \
             plays while you hold the button.",
        );
        // The release belongs to the pad of the press.
        let key = held.unwrap_or(pad);
        match super::pads::press_or_release(ui, &play, key, &mut held) {
            Some(true) => actions.push(SampleAction::PreviewPad(track, key, VELOCITY).into()),
            Some(false) => actions.push(SampleAction::PreviewPad(track, key, 0).into()),
            None => {}
        }
        ui.data_mut(|d| d.insert_temp(held_id, held));

        let name = super::pad_name(self.instrument, pad);
        let (rect, _) = ui.allocate_exact_size(
            vec2(name_width, ui.spacing().interact_size.y),
            Sense::hover(),
        );
        let text = RichText::new(format!("Pad {} · {name}", pad + 1)).strong();
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        // A child, so a long or a short name does not move the controls.
        ui.new_child(UiBuilder::new().max_rect(rect).layout(layout))
            .add(egui::Label::new(text).truncate());
        let place = Place::Pad(track, pad);
        let target = self.controller.chain_name(ChainRef::Pad(track, pad));
        browser::hot_swap_button(ui, place, &target, true, actions);
        voice(ui, actions);

        let mutes = PadMutes::of(&self.instrument.params);
        let (muted, soloed) = (mutes.muted[pad], mutes.soloed[pad]);
        let switch = |text, on: bool, color| {
            let text = RichText::new(text);
            let button = if on {
                Button::new(text.color(Color32::BLACK)).fill(color)
            } else {
                Button::new(text)
            };
            button.selected(on).min_size(SWITCH_SIZE)
        };
        let mute = ui
            .add(switch("M", muted, MUTE_COLOR))
            .hint("Mute: the notes of this pad are silent, also in exports. The picture stays");
        let target = LearnTarget::Instrument(track, mute_param(pad));
        learn_menu(&mute, self.controller, target, actions);
        if mute.clicked() {
            actions.push(SampleAction::PadMute(track, pad, !muted).into());
        }
        let solo = ui
            .add(switch("S", soloed, SOLO_COLOR))
            .hint("Solo: only the pads with a solo play, also in exports. The picture stays");
        let target = LearnTarget::Instrument(track, solo_param(pad));
        learn_menu(&solo, self.controller, target, actions);
        if solo.clicked() {
            actions.push(SampleAction::PadSolo(track, pad, !soloed).into());
        }
        // Without a picture the button is in its place.
        if !self.button_in_picture()
            && ui
                .add(self.load_sample_button())
                .hint("Load an audio file into this pad. The pad then plays it")
                .clicked()
        {
            actions.push(DialogAction::Sample(track, pad).into());
        }
    }

    /// Show the waveform and the spectrogram of the pad, with the line of
    /// the play position.
    fn pictures(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (track, pad) = (self.track, self.pad);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        dnd::item_target(
            ui,
            &response,
            self.controller,
            Place::Pad(track, pad),
            actions,
        );
        let palette = Palette::of_ui(ui);
        let font = label_font(ui.style());
        let has_picture = !self.button_in_picture();
        let strip = has_picture && pad_handles::has_strip(&self.values);
        let mut plot = Plot::new(rect, font.size + 4.0, strip);
        let painter = ui.painter_at(rect);
        painter.rect_filled(plot.wave, 0.0, palette.lane);
        painter.rect_filled(plot.spectrogram, 0.0, palette.heat[0]);
        if self.needs_sample() {
            let text = format!("Pad {} has no sample.", pad + 1);
            self.no_sample(ui, rect.with_min_x(plot.wave.left()), &text, actions);
            return;
        }
        if let Some(problem) = self.controller.pad_sample_problem(track, pad) {
            self.no_sample(ui, rect.with_min_x(plot.wave.left()), problem, actions);
            return;
        }
        let mut shaping = None;
        if let Some((key, picture)) = self.controller.pad_picture(track, pad) {
            let texture = spectrogram_texture(ui, track, (key, palette.theme), || {
                spectrogram_image(&picture.spectrogram, &palette.heat)
            });
            let handles = Handles {
                id: Id::unique(("drum-pad-handles", track.0)),
                controller: self.controller,
                track,
                pad,
                infos: self.infos,
                values: &self.values,
            };
            plot.seconds = handles.seconds(ui, picture.seconds);
            painter.with_clip_rect(plot.spectrogram).image(
                texture.id(),
                plot.part(plot.spectrogram, picture.seconds),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            let zoom = wave_zoom(picture.peak);
            paint_columns(
                &painter.with_clip_rect(plot.wave),
                plot.part(plot.wave, picture.seconds),
                &picture.wave,
                (zoom, false),
                palette.note,
            );
            self.time_axis(ui, &painter, &plot);
            handles.strip(&painter, &plot, &picture.sample, &palette);
            self.facts(ui, &painter, &plot, &picture, handles.attack_left(&plot));
            self.play_line(ui, &painter, &plot, &picture);
            shaping = Some((handles, picture.length));
        }
        let line = Stroke::new(palette.line_width, palette.text.gamma_multiply(0.3));
        for (hz, text) in MARKS {
            let up = place_of(hz) as f32;
            let y = egui::lerp(plot.spectrogram.bottom()..=plot.spectrogram.top(), up);
            painter.hline(plot.spectrogram.x_range(), y, line);
            let at = Pos2::new(plot.wave.left() - 3.0, y);
            painter.text(at, Align2::RIGHT_CENTER, text, font.clone(), palette.text);
        }
        response.hint(
            "The sound of one hit with the velocity 100: the waveform and the spectrogram (time \
             to the right, frequency up, bright is loud). It has the settings of the pad, its \
             effects and the volume of the kit. Drag the handles to shape it. Drop a sample here \
             to load it.",
        );
        // The handles are over the lines and take the pointer before the pictures.
        if let Some((handles, length)) = shaping {
            handles.show(ui, &painter, &plot, length, actions);
        }
    }

    /// Tell why the pad has no picture, with the button that loads a sample.
    fn no_sample(&self, ui: &mut Ui, rect: Rect, text: &str, actions: &mut Vec<Action>) {
        let layout = egui::Layout::top_down(egui::Align::Center);
        // A child, so the text does not move the controls below the picture.
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
        ui.add_space((rect.height() / 2.0 - 40.0).max(0.0));
        ui.label(text);
        ui.label("Drop a sample here.");
        if ui
            .add(self.load_sample_button())
            .hint("Load an audio file into this pad")
            .clicked()
        {
            actions.push(DialogAction::Sample(self.track, self.pad).into());
        }
    }

    /// Paint the numbers of the time axis.
    fn time_axis(&self, ui: &Ui, painter: &egui::Painter, plot: &Plot) {
        let palette = Palette::of_ui(ui);
        let line = Stroke::new(palette.line_width, palette.text.gamma_multiply(0.2));
        for (time, text) in time_marks(plot.seconds) {
            let x = plot.x(time);
            let at = Pos2::new(x, plot.spectrogram.bottom() + 2.0);
            let align = if time <= 0.0 {
                Align2::LEFT_TOP
            } else if x > plot.wave.right() - 12.0 {
                Align2::RIGHT_TOP
            } else {
                painter.vline(x, plot.wave.y_range(), line);
                painter.vline(x, plot.spectrogram.y_range(), line);
                Align2::CENTER_TOP
            };
            painter.text(at, align, text, label_font(ui.style()), palette.text);
        }
    }

    /// Paint the length and the peak level, the zoom of a quiet waveform and
    /// the plugins that the picture does not have. The texts at the top right
    /// go to the left of the attack handle at `attack` if it is there.
    fn facts(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        plot: &Plot,
        picture: &PadPicture,
        attack: f32,
    ) {
        let palette = Palette::of_ui(ui);
        let mono = label_mono(ui.style());
        let tag = |at: Pos2, align: Align2, text: String, font, color| {
            let galley = painter.layout_no_wrap(text, font, color);
            let mut place = align.anchor_size(at, galley.size());
            if align == Align2::RIGHT_TOP && attack < place.right() && attack + 20.0 > place.left()
            {
                place = place.translate(vec2(attack - 4.0 - place.right(), 0.0));
            }
            painter.rect_filled(place.expand2(vec2(3.0, 1.0)), 2.0, palette.lane);
            painter.galley(place.min, galley, color);
        };
        let corner = plot.wave.right_top() + vec2(-5.0, 3.0);
        if picture.peak <= 0.0 {
            let text = "The pad makes no sound.".to_owned();
            tag(corner, Align2::RIGHT_TOP, text, mono, palette.text);
        } else {
            let color = if picture.peak > 1.0 {
                palette.warning
            } else {
                palette.text
            };
            tag(corner, Align2::RIGHT_TOP, facts_text(picture), mono, color);
        }
        let font = label_font(ui.style());
        let plugins = self.controller.pad_plugins(self.track, self.pad);
        if !plugins.is_empty() {
            let at = plot.spectrogram.left_top() + vec2(5.0, 3.0);
            let text = format!("Without {}", plugins.join(", "));
            tag(at, Align2::LEFT_TOP, text, font, palette.warning);
        }
    }

    /// Paint the line of the play position while the pad sounds.
    fn play_line(&self, ui: &Ui, painter: &egui::Painter, plot: &Plot, picture: &PadPicture) {
        let time = self.controller.pad_play_time(self.track, self.pad);
        let Some(time) = time.filter(|time| *time < picture.length) else {
            return;
        };
        let palette = Palette::of_ui(ui);
        let x = plot.x(time);
        if x > plot.wave.right() {
            return;
        }
        let y = plot.wave.top()..=plot.spectrogram.bottom();
        painter.vline(x, y, Stroke::new(2.0, palette.play));
        ui.ctx().request_repaint();
    }

    /// Show the effects of the pad: "+ Effect" and a button for each effect.
    /// Give the index of the effect whose button the user clicked.
    fn effects_row(&self, ui: &mut Ui, actions: &mut Vec<Action>) -> Option<usize> {
        let chain = self.instrument.pad_chain(self.pad);
        let owner = ChainRef::Pad(self.track, self.pad);
        let mut clicked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Effects").small().strong()).hint(
                "The effects of this pad. A device here sets the output of the pad to \"Pad chain\".",
            );
            racks::add_effect(ui, self.controller, owner, false, actions);
            for (index, device) in chain.iter().enumerate() {
                let mut text = RichText::new(device.name());
                if device.bypass {
                    text = text.weak().strikethrough();
                }
                if ui
                    .button(text)
                    .hint("Go to the controls of this effect below. A line through the name: the effect is off")
                    .clicked()
                {
                    clicked = Some(index);
                }
            }
        });
        if !chain.is_empty() && self.values[OUTPUT] < 0.5 {
            let warning = Palette::of_ui(ui).warning;
            ui.colored_label(warning, "The effects get no signal: Output is \"Main\".")
                .hint("Set Output in the group \"Routing\" to \"Pad chain\"");
        }
        clicked
    }
}

/// Give the text of the zoom, the length and the peak level of a picture.
fn facts_text(picture: &PadPicture) -> String {
    let peak = sounder_ui::format::db_text(picture.peak);
    let zoom = match wave_zoom(picture.peak) {
        zoom if zoom > 1.0 => format!("× {zoom}  "),
        _ => String::new(),
    };
    if picture.cut {
        format!("{zoom}> {:.0} s  {peak}", picture.seconds)
    } else {
        format!("{zoom}{:.2} s  {peak}", picture.length)
    }
}

/// Give the times with a number on an axis of `seconds`, and the numbers.
/// The last one has the unit.
fn time_marks(seconds: f64) -> Vec<(f64, String)> {
    let step = TIME_STEPS
        .into_iter()
        .find(|step| seconds / step <= MAX_TIME_STEPS + 1e-6)
        .unwrap_or(TIME_STEPS[TIME_STEPS.len() - 1]);
    let count = (seconds / step + 1e-6) as usize;
    (0..=count)
        .map(|n| {
            let time = n as f64 * step;
            // The digits of the step without the rounding error of the product.
            let number = (time * 1_000.0).round() / 1_000.0;
            let unit = if n == count { " s" } else { "" };
            (time, format!("{number}{unit}"))
        })
        .collect()
}

/// Give the zoom of a waveform: a quiet sound shows larger, in large steps,
/// so a change of the level still shows.
fn wave_zoom(peak: f32) -> f32 {
    if peak <= 0.0 || peak > 0.5 {
        1.0
    } else if peak > 0.12 {
        2.0
    } else if peak > 0.03 {
        8.0
    } else {
        32.0
    }
}

/// Paint the lowest and the highest samples `wave` over the width of `rect`,
/// from the right to the left if `reverse`. The full height is full scale,
/// divided by `zoom`.
pub(super) fn paint_columns(
    painter: &egui::Painter,
    rect: Rect,
    wave: &[(f32, f32)],
    (zoom, reverse): (f32, bool),
    color: Color32,
) {
    if wave.is_empty() {
        return;
    }
    let pixel = 1.0 / painter.ctx().pixels_per_point();
    let count = ((rect.width() / pixel) as usize).clamp(1, wave.len());
    let width = rect.width() / count as f32;
    let middle = rect.center().y;
    let half = rect.height() / 2.0;
    let mut mesh = Mesh::default();
    for column in 0..count {
        let from = column * wave.len() / count;
        let to = (column + 1) * wave.len() / count;
        let (low, high) = wave[from..to]
            .iter()
            .fold((0.0_f32, 0.0_f32), |(low, high), wave| {
                (low.min(wave.0), high.max(wave.1))
            });
        let y = |level: f32| middle - (level * zoom).clamp(-1.0, 1.0) * half;
        // A quiet place is a thin line, not a gap.
        let top = y(high).min(middle - pixel / 2.0);
        let bottom = y(low).max(middle + pixel / 2.0);
        let place = if reverse { count - 1 - column } else { column };
        let left = rect.left() + place as f32 * width;
        let bar = Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + width, bottom));
        mesh.add_colored_rect(bar, color);
    }
    painter.add(mesh);
}

/// Give the color of a level in dB.
fn heat_color(heat: &[Color32; 5], db: f32) -> Color32 {
    let place = ((db - TOP_DB) / RANGE_DB + 1.0).clamp(0.0, 1.0) * (heat.len() - 1) as f32;
    let step = (place as usize).min(heat.len() - 2);
    heat[step].lerp_to_gamma(heat[step + 1], place - step as f32)
}

/// Make the image of a spectrogram: the low frequencies are at the bottom.
fn spectrogram_image(spectrogram: &Spectrogram, heat: &[Color32; 5]) -> ColorImage {
    let (columns, rows) = (spectrogram.columns, spectrogram.rows);
    let pixels = (0..rows)
        .rev()
        .flat_map(|row| {
            (0..columns).map(move |column| heat_color(heat, spectrogram.level(column, row)))
        })
        .collect();
    ColorImage::new([columns, rows], pixels)
}

/// The key of the picture and the theme of a spectrogram texture.
type TextureKey = (u64, Theme);

/// Give the texture of the spectrogram of a track. `image` makes it when the
/// picture or the theme changed.
fn spectrogram_texture(
    ui: &Ui,
    track: TrackId,
    key: TextureKey,
    image: impl FnOnce() -> ColorImage,
) -> TextureHandle {
    let id = Id::unique(("drum-pad-spectrogram", track.0));
    let kept = ui.data(|d| d.get_temp::<(TextureKey, TextureHandle)>(id));
    if let Some((_, texture)) = kept.filter(|(kept, _)| *kept == key) {
        return texture;
    }
    let texture = ui
        .ctx()
        .load_texture("drum pad spectrogram", image(), TextureOptions::LINEAR);
    ui.data_mut(|d| d.insert_temp(id, (key, texture.clone())));
    texture
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_dsp::drums::{LEVEL, PAD_PARAMS, SEND};
    use sounder_dsp::param::defaults;
    use sounder_engine::PadSound;

    use super::*;

    const RATE: u32 = 48_000;

    /// Give the default values of pad 1.
    fn defaults_of_pad() -> Vec<f32> {
        let infos = drums::params();
        let of = |param| infos[pad_param(0, param)].default;
        (0..PAD_PARAMS).map(of).collect()
    }

    /// Render pad 1 with the values `pad` of its parameters.
    fn render(pad: &[f32]) -> Vec<f32> {
        let mut params = defaults(drums::params());
        for (param, value) in pad.iter().enumerate() {
            params[pad_param(0, param)] = *value;
        }
        let wave = (0..24_000).map(|i| (i as f32 * 0.05).sin() * (1.0 - i as f32 / 24_000.0));
        let sound = PadSound {
            pad: 0,
            params,
            sample: Some(Arc::new(AudioBuffer::new(RATE, vec![wave.collect()]))),
            chain: Vec::new(),
            tempo: 120.0,
        };
        sound.render(RATE).channel(0).unwrap().to_vec()
    }

    /// A dim control is honest: its change gives the same samples. A control
    /// that is not dim changes the sound.
    #[test]
    fn a_control_is_dim_exactly_when_it_does_not_change_the_sound() {
        let infos = drums::params();
        for voice in 0..drums::VOICE_NAMES.len() {
            for (filter, mode, sustain) in [
                (0.0, 0.0, 0.0),
                (1.0, 0.0, 0.4),
                (1.0, 1.0, 0.4),
                (0.0, 1.0, 0.0),
                (0.0, 0.0, 1.0),
            ] {
                let mut pad: Vec<f32> = defaults_of_pad();
                pad[VOICE] = voice as f32;
                pad[FILTER] = filter;
                pad[CUTOFF] = 900.0;
                pad[MODE] = mode;
                pad[SUSTAIN] = sustain;
                pad[DECAY] = 0.9;
                // The amount of the pitch envelope is on in half of the cases.
                pad[PITCH_AMOUNT] = if mode > 0.5 { -7.0 } else { 0.0 };
                let before = render(&pad);
                for (param, value) in [
                    (TUNE, 5.0),
                    (TONE, 0.9),
                    (START, 0.3),
                    (END, 0.6),
                    (REVERSE, 1.0),
                    (PITCH_AMOUNT, 12.0),
                    (PITCH_TIME, 0.4),
                    (DECAY, 0.2),
                    (CUTOFF, 300.0),
                    (RESONANCE, 0.7),
                    (VELOCITY_FILTER, 0.8),
                    (RELEASE, 0.3),
                    (LEVEL, -9.0),
                ] {
                    let mut changed = pad.clone();
                    changed[param] = value;
                    let same = render(&changed) == before;
                    let dim = no_effect(&pad, param).is_some();
                    let name = infos[pad_param(0, param)].name;
                    let voice = drums::VOICE_NAMES[voice];
                    assert_eq!(
                        dim, same,
                        "{voice}: {name} with filter {filter}, mode {mode}, sustain {sustain}"
                    );
                }
            }
        }
        let mut pad: Vec<f32> = defaults_of_pad();
        assert!(no_effect(&pad, SEND_TO).is_some());
        pad[SEND] = 0.5;
        assert!(no_effect(&pad, SEND_TO).is_none());
    }

    #[test]
    fn the_time_axis_has_round_numbers_and_one_unit() {
        let texts = |seconds| -> Vec<String> {
            time_marks(seconds).into_iter().map(|mark| mark.1).collect()
        };
        assert_eq!(texts(0.6), ["0", "0.2", "0.4", "0.6 s"]);
        assert_eq!(texts(0.05), ["0", "0.01", "0.02", "0.03", "0.04", "0.05 s"]);
        assert_eq!(texts(8.0), ["0", "2", "4", "6", "8 s"]);
        for seconds in [0.05, 0.1, 0.3, 0.7, 1.5, 3.0, 8.0] {
            let marks = time_marks(seconds);
            assert!((2..=6).contains(&marks.len()), "{seconds}: {marks:?}");
            assert!(marks.iter().all(|mark| mark.0 <= seconds + 1e-6));
        }
    }

    #[test]
    fn the_zoom_keeps_the_wave_in_the_picture() {
        for step in 0..200 {
            let peak = step as f32 * 0.005;
            assert!(peak * wave_zoom(peak) <= 1.0, "{peak}");
        }
        assert_eq!(wave_zoom(0.0), 1.0);
        assert_eq!(wave_zoom(2.0), 1.0);
    }

    #[test]
    fn a_loud_level_has_the_last_color_and_silence_the_first() {
        for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
            let heat = Palette::of(&visuals).heat;
            assert_eq!(heat_color(&heat, -200.0), heat[0]);
            assert_eq!(heat_color(&heat, 6.0), heat[4]);
            let middle = TOP_DB - RANGE_DB / 2.0;
            assert_eq!(heat_color(&heat, middle), heat[2]);
        }
    }

    #[test]
    fn a_group_that_is_too_wide_gets_more_lines() {
        let params = [0, 1, 2, 3];
        let size = |_: usize| 50.0;
        let lines = |width| knob_lines(&params, width, size);
        assert_eq!(lines(220.0), [[0, 1, 2, 3].as_slice()]);
        assert_eq!(lines(160.0), [[0, 1, 2].as_slice(), &[3]]);
        assert_eq!(lines(10.0).len(), 4, "one control in each line");
        assert_eq!(picture_width(400.0), None, "above the controls");
        assert!(picture_width(NARROW_ROW + 230.0).is_some());
    }
}
