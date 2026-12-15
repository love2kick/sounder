//! The parameter controls of the device panel.
//!
//! A continuous parameter is a bar: drag it to change the value, Shift + drag
//! for fine steps, double-click to set the default value. A single click opens
//! a text field to type a value with its unit. A stepped parameter is a menu.
//! The right-click menu of each control has the value, reset and MIDI learn
//! items. A parameter that has no effect now (for example the delay time while
//! the delay follows the tempo) is gray.
//!
//! A parameter list with sections ([`ParamInfo::group`]) shows each section as a
//! header that the user can collapse.

use eframe::egui::{
    self, Align2, CollapsingHeader, ComboBox, FontId, Grid, Id, Key, Response, RichText, Sense,
    TextEdit, Ui, vec2,
};
use sounder_dsp::ParamInfo;

use super::actions::Action;
use crate::controller::{Controller, LearnTarget};

/// The width of a parameter control in points.
const CONTROL_WIDTH: f32 = 110.0;

/// The height of a parameter bar in points.
const CONTROL_HEIGHT: f32 = 18.0;

/// The part of a normal drag that a Shift + drag moves.
const FINE_DRAG: f32 = 0.1;

/// The time in seconds after a click before the text field opens. A second
/// click in this time is a double click (reset) instead.
const TYPE_DELAY: f64 = 0.3;

/// The layout and the targets of a parameter list for [`show_list`].
pub struct ParamTarget<L, A> {
    /// The number of parameter columns.
    pub columns: usize,
    /// Gives the MIDI learn target of parameter `index`.
    pub learn: L,
    /// Gives the action that sets parameter `index` to a value.
    pub action: A,
}

/// Show the controls of a parameter list in `target.columns` columns.
///
/// A list with sections shows one collapsible header for each section.
/// `values` has the current values (a missing value shows the default).
pub fn show_list<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    id_salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    infos: &[ParamInfo],
    values: &[f32],
    target: &ParamTarget<L, A>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> LearnTarget,
    A: Fn(usize, f32) -> Action,
{
    let columns = target.columns.max(1);
    let value = |index: usize| values.get(index).copied().unwrap_or(infos[index].default);
    let all: Vec<f32> = (0..infos.len()).map(value).collect();
    let mut grid = |ui: &mut Ui, range: std::ops::Range<usize>| {
        Grid::new((id_salt, range.start))
            .num_columns(columns * 3)
            .spacing([8.0, 3.0])
            .show(ui, |ui| {
                for (n, index) in range.enumerate() {
                    param_control(
                        ui,
                        controller,
                        (id_salt, index),
                        &infos[index],
                        all[index],
                        !inactive(infos, &all, index),
                        (target.learn)(index),
                        |value| (target.action)(index, value),
                        actions,
                    );
                    if (n + 1) % columns == 0 {
                        ui.end_row();
                    }
                }
            });
    };
    for (group, range) in sections(infos) {
        if group.is_empty() {
            grid(ui, range);
        } else {
            CollapsingHeader::new(RichText::new(group).strong())
                .id_salt((id_salt, group))
                .default_open(true)
                .show(ui, |ui| grid(ui, range));
        }
    }
}

/// Split a parameter list into runs of the same section. Give each section
/// name and its index range.
fn sections(infos: &[ParamInfo]) -> Vec<(&'static str, std::ops::Range<usize>)> {
    let mut list: Vec<(&'static str, std::ops::Range<usize>)> = Vec::new();
    for (index, info) in infos.iter().enumerate() {
        match list.last_mut() {
            Some((group, range)) if *group == info.group => range.end = index + 1,
            _ => list.push((info.group, index..index + 1)),
        }
    }
    list
}

/// Show the name, the control and the MIDI learn mark of one parameter: three grid cells.
#[expect(
    clippy::too_many_arguments,
    reason = "one control needs the parameter, its value, its state, its learn target and its action"
)]
pub fn param_control(
    ui: &mut Ui,
    controller: &Controller,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    info: &ParamInfo,
    value: f32,
    enabled: bool,
    learn: LearnTarget,
    action: impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) {
    let id = ui.scope_id().with(id_salt);
    ui.add_enabled(enabled, egui::Label::new(info.name));
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            if info.steps.is_empty() {
                continuous(ui, id, info, value, &action, actions)
            } else {
                stepped(ui, id, info, value, &action, actions)
            }
        })
        .inner;
    response.context_menu(|ui| {
        control_menu(ui, controller, id, info, learn, &action, actions);
    });
    learn_mark(ui, controller, learn);
}

/// Show the bar of a continuous parameter, or its text field while the user types.
fn continuous(
    ui: &mut Ui,
    id: Id,
    info: &ParamInfo,
    value: f32,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    if let Some(mut text) = ui.data(|d| d.get_temp::<String>(id.with("text"))) {
        let response = ui.add_sized(
            [CONTROL_WIDTH, CONTROL_HEIGHT],
            TextEdit::singleline(&mut text).id(id.with("edit")),
        );
        if !response.has_focus() && !response.lost_focus() {
            response.request_focus();
        }
        if response.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id.with("text")));
            if ui.input(|i| i.key_pressed(Key::Enter))
                && let Some(typed) = info.parse(&text)
            {
                actions.push(action(typed));
            }
        } else {
            ui.data_mut(|d| d.insert_temp(id.with("text"), text));
        }
        return response;
    }

    let (rect, response) =
        ui.allocate_exact_size(vec2(CONTROL_WIDTH, CONTROL_HEIGHT), Sense::click_and_drag());
    let position = info.to_normalized(value);
    let visuals = ui.style().interact(&response);
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let mut fill = rect;
    fill.set_width(rect.width() * position);
    let color = if ui.is_enabled() {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    painter.rect_filled(fill, 2.0, color);
    painter.rect_stroke(rect, 2.0, visuals.bg_stroke, egui::StrokeKind::Inside);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        info.format(value),
        FontId::proportional(12.0),
        visuals.text_color(),
    );

    let pending = id.with("pending click");
    if response.double_clicked() {
        ui.data_mut(|d| d.remove::<f64>(pending));
        actions.push(action(info.default));
    } else if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let speed = if fine { FINE_DRAG } else { 1.0 };
        let delta = response.drag_delta().x / rect.width() * speed;
        if delta != 0.0 {
            actions.push(action(info.from_normalized(position + delta)));
        }
    } else if response.clicked() {
        let now = ui.input(|i| i.time);
        ui.data_mut(|d| d.insert_temp(pending, now));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(TYPE_DELAY));
    }
    // A single click without a second click opens the text field.
    if let Some(time) = ui.data(|d| d.get_temp::<f64>(pending)) {
        if ui.input(|i| i.time) - time >= TYPE_DELAY {
            ui.data_mut(|d| {
                d.remove::<f64>(pending);
                d.insert_temp(id.with("text"), info.format(value));
            });
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(TYPE_DELAY));
        }
    }
    response.on_hover_text(
        "Drag to change, Shift + drag for fine steps. Click to type a value. \
         Double-click: default value. Right-click: MIDI learn.",
    )
}

/// Show the menu of a stepped parameter.
fn stepped(
    ui: &mut Ui,
    id: Id,
    info: &ParamInfo,
    value: f32,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let mut step = value as usize;
    ComboBox::from_id_salt(id)
        .width(CONTROL_WIDTH)
        .selected_text(info.format(value))
        .show_ui(ui, |ui| {
            for (n, name) in info.steps.iter().enumerate() {
                if ui.selectable_value(&mut step, n, *name).changed() {
                    actions.push(action(n as f32));
                }
            }
        })
        .response
}

/// Show the right-click menu of a control: type a value, reset, MIDI learn.
fn control_menu(
    ui: &mut Ui,
    controller: &Controller,
    id: Id,
    info: &ParamInfo,
    learn: LearnTarget,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(info.name).strong());
    if info.steps.is_empty() && ui.button("Type a value…").clicked() {
        ui.data_mut(|d| d.insert_temp(id.with("text"), String::new()));
        ui.close();
    }
    if ui
        .button(format!("Default value ({})", info.format(info.default)))
        .clicked()
    {
        actions.push(action(info.default));
        ui.close();
    }
    ui.separator();
    if controller.learn_waiting() == Some(learn) {
        if ui.button("Cancel MIDI learn").clicked() {
            actions.push(Action::CancelLearn);
            ui.close();
        }
    } else if ui
        .button("MIDI learn")
        .on_hover_text("Then move a controller on your MIDI device")
        .clicked()
    {
        actions.push(Action::Learn(learn));
        ui.close();
    }
    if let Some(cc) = learned_cc(controller, learn)
        && ui
            .button(format!("Remove MIDI connection (CC {cc})"))
            .clicked()
    {
        actions.push(Action::ForgetLearn(learn));
        ui.close();
    }
}

/// Give the controller number of the MIDI learn connection of `target`, if one exists.
fn learned_cc(controller: &Controller, target: LearnTarget) -> Option<u8> {
    controller
        .learned()
        .iter()
        .find(|(_, t)| *t == target)
        .map(|((_, cc), _)| *cc)
}

/// Show the MIDI learn mark: `CC 74` for a connection, `…` while learn waits, else nothing.
fn learn_mark(ui: &mut Ui, controller: &Controller, target: LearnTarget) {
    if controller.learn_waiting() == Some(target) {
        ui.label(RichText::new("…").color(ui.visuals().warn_fg_color))
            .on_hover_text("Move a controller on your MIDI device. Esc cancels.");
    } else if let Some(cc) = learned_cc(controller, target) {
        ui.label(RichText::new(format!("CC {cc}")).small())
            .on_hover_text("MIDI controller connection. Right-click the control to remove it.");
    } else {
        ui.label("");
    }
}

/// Tell if parameter `index` has no effect with the current `values`.
///
/// The rules use the parameter names, so they work for the built-in devices
/// and for plugins with the same names:
/// - `<x> time` or `<x> rate` while `<x> sync` follows the tempo (not step 0).
/// - A detune while `Unison` is 1 voice.
/// - `<x> …` while `<x> mode` is `Off`.
/// - `Osc 2 …` while `Oscillators` is `Single`.
pub fn inactive(infos: &[ParamInfo], values: &[f32], index: usize) -> bool {
    let name = infos[index].name.to_ascii_lowercase();
    let find = |wanted: &str| {
        infos
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(wanted))
            .map(|i| {
                (
                    &infos[i],
                    values.get(i).copied().unwrap_or(infos[i].default),
                )
            })
    };
    for suffix in ["time", "rate"] {
        if let Some(prefix) = name.strip_suffix(suffix)
            && let Some((sync, value)) = find(&format!("{prefix}sync"))
            && !sync.steps.is_empty()
            && value >= 1.0
        {
            return true;
        }
    }
    if name.contains("detune")
        && let Some((unison, value)) = find("unison")
        && unison
            .format(value)
            .parse::<f32>()
            .is_ok_and(|voices| voices <= 1.0)
    {
        return true;
    }
    let words: Vec<&str> = name.split(' ').collect();
    for end in 1..words.len() {
        let prefix = words[..end].join(" ");
        if let Some((mode, value)) = find(&format!("{prefix} mode"))
            && name != format!("{prefix} mode")
            && mode.steps.first() == Some(&"Off")
            && value < 0.5
        {
            return true;
        }
    }
    if name.starts_with("osc 2")
        && let Some((oscillators, value)) = find("oscillators")
        && oscillators.format(value) == "Single"
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use sounder_dsp::Unit;

    use super::*;

    const SYNC: ParamInfo = ParamInfo::stepped("Sync", &["Off", "1/8", "1/4"], 0);
    const TIME: ParamInfo = ParamInfo::log("Time", 0.001, 2.0, 0.25, Unit::Seconds);
    const LFO_RATE: ParamInfo = ParamInfo::log("LFO 1 rate", 0.05, 30.0, 2.0, Unit::Hertz);
    const LFO_SYNC: ParamInfo = ParamInfo::stepped("LFO 1 sync", &["Free", "1 bar", "1/4"], 0);
    const UNISON: ParamInfo = ParamInfo::stepped("Unison", &["1", "2", "3", "4"], 0);
    const DETUNE: ParamInfo = ParamInfo::linear("Unison detune", 0.0, 1.0, 0.2, Unit::None);
    const ARP_MODE: ParamInfo = ParamInfo::stepped("Arp mode", &["Off", "Up", "Down"], 0);
    const ARP_RATE: ParamInfo = ParamInfo::stepped("Arp rate", &["1/8", "1/16"], 0);
    const OSCILLATORS: ParamInfo = ParamInfo::stepped("Oscillators", &["Single", "Double"], 0);
    const OSC2_LEVEL: ParamInfo = ParamInfo::linear("Osc 2 level", -48.0, 0.0, 0.0, Unit::Decibels);

    #[test]
    fn time_is_inactive_while_sync_follows_the_tempo() {
        let infos = [SYNC, TIME, LFO_RATE, LFO_SYNC];
        assert!(!inactive(&infos, &[0.0, 0.25, 2.0, 0.0], 1));
        assert!(inactive(&infos, &[2.0, 0.25, 2.0, 0.0], 1));
        assert!(!inactive(&infos, &[2.0, 0.25, 2.0, 0.0], 2));
        assert!(inactive(&infos, &[0.0, 0.25, 2.0, 1.0], 2));
        assert!(
            !inactive(&infos, &[2.0, 0.25, 2.0, 1.0], 0),
            "the sync itself"
        );
    }

    #[test]
    fn detune_needs_more_than_one_unison_voice() {
        let infos = [UNISON, DETUNE];
        assert!(inactive(&infos, &[0.0, 0.2], 1));
        assert!(!inactive(&infos, &[1.0, 0.2], 1));
    }

    #[test]
    fn mode_off_and_single_oscillator_gray_their_parameters() {
        let infos = [ARP_MODE, ARP_RATE, OSCILLATORS, OSC2_LEVEL];
        assert!(inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 1));
        assert!(!inactive(&infos, &[1.0, 0.0, 0.0, 0.0], 1));
        assert!(
            !inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 0),
            "the mode itself"
        );
        assert!(inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 3));
        assert!(!inactive(&infos, &[0.0, 0.0, 1.0, 0.0], 3));
    }

    #[test]
    fn sections_follow_the_groups() {
        let infos = [
            TIME.in_group("Delay"),
            SYNC.in_group("Delay"),
            DETUNE.in_group("Voices"),
            TIME,
        ];
        let list = sections(&infos);
        assert_eq!(list, [("Delay", 0..2), ("Voices", 2..3), ("", 3..4)]);
        assert!(sections(&[]).is_empty());
    }
}
