//! The response curves of the EQ and the filters, and the displays of the
//! spectrum analyzer and the tuner in the device panel.
//!
//! The curve comes from the parameter values (see
//! [`sounder_dsp::effects::eq::response_db`]). The spectrum of the device
//! output is behind it while the spectrum display shows the device. Each EQ
//! band has a handle: drag it to change the frequency and the gain. The
//! filter has one handle: drag it left and right for the cutoff, up and down
//! for the resonance. A double-click on a band handle sets its gain to 0 dB.
//! The mouse wheel on a mid band handle (or Alt and a drag up and down)
//! changes the Q of the band.
//! The auto filter shows the curve at the cutoff that the LFO and the
//! envelope move (while the device plays), else at its base cutoff. The tuner shows the note name and a cents bar.
//! The loudness meter shows its values, a bar with the target and a reset button.

use eframe::egui::{Align2, FontId, Id, Rect, Sense, Ui, vec2};
use sounder_dsp::effects::{auto_filter, eq, filter, tools};
use sounder_engine::{DeviceId, DeviceKind, Loudness};
use sounder_model::DeviceModel;
use sounder_ui::graphs::{self, FrequencyAxes};

use super::actions::Action;
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The size of a curve in points.
const PLOT_SIZE: [f32; 2] = [300.0, 110.0];

/// The radius of a handle in points.
const HANDLE_RADIUS: f32 = 6.0;

/// The dB range of the EQ plot: the gain range of the bands.
const EQ_RANGE: (f32, f32) = (18.0, -18.0);

/// The dB range of the filter plot.
const FILTER_RANGE: (f32, f32) = (24.0, -36.0);

/// The part of the filter plot height that the resonance handle uses, from the bottom.
const RESONANCE_SPAN: (f32, f32) = (0.1, 0.9);

/// The EQ bands: the label, the frequency and the gain parameters.
const EQ_BANDS: [(&str, usize, usize); 4] = [
    ("L", eq::LOW_FREQ, eq::LOW_GAIN),
    ("1", eq::MID1_FREQ, eq::MID1_GAIN),
    ("2", eq::MID2_FREQ, eq::MID2_GAIN),
    ("H", eq::HIGH_FREQ, eq::HIGH_GAIN),
];

/// Tell if a device kind shows a curve or a display.
pub fn has_curve(kind: DeviceKind) -> bool {
    matches!(
        kind,
        DeviceKind::Eq
            | DeviceKind::Filter
            | DeviceKind::AutoFilter
            | DeviceKind::Spectrum
            | DeviceKind::Tuner
            | DeviceKind::Loudness
            | DeviceKind::Convolution
            | DeviceKind::Clipper
            | DeviceKind::TimeShaper
    )
}

/// Tell if a device kind is the loudness meter: its display needs no spectrum queue.
pub fn is_loudness(kind: DeviceKind) -> bool {
    kind == DeviceKind::Loudness
}

/// Tell if a device kind is a tool whose display needs the spectrum queue first.
pub fn is_meter(kind: DeviceKind) -> bool {
    matches!(kind, DeviceKind::Spectrum | DeviceKind::Tuner)
}

/// Show the response curve of an EQ or a filter with its handles. Other devices show nothing.
pub fn show(ui: &mut Ui, controller: &Controller, device: &DeviceModel, actions: &mut Vec<Action>) {
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let params = &device.params;
    let spectrum = controller.spectrum(device.id);
    let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
    let level = level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32);
    let size = vec2(PLOT_SIZE[0], PLOT_SIZE[1]);
    match device.kind {
        DeviceKind::Eq => {
            let (_, axes) = graphs::frequency_plot(
                ui,
                size,
                EQ_RANGE,
                |hz| eq::response_db(params, hz, rate),
                level,
            );
            eq_handles(ui, device.id, params, &axes, actions);
        }
        DeviceKind::Filter => {
            let (_, axes) = graphs::frequency_plot(
                ui,
                size,
                FILTER_RANGE,
                |hz| filter::response_db(params, hz, rate),
                level,
            );
            filter_handle(ui, device.id, params, &axes, actions);
        }
        DeviceKind::AutoFilter => {
            let value = |index: usize| value(&auto_filter::PARAMS, params, index);
            let mut base = [0.0; 4];
            base[filter::TYPE] = value(auto_filter::TYPE);
            // The engine reports the moving cutoff of the last meter interval.
            let moving = controller
                .device_status(device.id)
                .map(|s| s.display)
                .filter(|hz| hz.is_finite() && *hz > 0.0);
            base[filter::CUTOFF] = moving.unwrap_or_else(|| value(auto_filter::CUTOFF));
            base[filter::RESONANCE] = value(auto_filter::RESONANCE);
            base[filter::MIX] = 1.0;
            graphs::frequency_plot(
                ui,
                size,
                FILTER_RANGE,
                |hz| filter::response_db(&base, hz, rate),
                level,
            );
        }
        DeviceKind::Spectrum => {
            let (response, _) = graphs::frequency_plot(ui, size, EQ_RANGE, |_| EQ_RANGE.1, level);
            if spectrum.is_none() {
                response.hint("Turn on the device to see the spectrum");
            }
        }
        DeviceKind::Tuner => {
            let reference = value(&tools::TUNER_PARAMS, params, tools::REFERENCE);
            tuner(ui, controller.tuner_pitch(device.id), reference);
        }
        DeviceKind::Loudness => {
            let target = value(&tools::LOUDNESS_PARAMS, params, tools::TARGET);
            let values = controller
                .device_status(device.id)
                .and_then(|s| s.loudness)
                .unwrap_or_default();
            if loudness(ui, &values, target) {
                actions.push(Action::ResetLoudness(Some(device.id)));
            }
        }
        DeviceKind::Clipper => super::shapers::clipper(ui, controller, device),
        DeviceKind::TimeShaper => super::shapers::time_shaper(ui, controller, device, actions),
        DeviceKind::Convolution => super::hardware::impulse(ui, controller, device, actions),
        _ => {}
    }
}

/// Show the note and the cents of a pitch against a reference pitch for A4, or a dash.
fn tuner(ui: &mut Ui, pitch: Option<f32>, reference: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(PLOT_SIZE[0], 60.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let Some(hz) = pitch else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "—",
            FontId::proportional(22.0),
            visuals.weak_text_color(),
        );
        return;
    };
    let note = 69.0 + 12.0 * (hz / reference).log2();
    let nearest = note.round();
    let cents = (note - nearest) * 100.0;
    let name = sounder_dsp::param::note_name(nearest.clamp(0.0, 127.0) as u8);
    let color = if cents.abs() < 5.0 {
        visuals.selection.stroke.color
    } else {
        visuals.text_color()
    };
    painter.text(
        rect.center_top() + vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        format!("{name}  {cents:+.0} ct  ({hz:.1} Hz)"),
        FontId::proportional(18.0),
        color,
    );
    // A bar from -50 to +50 cents, with the mark at the current cents.
    let bar = Rect::from_center_size(
        rect.center_bottom() - vec2(0.0, 14.0),
        vec2(rect.width() - 20.0, 6.0),
    );
    painter.rect_filled(bar, 2.0, visuals.widgets.inactive.bg_fill);
    let x = bar.center().x + bar.width() * 0.5 * (cents / 50.0).clamp(-1.0, 1.0);
    painter.rect_filled(
        Rect::from_center_size(eframe::egui::pos2(x, bar.center().y), vec2(4.0, 14.0)),
        1.0,
        color,
    );
}

/// The lowest loudness of the loudness bar in LUFS.
const LOUDNESS_BOTTOM: f32 = -40.0;

/// The highest loudness of the loudness bar in LUFS.
const LOUDNESS_TOP: f32 = 0.0;

/// The characters of a loudness value cell: `-100.0 LUFS`.
const LOUDNESS_CHARS: usize = 11;

/// Give a loudness value as text: one decimal, or a dash without a value.
pub fn lufs_text(value: f32) -> String {
    if value.is_finite() {
        format!("{value:.1}")
    } else {
        "—".to_owned()
    }
}

/// Show the values of a loudness meter: the short-term loudness as a bar
/// with a mark at `target`, the numbers and a reset button. Tell if the user
/// clicked the reset button.
fn loudness(ui: &mut Ui, values: &Loudness, target: f32) -> bool {
    let visuals = ui.visuals().clone();
    let (rect, response) = ui.allocate_exact_size(vec2(PLOT_SIZE[0], 14.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    let x = |lufs: f32| {
        let part = (lufs - LOUDNESS_BOTTOM) / (LOUDNESS_TOP - LOUDNESS_BOTTOM);
        rect.left() + rect.width() * part.clamp(0.0, 1.0)
    };
    if values.short_term.is_finite() {
        let over = values.short_term > target + 1.0;
        let color = if over {
            visuals.warn_fg_color
        } else {
            visuals.selection.bg_fill
        };
        let bar = Rect::from_min_max(
            rect.min,
            eframe::egui::pos2(x(values.short_term), rect.max.y),
        );
        painter.rect_filled(bar, 2.0, color);
    }
    if values.momentary.is_finite() {
        let mark = x(values.momentary);
        painter.vline(mark, rect.y_range(), (1.0, visuals.text_color()));
    }
    let target_x = x(target);
    painter.vline(
        target_x,
        rect.y_range(),
        (2.0, visuals.selection.stroke.color),
    );
    response.hint_with(|| {
        format!(
            "Bar: the short-term loudness (3 s). Line: the momentary loudness (400 ms). \
         Mark: the target {target:.0} LUFS. Streaming services play at about -14 LUFS \
         with the true peak under -1 dBTP."
        )
    });
    let mut reset = false;
    eframe::egui::Grid::new(ui.scope_id().with("loudness values"))
        .num_columns(4)
        .spacing([12.0, 2.0])
        .show(ui, |ui| {
            // Fixed cells: the grid columns keep their width while the values change.
            let text = format!("{} LUFS", lufs_text(values.integrated));
            ui.small("Integrated");
            sounder_ui::cell::strong_value_text(ui, &text, LOUDNESS_CHARS);
            ui.small("Short-term");
            let text = format!("{} LUFS", lufs_text(values.short_term));
            sounder_ui::cell::value_text(ui, &text, LOUDNESS_CHARS);
            ui.end_row();
            ui.small("True peak");
            let text = format!("{} dBTP", lufs_text(values.true_peak));
            let peak = sounder_ui::cell::value_text(ui, &text, LOUDNESS_CHARS);
            if values.true_peak > -1.0 {
                peak.hint("The true peak is above -1 dBTP: lossy encoders can clip");
            }
            ui.small("Range");
            let text = format!("{:.1} LU", values.range);
            sounder_ui::cell::value_text(ui, &text, LOUDNESS_CHARS);
            ui.end_row();
        });
    if ui
        .small_button("Reset")
        .hint("Start the integrated loudness, the range and the true peak again")
        .clicked()
    {
        reset = true;
    }
    reset
}

/// Give the value of parameter `index` of `params`, or the default of `infos`.
fn value(infos: &[sounder_dsp::ParamInfo], params: &[f32], index: usize) -> f32 {
    params.get(index).copied().unwrap_or(infos[index].default)
}

/// Show the band handles of an EQ curve.
fn eq_handles(
    ui: &mut Ui,
    id: DeviceId,
    params: &[f32],
    axes: &FrequencyAxes,
    actions: &mut Vec<Action>,
) {
    let infos = &eq::PARAMS;
    for (label, freq, gain) in EQ_BANDS {
        let hz = value(infos, params, freq);
        let db = value(infos, params, gain);
        let center = axes.point(hz, db);
        let response = handle(ui, Id::unique(("eq handle", id.0, freq)), center, label);
        let q_index = band_q(freq);
        let q_change = q_index.map_or(0.0, |_| {
            let alt_drag = if response.dragged() && ui.input(|i| i.modifiers.alt) {
                -response.drag_delta().y
            } else {
                0.0
            };
            let wheel = if response.hovered() {
                ui.input(|i| i.smooth_scroll_delta.y)
            } else {
                0.0
            };
            alt_drag + wheel
        });
        if response.double_clicked() {
            actions.push(Action::DeviceParam(id, gain, infos[gain].default));
        } else if let Some(q) = q_index.filter(|_| q_change != 0.0) {
            // One octave of Q for each 100 points of a drag or of the wheel.
            let current = value(infos, params, q);
            let new_q = infos[q].clamp(current * 2f32.powf(q_change / 100.0));
            actions.push(Action::DeviceParam(id, q, new_q));
        } else if response.dragged()
            && !ui.input(|i| i.modifiers.alt)
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let new_hz = infos[freq].clamp(axes.hz(pointer.x));
            let new_db = infos[gain].clamp(axes.db(pointer.y));
            actions.push(Action::DeviceParams(
                id,
                vec![(freq, new_hz), (gain, new_db)],
            ));
        }
        let q_text = q_index.map_or_else(String::new, |q| {
            format!(", Q {}", infos[q].format(value(infos, params, q)))
        });
        let q_help = if q_index.is_some() {
            " Mouse wheel or Alt and a drag: Q."
        } else {
            ""
        };
        response.hint_with(|| format!(
            "{}: {}, {}{q_text}\nDrag to change the frequency and the gain. Double-click: 0 dB.{q_help}",
            band_name(label),
            infos[freq].format(hz),
            infos[gain].format(db)
        ));
    }
}

/// Give the Q parameter of the EQ band with the frequency parameter `freq`,
/// or `None` for a shelf.
fn band_q(freq: usize) -> Option<usize> {
    match freq {
        eq::MID1_FREQ => Some(eq::MID1_Q),
        eq::MID2_FREQ => Some(eq::MID2_Q),
        _ => None,
    }
}

/// Give the name of an EQ band for people.
fn band_name(label: &str) -> &'static str {
    match label {
        "L" => "Low shelf",
        "1" => "Peak band 1",
        "2" => "Peak band 2",
        _ => "High shelf",
    }
}

/// Show the cutoff and resonance handle of a filter curve.
fn filter_handle(
    ui: &mut Ui,
    id: DeviceId,
    params: &[f32],
    axes: &FrequencyAxes,
    actions: &mut Vec<Action>,
) {
    let infos = &filter::PARAMS;
    let cutoff = value(infos, params, filter::CUTOFF);
    let resonance = value(infos, params, filter::RESONANCE);
    let rect = axes.rect;
    let (low, high) = RESONANCE_SPAN;
    let y = rect.bottom() - rect.height() * (low + (high - low) * resonance);
    let center = eframe::egui::pos2(axes.x(cutoff), y);
    let response = handle(ui, Id::unique(("filter handle", id.0)), center, "");
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let new_cutoff = infos[filter::CUTOFF].clamp(axes.hz(pointer.x));
        let height = (rect.bottom() - pointer.y) / rect.height();
        let new_resonance = infos[filter::RESONANCE].clamp((height - low) / (high - low));
        actions.push(Action::DeviceParams(
            id,
            vec![
                (filter::CUTOFF, new_cutoff),
                (filter::RESONANCE, new_resonance),
            ],
        ));
    }
    response.hint_with(|| format!(
        "Cutoff {}, resonance {}\nDrag left and right for the cutoff, up and down for the resonance.",
        infos[filter::CUTOFF].format(cutoff),
        infos[filter::RESONANCE].format(resonance)
    ));
}

/// Show one round handle at `center` with a short label. Give its response.
fn handle(ui: &mut Ui, id: Id, center: eframe::egui::Pos2, label: &str) -> eframe::egui::Response {
    let rect = Rect::from_center_size(center, vec2(HANDLE_RADIUS * 2.0, HANDLE_RADIUS * 2.0));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let active = response.hovered() || response.dragged();
    let painter = ui.painter();
    painter.circle_filled(center, HANDLE_RADIUS, graphs::handle_color(ui, active));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        label,
        super::small_font(ui.style()),
        ui.visuals().extreme_bg_color,
    );
    response
}
