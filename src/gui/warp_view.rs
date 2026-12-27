//! The clip editor of an audio clip on the timeline: the waveform on a beat
//! axis, the transients and the warp markers.
//!
//! - A double-click adds a warp marker at the nearest transient (or at the
//!   pointer if no transient is near).
//! - A drag of a marker handle moves the marker to another beat: the audio
//!   between the markers plays faster or slower.
//! - A right-click on a marker handle removes it.
//! - The ruler shows the bars from the content start at the warp tempo, and
//!   the loop brace of a looped clip. With "Snap" on, a moved marker goes to
//!   the nearest 1/16 step of the ruler.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Id, Mesh, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::{AudioTimelineClip, ClipId, ClipParams, ClipSource, TimelineContent};

use super::actions::{Action, ClipAction, EditAction};
use super::envelope::TimeAxis;
use crate::controller::{ClipRef, Controller};
use crate::gui::info::Hint;
use crate::overview::Peaks;

/// The height of the marker handles.
const HANDLE_HEIGHT: f32 = 14.0;

/// The height of the bar ruler.
const RULER_HEIGHT: f32 = 16.0;

/// The distance in points in which a double-click snaps to a transient.
const SNAP_POINTS: f32 = 8.0;

/// The view state: the zoom, the scroll and the snap of the markers.
#[derive(Debug, Clone, Copy)]
pub struct WarpView {
    /// Points for each quarter note.
    pub zoom: f32,
    /// The tick at the left edge.
    pub scroll: f64,
    /// Tells if a moved marker goes to the nearest 1/16 step of the ruler.
    pub snap: bool,
}

impl Default for WarpView {
    fn default() -> Self {
        Self {
            zoom: 60.0,
            scroll: 0.0,
            snap: true,
        }
    }
}

/// Give `tick` on the nearest step of `step` ticks from `origin`.
pub fn snap_to(tick: f64, origin: f64, step: f64) -> f64 {
    origin + ((tick - origin) / step).round() * step
}

/// The values that the waveform shape depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WaveKey {
    clip: ClipId,
    buffer: usize,
    render: u64,
    params: ClipParams,
    tempo: f64,
    scroll: f64,
    zoom: f32,
    area: Rect,
    ink: Color32,
}

/// Make the waveform of the source as one mesh: one rectangle of one point
/// for each pixel column, as high as the peak of the frames under it.
/// `peak` gives the peak of the frames `from..to`, and `frames` is the length
/// of the source.
fn wave_mesh(
    audio: &AudioTimelineClip,
    peak: &dyn Fn(usize, usize) -> f32,
    frames: usize,
    axis: &TimeAxis,
    waveform: Rect,
    key: &WaveKey,
) -> Mesh {
    let center = waveform.center().y;
    let half = waveform.height() / 2.0;
    let mut mesh = Mesh::default();
    let mut x = key.area.left();
    while x < key.area.right() {
        let from = audio.frame_of(axis.tick_of(x), key.tempo).max(0.0) as usize;
        let to = (audio.frame_of(axis.tick_of(x + 1.0), key.tempo).max(0.0) as usize).min(frames);
        if from < to {
            let height = (peak(from, to).min(1.0) * half).max(0.5);
            // The same pixels as a line of one point at `x` (see the arrangement).
            mesh.add_colored_rect(
                Rect::from_x_y_ranges(x..=x + 1.0, center - height..=center + height),
                key.ink,
            );
        }
        x += 1.0;
    }
    mesh
}

/// Give the peak of the frames `from..to` of the first channel of `buffer`
/// (at most 64 samples are read).
fn buffer_peak(buffer: &AudioBuffer, from: usize, to: usize) -> f32 {
    let samples = buffer.channel(0).unwrap_or(&[]);
    let to = to.min(samples.len());
    if from >= to {
        return 0.0;
    }
    let step = ((to - from) / 64).max(1);
    samples[from..to]
        .iter()
        .step_by(step)
        .fold(0.0_f32, |m, s| m.max(s.abs()))
}

/// The overview of the clip that streams from disk in the view: the source
/// address and the overview when the worker thread is done.
type StreamOverview = (usize, Arc<std::sync::OnceLock<Arc<Peaks>>>);

/// Show the waveform of a clip that streams from disk from its overview
/// (D94). Warp markers need a clip in memory, so the view has none.
fn show_stream(ui: &mut Ui, audio: &AudioTimelineClip, view: &WarpView, id: ClipId, tempo: f64) {
    ui.weak("This clip streams from disk. Warp markers need a clip in memory.");
    let ClipSource::Stream(cache) = &audio.clip.source else {
        return;
    };
    let address = Arc::as_ptr(cache) as usize;
    let slot = Id::unique("warp view stream overview");
    let overview = match ui.data(|d| d.get_temp::<StreamOverview>(slot)) {
        Some((key, overview)) if key == address => overview,
        _ => {
            let overview = Arc::new(std::sync::OnceLock::new());
            let (done, source, ctx) = (
                Arc::clone(&overview),
                audio.clip.source.clone(),
                ui.ctx().clone(),
            );
            std::thread::spawn(move || {
                let peaks = Peaks::of_source(&source)
                    .unwrap_or_else(|_| Peaks::new(&AudioBuffer::new(48_000, Vec::new())));
                let _ = done.set(Arc::new(peaks));
                ctx.request_repaint();
            });
            ui.data_mut(|d| d.insert_temp(slot, (address, Arc::clone(&overview))));
            overview
        }
    };
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    let Some(peaks) = overview.get() else {
        return;
    };
    let axis = TimeAxis {
        left: area.left(),
        scroll: view.scroll,
        points_per_tick: f64::from(view.zoom) / f64::from(TICKS_PER_QUARTER),
    };
    let key = WaveKey {
        clip: id,
        buffer: address,
        render: audio.render_key(),
        params: audio.clip.params,
        tempo,
        scroll: view.scroll,
        zoom: view.zoom,
        area,
        ink: ui.visuals().text_color(),
    };
    let peak = |from: usize, to: usize| peaks.max(from as u64, (to - from) as u64);
    let frames = cache.total_frames() as usize;
    painter.add(wave_mesh(audio, &peak, frames, &axis, area, &key));
}

/// Show the editor of audio clip `id`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    view: &mut WarpView,
    id: ClipId,
    actions: &mut Vec<Action>,
) {
    let tempo = controller.settings().tempo;
    let Some((_, clip)) = controller.project().clip(id) else {
        return;
    };
    let TimelineContent::Audio(audio) = &clip.content else {
        return;
    };
    let ClipSource::Memory(buffer) = &audio.clip.source else {
        show_stream(ui, audio, view, id, tempo);
        return;
    };
    ui.horizontal(|ui| {
        ui.strong(&clip.name);
        ui.toggle_value(&mut view.snap, "Snap")
            .hint("A moved warp marker goes to the nearest 1/16 step of the ruler");
        ui.weak(
            "Double-click: add a marker. Drag a marker: move it. Right-click a marker: remove it.",
        );
    });

    let area = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(area, Sense::click());
    if response.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
        view.zoom = (view.zoom * zoom).clamp(4.0, 2_000.0);
        let quarter = f64::from(TICKS_PER_QUARTER);
        view.scroll = (view.scroll
            - f64::from(scroll.x + scroll.y) * quarter / f64::from(view.zoom))
        .max(0.0);
    }
    let axis = TimeAxis {
        left: area.left(),
        scroll: view.scroll,
        points_per_tick: f64::from(view.zoom) / f64::from(TICKS_PER_QUARTER),
    };
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    let ruler = Rect::from_min_size(area.min, Vec2::new(area.width(), RULER_HEIGHT));
    let handles = Rect::from_min_max(
        Pos2::new(area.left(), ruler.bottom()),
        Pos2::new(area.right(), ruler.bottom() + HANDLE_HEIGHT),
    );
    let waveform = Rect::from_min_max(Pos2::new(area.left(), handles.bottom()), area.max);
    let params = audio.clip.params;
    // The grid and the bars count from the first frame of the content.
    let origin = audio.tick_of(params.source_start as f64, tempo);
    let signature = controller.settings().time_signature;
    let bar = f64::from(signature.ticks_per_bar());
    let quarter = f64::from(TICKS_PER_QUARTER);
    painter.rect_filled(ruler, 0.0, ui.visuals().faint_bg_color);

    // The loop brace of a looped clip: the content that repeats.
    if params.looped {
        let from = axis.x_of(origin);
        let to = axis.x_of(audio.tick_of(params.source_end as f64, tempo));
        let brace = Rect::from_x_y_ranges(from..=to, ruler.top() + 2.0..=ruler.top() + 6.0);
        painter.rect_filled(brace, 1.0, Color32::from_rgb(90, 170, 255));
    }

    // The beat grid and the bar ruler.
    let first = ((axis.tick_of(area.left()) - origin) / quarter).floor();
    let mut beat = origin + first * quarter;
    while axis.x_of(beat) < area.right() {
        let x = axis.x_of(beat);
        let quarters = ((beat - origin) / quarter).round();
        let on_bar = ((quarters * quarter) / bar).fract().abs() < 1e-6;
        let color = if on_bar {
            sounder_ui::widgets::dim_color(ui.visuals())
        } else {
            ui.visuals().faint_bg_color
        };
        painter.vline(x, waveform.y_range(), Stroke::new(1.0, color));
        if on_bar {
            let number = (quarters * quarter / bar).round() as i64 + 1;
            painter.vline(x, ruler.y_range(), Stroke::new(1.0, color));
            painter.text(
                Pos2::new(x + 3.0, ruler.center().y + 1.0),
                Align2::LEFT_CENTER,
                number.to_string(),
                super::label_font(ui.style()),
                ui.visuals().text_color(),
            );
        }
        beat += quarter;
    }

    // The waveform of the source: each point column shows the peak of its frames.
    // The shape stays while the view and the clip do not change: the view
    // draws a frame for each move of the play position.
    let key = WaveKey {
        clip: id,
        buffer: Arc::as_ptr(buffer) as usize,
        render: audio.render_key(),
        params: audio.clip.params,
        tempo,
        scroll: view.scroll,
        zoom: view.zoom,
        area,
        ink: ui.visuals().text_color(),
    };
    let cache = Id::unique("warp view waveform");
    let mesh = match ui.data(|d| d.get_temp::<(WaveKey, Arc<Mesh>)>(cache)) {
        Some((old, mesh)) if old == key => mesh,
        _ => {
            let peak = |from: usize, to: usize| buffer_peak(buffer, from, to);
            let mesh = Arc::new(wave_mesh(
                audio,
                &peak,
                buffer.frames(),
                &axis,
                waveform,
                &key,
            ));
            ui.data_mut(|d| d.insert_temp(cache, (key, Arc::clone(&mesh))));
            mesh
        }
    };
    painter.add(egui::Shape::Mesh(mesh));
    // The play position, in the color of the play line of the piano roll.
    if let Some(tick) = controller.clip_play_position(ClipRef::Timeline(id)) {
        painter.vline(
            axis.x_of(tick),
            area.y_range(),
            Stroke::new(1.5, super::theme::Palette::of_ui(ui).play),
        );
    }
    // The content range of the clip.
    for frame in [params.source_start, params.source_end] {
        let x = axis.x_of(audio.tick_of(frame as f64, tempo));
        painter.vline(
            x,
            waveform.y_range(),
            Stroke::new(2.0, Color32::from_rgb(90, 170, 255)),
        );
    }

    // The transients.
    let transients = controller.clip_transients(id);
    let transient_color = Color32::from_white_alpha(50);
    for &frame in transients.iter() {
        let x = axis.x_of(audio.tick_of(frame as f64, tempo));
        if area.x_range().contains(x) {
            painter.vline(x, waveform.y_range(), Stroke::new(1.0, transient_color));
        }
    }

    // The warp markers with their handles.
    let marker_color = Color32::from_rgb(255, 200, 60);
    for (index, marker) in audio.markers.iter().enumerate() {
        let x = axis.x_of(marker.tick);
        let handle = Rect::from_center_size(
            Pos2::new(x, handles.center().y),
            Vec2::new(12.0, HANDLE_HEIGHT),
        );
        let drag = ui.interact(
            handle,
            Id::unique(("warp marker", id, index)),
            Sense::click_and_drag(),
        );
        #[cfg(test)]
        ui.data_mut(|d| {
            let rects = d.get_temp_mut_or_default::<Vec<Rect>>(Id::unique("warp-marker-handles"));
            rects.truncate(index);
            rects.push(handle);
        });
        // egui clears "dragged" in the frame of the release, so the release
        // frame takes the pointer of `drag_stopped` (D73).
        let moving = drag.dragged() || drag.drag_stopped();
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .or_else(|| drag.interact_pointer_pos());
        let shown = match (moving, pointer) {
            (true, Some(pointer)) => marker_x(&axis, pointer.x, view.snap, origin, quarter),
            _ => x,
        };
        painter.vline(
            shown,
            handles.top()..=area.bottom(),
            Stroke::new(1.5, marker_color),
        );
        painter.text(
            Pos2::new(shown, handles.top()),
            Align2::CENTER_TOP,
            "▼",
            FontId::proportional(HANDLE_HEIGHT),
            marker_color,
        );
        if drag.drag_stopped() {
            actions.push(Action::Edit(EditAction::MoveMarker(
                id,
                index,
                axis.tick_of(shown),
            )));
        }
        drag.context_menu(|ui| {
            if ui.button("Remove warp marker").clicked() {
                actions.push(Action::Edit(EditAction::RemoveMarker(id, index)));
                ui.close();
            }
        });
    }

    if response.double_clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let nearest = transients
            .iter()
            .map(|&frame| {
                (
                    frame,
                    (axis.x_of(audio.tick_of(frame as f64, tempo)) - pointer.x).abs(),
                )
            })
            .filter(|(_, distance)| *distance <= SNAP_POINTS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(frame, _)| frame);
        let frame = nearest.unwrap_or_else(|| {
            audio
                .frame_of(axis.tick_of(pointer.x), tempo)
                .round()
                .max(1.0) as u64
        });
        if audio.warp.is_none() {
            actions.push(ClipAction::WarpOn(id).into());
        }
        actions.push(Action::Edit(EditAction::AddMarker(id, frame)));
    }
}

/// Give the x of a marker that the pointer drags to `x`: on the 1/16 grid with Snap on.
fn marker_x(axis: &TimeAxis, x: f32, snap: bool, origin: f64, quarter: f64) -> f32 {
    if snap {
        axis.x_of(snap_to(axis.tick_of(x), origin, quarter / 4.0))
    } else {
        x
    }
}
