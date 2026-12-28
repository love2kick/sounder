//! The hero views of the synth plugin panels (phase 114): the parts that
//! give the first page of a synth its own look.
//!
//! - Supernova: the unison spread ([`unison`]): a line for each saw of each
//!   unison voice, spread by the detune, as high as the mix of the side saws.
//! - FM6: the selected operator ([`operator`], [`operator_header`]): a click
//!   on an operator in the graph or on its number selects it, and the pages
//!   show the knobs of the selected operator.
//! - Workstation: the LCD strip ([`lcd`]), the program and combi list, the
//!   zone map and the part strips of the timbres ([`rompler`]).
//!
//! The parts read the values through `value` (by parameter index) and send
//! the changes as [`InstrumentAction::Params`] with plain values.

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Rect, RichText, Sense, Stroke, Ui, pos2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_engine::TrackId;
use sounder_plugin::Owner;

use super::actions::{Action, InstrumentAction};
use super::synth_displays::named_wave;
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The number of operators of FM6.
pub const OPERATORS: usize = 8;

/// The id of the selected FM6 operator of `track`.
fn operator_id(track: TrackId) -> Id {
    Id::unique(("fm6 operator", track.0))
}

/// Give the selected FM6 operator of `track` (1 to 8, 1 at the start).
pub fn operator(ctx: &egui::Context, track: TrackId) -> usize {
    ctx.data(|d| d.get_temp::<usize>(operator_id(track)))
        .unwrap_or(1)
        .clamp(1, OPERATORS)
}

/// Select FM6 operator `op` (1 to 8) of `track`.
pub fn set_operator(ctx: &egui::Context, track: TrackId, op: usize) {
    ctx.data_mut(|d| d.insert_temp(operator_id(track), op.clamp(1, OPERATORS)));
}

/// Give the parameter index of `name` in `infos`.
fn find(infos: &[ParamInfo], name: &str) -> Option<usize> {
    infos.iter().position(|info| info.name == name)
}

/// Show the operator buttons `1` to `8` of FM6 (a click selects one) and
/// the frequency and level of the selected operator in large numbers.
pub fn operator_header(
    ui: &mut Ui,
    track: TrackId,
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
) {
    let selected = operator(ui.ctx(), track);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding = vec2(3.0, 0.0);
        for op in 1..=OPERATORS {
            let text = RichText::new(op.to_string()).monospace().strong();
            if ui
                .selectable_label(op == selected, text)
                .hint(format!("Select operator {op}: the pages show its knobs"))
                .clicked()
            {
                set_operator(ui.ctx(), track, op);
            }
        }
    });
    let field = |name: &str| find(infos, &format!("Op {selected} {name}"));
    let shown = |name: &str| field(name).map_or_else(String::new, |i| infos[i].format(value(i)));
    let ratio = match (field("mode"), field("coarse"), field("fine")) {
        (Some(mode), Some(coarse), Some(fine)) if value(mode) < 0.5 => {
            let coarse = value(coarse).max(0.0);
            let base = if coarse < 0.5 { 0.5 } else { coarse };
            format!("×{:.3}", base * (1.0 + value(fine) / 100.0))
        }
        _ => format!("{} {}", shown("coarse"), shown("fine")),
    };
    ui.label(
        // Padded fields in the monospace font: the readout keeps its width
        // while a knob changes the ratio or the level.
        RichText::new(format!(
            "OP {selected}  {ratio:<14}  LVL {:>5}",
            shown("output level")
        ))
        .monospace()
        .size(14.0)
        .color(ui.visuals().selection.stroke.color),
    )
    .hint("The selected operator: its frequency ratio (coarse and fine) and its output level");
}

/// The parameters of the unison display of Supernova (indices).
pub struct UnisonParams {
    /// The wave of oscillator 1 (a step parameter).
    pub wave: usize,
    /// The detune of the side saws (0 to 1).
    pub detune: usize,
    /// The level of the side saws (0 to 1).
    pub mix: usize,
    /// The unison voices (steps "1" to "4").
    pub unison: usize,
    /// The detune of the unison voices.
    pub spread: usize,
}

/// The saws of the supersaw: the middle saw and three on each side.
const SIDE_SAWS: i32 = 3;

/// Show the unison spread of Supernova in `size`: a vertical line for each
/// saw of each unison voice, spread by the detune, as high as the mix of
/// the side saws, the cycle of the wave behind, and a dot under each line
/// that lights while a note sounds. A click or a drag sets the detune (the
/// distance from the middle) and the mix (the height).
#[expect(
    clippy::too_many_arguments,
    reason = "the display reads the synth, its parameters and its voices"
)]
pub fn unison(
    ui: &mut Ui,
    track: TrackId,
    size: egui::Vec2,
    p: &UnisonParams,
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    sounding: bool,
    actions: &mut Vec<Action>,
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::accesskit::Role::Image, true, "Unison spread")
    });
    let response = response.hint("The unison voices: a line for each saw. Click or drag: the distance from the middle sets the detune, the height sets the mix of the side saws.");
    let visuals = ui.visuals();
    let line = visuals.selection.stroke.color;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let step = value(p.wave).max(0.0).round() as usize;
    let wave = infos[p.wave].steps.get(step).copied().unwrap_or_default();
    let normalized = |i: usize| infos[i].to_normalized(value(i)).clamp(0.0, 1.0);
    let (detune, mix) = (normalized(p.detune), normalized(p.mix));
    let voices = value(p.unison).max(0.0).round() as usize + 1;
    let spread = normalized(p.spread);
    painter.text(
        rect.left_top() + vec2(6.0, 4.0),
        Align2::LEFT_TOP,
        format!(
            "{} ×{voices}  DET {}  MIX {}  SPR {}",
            wave.to_uppercase(),
            infos[p.detune].format(value(p.detune)),
            infos[p.mix].format(value(p.mix)),
            infos[p.spread].format(value(p.spread)),
        ),
        super::small_mono(ui.style()),
        visuals.text_color(),
    );
    let area = Rect::from_min_max(
        rect.left_top() + vec2(12.0, 20.0),
        rect.right_bottom() - vec2(12.0, 12.0),
    );
    // The cycle behind the lines.
    let name = wave.to_lowercase();
    let points: Vec<egui::Pos2> = (0..=64)
        .map(|n| {
            let phase = n as f32 / 64.0;
            let y = named_wave(&name, 0.5, phase).clamp(-1.0, 1.0);
            pos2(
                area.left() + phase * area.width(),
                area.center().y - y * area.height() * 0.4,
            )
        })
        .collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(1.0, line.gamma_multiply(0.25)),
    ));
    let saws = if name.contains("supersaw") {
        SIDE_SAWS
    } else {
        0
    };
    let half = area.width() / 2.0;
    let x_of = |saw: i32, voice: usize| {
        let saw_offset = saw as f32 / SIDE_SAWS as f32 * detune * half * 0.85;
        let voice_offset = if voices > 1 {
            (voice as f32 / (voices - 1) as f32 - 0.5) * spread * half * 0.3
        } else {
            0.0
        };
        area.center().x + saw_offset + voice_offset
    };
    let dot = if sounding {
        line
    } else {
        sounder_ui::widgets::dim_color(visuals)
    };
    for voice in 0..voices {
        for saw in -saws..=saws {
            let x = x_of(saw, voice);
            let level = if saw == 0 { 1.0 } else { mix.max(0.06) };
            let top = area.bottom() - level * area.height();
            let alpha = if voices > 1 { 0.75 } else { 1.0 };
            painter.vline(
                x,
                top..=area.bottom(),
                Stroke::new(2.0, line.gamma_multiply(alpha)),
            );
            painter.circle_filled(pos2(x, rect.bottom() - 5.0), 1.8, dot);
        }
    }
    if let Some(pointer) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked() || response.dragged())
    {
        let new_detune = ((pointer.x - area.center().x).abs() / (half * 0.85)).clamp(0.0, 1.0);
        let new_mix = ((area.bottom() - pointer.y) / area.height()).clamp(0.0, 1.0);
        actions.push(Action::Instrument(InstrumentAction::Params(
            track,
            vec![
                (p.detune, infos[p.detune].from_normalized(new_detune)),
                (p.mix, infos[p.mix].from_normalized(new_mix)),
            ],
        )));
    }
}

/// The LCD colors of Workstation: (fill, text) in the dark and the light theme.
const LCD: [(Color32, Color32); 2] = [
    (
        Color32::from_rgb(0x1B, 0x2A, 0x20),
        Color32::from_rgb(0x9B, 0xE3, 0x7A),
    ),
    (
        Color32::from_rgb(0xDC, 0xE9, 0xD0),
        Color32::from_rgb(0x2F, 0x5A, 0x24),
    ),
];

/// The height of the LCD strip in points.
const LCD_HEIGHT: f32 = 20.0;

/// Show the LCD strip of the Workstation of `track`: the preset, the mode
/// with the parts that play, the zones and the voices that sound.
pub fn lcd(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    sounding: usize,
) {
    let (fill, text) = LCD[usize::from(!ui.visuals().dark_mode)];
    let preset = controller
        .preset_name(Owner::Instrument(track))
        .unwrap_or("EDIT")
        .to_uppercase();
    let step_name = |name: &str| {
        find(infos, name).map_or("", |i| {
            let step = value(i).max(0.0).round() as usize;
            infos[i].steps.get(step).copied().unwrap_or_default()
        })
    };
    let mode = if step_name("Mode") == "Combi" {
        let parts = (1..=8)
            .filter(|t| step_name(&format!("T{t} program")) != "Off")
            .count();
        format!("COMBI: {parts} PARTS")
    } else {
        "PROGRAM".to_owned()
    };
    let zones = controller.zone_map(track).map_or(0, |map| map.zones.len());
    let voices = step_name("Voices");
    let line = format!("{preset:<24} {mode:<16} ZONES {zones:<4} VOICES {sounding}/{voices}");
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, LCD_HEIGHT), Sense::hover());
    response.hint("The display of the Workstation: the preset, the mode, the sample zones and the voices that sound");
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, fill);
    painter.text(
        rect.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        line,
        FontId::monospace(12.0),
        text,
    );
}

/// Give the width from the cursor of `ui` to the right edge of the view: a
/// page in the device chain (a scroll area) has more room than it shows.
pub fn visible_width(ui: &Ui) -> f32 {
    (ui.clip_rect().right() - ui.cursor().left() - 4.0)
        .min(ui.available_width())
        .max(0.0)
}

/// The width of the program list of Workstation in points.
const LIST_WIDTH: f32 = 160.0;

/// The size of a part strip of Workstation in points.
const STRIP: [f32; 2] = [18.0, 128.0];

/// Show the home page of Workstation: the program or combi list at the
/// left, the zone map in the middle and the part strips at the right.
pub fn rompler(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    actions: &mut Vec<Action>,
) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(LIST_WIDTH);
            let id = Id::unique(("workstation list", track.0));
            let mut combis = ui
                .data(|d| d.get_temp::<bool>(id))
                .unwrap_or_else(|| find(infos, "Mode").is_some_and(|i| value(i) >= 0.5));
            ui.horizontal(|ui| {
                for (on, name) in [(false, "PROG"), (true, "COMBI")] {
                    if ui
                        .selectable_label(combis == on, RichText::new(name).monospace().small())
                        .hint(if on {
                            "Show the combi presets: more programs in parts"
                        } else {
                            "Show the program presets"
                        })
                        .clicked()
                    {
                        combis = on;
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(id, combis));
            super::synth_header::bank_list(
                ui,
                controller,
                Owner::Instrument(track),
                combis,
                STRIP[1] - 4.0,
                actions,
            );
        });
        ui.separator();
        // The zone map takes the width in view that the part strips leave.
        let strips = (STRIP[0] + 3.0) * 8.0 + 16.0;
        let width = (visible_width(ui) - strips).max(200.0);
        ui.vertical(|ui| {
            ui.set_max_width(width);
            super::zones_page::show(ui, controller, track, actions);
        });
        ui.separator();
        part_strips(ui, track, infos, value, actions);
    });
}

/// Show the part strips `T1` to `T8` of Workstation: the level as a
/// vertical bar, the pan and the key range as horizontal bars. A click or a
/// drag on the level bar sets the level, on the pan bar the pan. A part
/// without a program is weak.
fn part_strips(
    ui: &mut Ui,
    track: TrackId,
    infos: &[ParamInfo],
    value: &dyn Fn(usize) -> f32,
    actions: &mut Vec<Action>,
) {
    ui.spacing_mut().item_spacing.x = 3.0;
    for t in 1..=8 {
        let field = |name: &str| find(infos, &format!("T{t} {name}"));
        let (Some(program), Some(level), Some(pan), Some(low), Some(high)) = (
            field("program"),
            field("level"),
            field("pan"),
            field("key low"),
            field("key high"),
        ) else {
            continue;
        };
        let (rect, _) = ui.allocate_exact_size(vec2(STRIP[0], STRIP[1]), Sense::hover());
        let visuals = ui.visuals().clone();
        let step = value(program).max(0.0).round() as usize;
        let program_name = infos[program].steps.get(step).copied().unwrap_or_default();
        let off = program_name == "Off";
        let line = if off {
            sounder_ui::widgets::dim_color(&visuals)
        } else {
            visuals.selection.stroke.color
        };
        let painter = ui.painter_at(rect.expand(1.0));
        painter.text(
            pos2(rect.center().x, rect.top()),
            Align2::CENTER_TOP,
            format!("T{t}"),
            super::label_mono(ui.style()),
            visuals.text_color(),
        );
        // The level bar.
        let level_rect = Rect::from_min_max(
            pos2(rect.left() + 3.0, rect.top() + 14.0),
            pos2(rect.right() - 3.0, rect.bottom() - 26.0),
        );
        let level_response = ui
            .interact(
                level_rect,
                Id::unique(("part level", track.0, t)),
                Sense::click_and_drag(),
            )
            .hint(format!(
                "T{t}: {program_name}. Level {}: click or drag up and down",
                infos[level].format(value(level))
            ));
        let position = infos[level].to_normalized(value(level)).clamp(0.0, 1.0);
        painter.rect_filled(level_rect, 2.0, visuals.extreme_bg_color);
        painter.rect_filled(
            Rect::from_min_max(
                pos2(
                    level_rect.left(),
                    level_rect.bottom() - position * level_rect.height(),
                ),
                level_rect.right_bottom(),
            ),
            2.0,
            line.gamma_multiply(0.8),
        );
        // The pan bar: a mark from the middle.
        let pan_rect = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() - 22.0),
            vec2(rect.width(), 8.0),
        );
        let pan_response = ui
            .interact(
                pan_rect,
                Id::unique(("part pan", track.0, t)),
                Sense::click_and_drag(),
            )
            .hint(format!(
                "T{t} pan {}: click or drag left and right",
                infos[pan].format(value(pan))
            ));
        painter.rect_filled(pan_rect, 1.0, visuals.extreme_bg_color);
        let pan_x = pan_rect.left() + infos[pan].to_normalized(value(pan)) * pan_rect.width();
        painter.vline(
            pan_rect.center().x,
            pan_rect.y_range(),
            Stroke::new(0.5, sounder_ui::widgets::dim_color(&visuals)),
        );
        painter.vline(pan_x, pan_rect.y_range(), Stroke::new(2.0, line));
        // The key range bar: the keys from 0 to 127.
        let keys_rect = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() - 10.0),
            vec2(rect.width(), 6.0),
        );
        painter.rect_filled(keys_rect, 1.0, visuals.extreme_bg_color);
        let key_x = |key: f32| keys_rect.left() + (key / 127.0).clamp(0.0, 1.0) * keys_rect.width();
        painter.rect_filled(
            Rect::from_x_y_ranges(key_x(value(low))..=key_x(value(high)), keys_rect.y_range()),
            1.0,
            line.gamma_multiply(0.6),
        );
        ui.interact(
            keys_rect,
            Id::unique(("part keys", track.0, t)),
            Sense::hover(),
        )
        .hint(format!(
            "T{t} keys {} to {} (the Combi page changes them)",
            sounder_dsp::param::note_name(value(low).round().clamp(0.0, 127.0) as u8),
            sounder_dsp::param::note_name(value(high).round().clamp(0.0, 127.0) as u8)
        ));
        let pointer = |response: &egui::Response| {
            response
                .interact_pointer_pos()
                .filter(|_| response.clicked() || response.dragged())
        };
        if let Some(at) = pointer(&level_response) {
            let position = ((level_rect.bottom() - at.y) / level_rect.height()).clamp(0.0, 1.0);
            actions.push(Action::Instrument(InstrumentAction::Params(
                track,
                vec![(level, infos[level].from_normalized(position))],
            )));
        }
        if let Some(at) = pointer(&pan_response) {
            let position = ((at.x - pan_rect.left()) / pan_rect.width()).clamp(0.0, 1.0);
            actions.push(Action::Instrument(InstrumentAction::Params(
                track,
                vec![(pan, infos[pan].from_normalized(position))],
            )));
        }
    }
}
