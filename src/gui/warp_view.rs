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

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Mesh, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};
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
fn snap_to(tick: f64, origin: f64, step: f64) -> f64 {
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

/// The parts of the view and the clip on them in one frame.
struct ClipOnView<'a> {
    audio: &'a AudioTimelineClip,
    id: ClipId,
    tempo: f64,
    axis: TimeAxis,
    /// The tick of the first frame of the content: the grid and the bars count from it.
    origin: f64,
    area: Rect,
    /// The bar ruler at the top.
    ruler: Rect,
    /// The row of the marker handles under the ruler.
    handles: Rect,
    /// The waveform under the handles.
    waveform: Rect,
}

impl<'a> ClipOnView<'a> {
    /// Place the clip `id` (`audio`) on `area`.
    fn new(
        area: Rect,
        view: &WarpView,
        (id, audio): (ClipId, &'a AudioTimelineClip),
        tempo: f64,
    ) -> Self {
        let ruler = Rect::from_min_size(area.min, Vec2::new(area.width(), RULER_HEIGHT));
        let handles = Rect::from_min_max(
            Pos2::new(area.left(), ruler.bottom()),
            Pos2::new(area.right(), ruler.bottom() + HANDLE_HEIGHT),
        );
        Self {
            audio,
            id,
            tempo,
            axis: TimeAxis {
                left: area.left(),
                scroll: view.scroll,
                points_per_tick: f64::from(view.zoom) / f64::from(TICKS_PER_QUARTER),
            },
            origin: audio.tick_of(audio.clip.params.source_start as f64, tempo),
            area,
            ruler,
            handles,
            waveform: Rect::from_min_max(Pos2::new(area.left(), handles.bottom()), area.max),
        }
    }

    /// Give the place of the frame `frame` of the source from the left of the window.
    fn x_of_frame(&self, frame: u64) -> f32 {
        self.axis.x_of(self.audio.tick_of(frame as f64, self.tempo))
    }

    /// Paint the loop brace of a looped clip: the content that repeats.
    fn paint_loop(&self, painter: &Painter) {
        let params = self.audio.clip.params;
        if params.looped {
            let from = self.axis.x_of(self.origin);
            let to = self
                .axis
                .x_of(self.audio.tick_of(params.source_end as f64, self.tempo));
            let brace =
                Rect::from_x_y_ranges(from..=to, self.ruler.top() + 2.0..=self.ruler.top() + 6.0);
            painter.rect_filled(brace, 1.0, Color32::from_rgb(90, 170, 255));
        }
    }

    /// Paint the beat grid and the bar ruler. A bar has `bar` ticks.
    fn paint_grid(&self, ui: &Ui, painter: &Painter, bar: f64) {
        let quarter = f64::from(TICKS_PER_QUARTER);
        let first = ((self.axis.tick_of(self.area.left()) - self.origin) / quarter).floor();
        let mut beat = self.origin + first * quarter;
        while self.axis.x_of(beat) < self.area.right() {
            let x = self.axis.x_of(beat);
            let quarters = ((beat - self.origin) / quarter).round();
            let on_bar = ((quarters * quarter) / bar).fract().abs() < 1e-6;
            let color = if on_bar {
                sounder_ui::widgets::dim_color(ui.visuals())
            } else {
                ui.visuals().faint_bg_color
            };
            painter.vline(x, self.waveform.y_range(), Stroke::new(1.0, color));
            if on_bar {
                let number = (quarters * quarter / bar).round() as i64 + 1;
                painter.vline(x, self.ruler.y_range(), Stroke::new(1.0, color));
                painter.text(
                    Pos2::new(x + 3.0, self.ruler.center().y + 1.0),
                    Align2::LEFT_CENTER,
                    number.to_string(),
                    super::label_font(ui.style()),
                    ui.visuals().text_color(),
                );
            }
            beat += quarter;
        }
    }

    /// Paint the waveform of the source: each point column shows the peak of its frames.
    /// The shape stays while the view and the clip do not change: the view
    /// draws a frame for each move of the play position.
    fn paint_wave(&self, ui: &Ui, painter: &Painter, buffer: &Arc<AudioBuffer>, view: &WarpView) {
        let key = WaveKey {
            clip: self.id,
            buffer: Arc::as_ptr(buffer) as usize,
            render: self.audio.render_key(),
            params: self.audio.clip.params,
            tempo: self.tempo,
            scroll: view.scroll,
            zoom: view.zoom,
            area: self.area,
            ink: ui.visuals().text_color(),
        };
        let cache = Id::unique("warp view waveform");
        let mesh = match ui.data(|d| d.get_temp::<(WaveKey, Arc<Mesh>)>(cache)) {
            Some((old, mesh)) if old == key => mesh,
            _ => {
                let peak = |from: usize, to: usize| buffer_peak(buffer, from, to);
                let mesh = Arc::new(wave_mesh(
                    self.audio,
                    &peak,
                    buffer.frames(),
                    &self.axis,
                    self.waveform,
                    &key,
                ));
                ui.data_mut(|d| d.insert_temp(cache, (key, Arc::clone(&mesh))));
                mesh
            }
        };
        painter.add(egui::Shape::Mesh(mesh));
    }

    /// Paint the first and the last frame of the content of the clip.
    fn paint_range(&self, painter: &Painter) {
        let params = self.audio.clip.params;
        for frame in [params.source_start, params.source_end] {
            let x = self.x_of_frame(frame);
            painter.vline(
                x,
                self.waveform.y_range(),
                Stroke::new(2.0, Color32::from_rgb(90, 170, 255)),
            );
        }
    }

    /// Paint the lines of `transients`.
    fn paint_transients(&self, painter: &Painter, transients: &[u64]) {
        let transient_color = Color32::from_white_alpha(50);
        for &frame in transients.iter() {
            let x = self.x_of_frame(frame);
            if self.area.x_range().contains(x) {
                painter.vline(
                    x,
                    self.waveform.y_range(),
                    Stroke::new(1.0, transient_color),
                );
            }
        }
    }

    /// Show the warp marker `index` at `tick` with its handle: a drag moves it, its menu
    /// removes it.
    fn marker(
        &self,
        ui: &mut Ui,
        painter: &Painter,
        (index, tick): (usize, f64),
        snap: bool,
        actions: &mut Vec<Action>,
    ) {
        let marker_color = Color32::from_rgb(255, 200, 60);
        let x = self.axis.x_of(tick);
        let handle = Rect::from_center_size(
            Pos2::new(x, self.handles.center().y),
            Vec2::new(12.0, HANDLE_HEIGHT),
        );
        let drag = ui.interact(
            handle,
            Id::unique(("warp marker", self.id, index)),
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
            (true, Some(pointer)) => marker_x(
                &self.axis,
                pointer.x,
                snap,
                self.origin,
                f64::from(TICKS_PER_QUARTER),
            ),
            _ => x,
        };
        painter.vline(
            shown,
            self.handles.top()..=self.area.bottom(),
            Stroke::new(1.5, marker_color),
        );
        painter.text(
            Pos2::new(shown, self.handles.top()),
            Align2::CENTER_TOP,
            "▼",
            FontId::proportional(HANDLE_HEIGHT),
            marker_color,
        );
        if drag.drag_stopped() {
            actions.push(Action::Edit(EditAction::MoveMarker(
                self.id,
                index,
                self.axis.tick_of(shown),
            )));
        }
        drag.context_menu(|ui| {
            if ui.button("Remove warp marker").clicked() {
                actions.push(Action::Edit(EditAction::RemoveMarker(self.id, index)));
                ui.close();
            }
        });
    }

    /// Add a warp marker at the transient near `x`, or at the frame at `x`.
    fn add_marker(&self, x: f32, transients: &[u64], actions: &mut Vec<Action>) {
        let nearest = transients
            .iter()
            .map(|&frame| (frame, (self.x_of_frame(frame) - x).abs()))
            .filter(|(_, distance)| *distance <= SNAP_POINTS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(frame, _)| frame);
        let frame = nearest.unwrap_or_else(|| {
            self.audio
                .frame_of(self.axis.tick_of(x), self.tempo)
                .round()
                .max(1.0) as u64
        });
        if self.audio.warp.is_none() {
            actions.push(ClipAction::WarpOn(self.id).into());
        }
        actions.push(Action::Edit(EditAction::AddMarker(self.id, frame)));
    }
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
    let shown = ClipOnView::new(area, view, (id, audio), tempo);
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    painter.rect_filled(shown.ruler, 0.0, ui.visuals().faint_bg_color);
    shown.paint_loop(&painter);
    let bar = f64::from(controller.settings().time_signature.ticks_per_bar());
    shown.paint_grid(ui, &painter, bar);
    shown.paint_wave(ui, &painter, buffer, view);
    // The play position, in the color of the play line of the piano roll.
    if let Some(tick) = controller.clip_play_position(ClipRef::Timeline(id)) {
        painter.vline(
            shown.axis.x_of(tick),
            area.y_range(),
            Stroke::new(1.5, super::theme::Palette::of_ui(ui).play),
        );
    }
    shown.paint_range(&painter);
    let transients = controller.clip_transients(id);
    shown.paint_transients(&painter, &transients);
    for (index, marker) in audio.markers.iter().enumerate() {
        shown.marker(ui, &painter, (index, marker.tick), view.snap, actions);
    }
    if response.double_clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        shown.add_marker(pointer.x, &transients, actions);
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
