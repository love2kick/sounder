//! The content of the clips: waveforms and notes as meshes that stay between the frames.

use eframe::egui::{self, Align2, Color32, Painter, Pos2, Rect, Stroke, Vec2};
use sounder_core::buffer::AudioBuffer;
use sounder_engine::ClipSource;
use sounder_model::{
    ClipId, ClipModel, ClipParams, MidiArrangementClip, TimelineContent, TrackModel,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::ArrangementUi;
use super::clip::ClipBlock;
use crate::controller::Controller;
use crate::gui::label_font;
use crate::overview::Peaks;

/// A finished overview of a worker thread: the source address, the overview
/// and the source. The source stays alive until the view takes the overview,
/// so no new source gets its address before.
type PeaksDone = (usize, Arc<Peaks>, ClipSource);

/// The channel of the overviews that worker threads make.
type PeaksChannel = (
    std::sync::mpsc::Sender<PeaksDone>,
    std::sync::mpsc::Receiver<PeaksDone>,
);

/// Give the address of the audio data of a clip source: the key of its overview.
fn source_key(source: &ClipSource) -> usize {
    match source {
        ClipSource::Memory(buffer) => Arc::as_ptr(buffer) as usize,
        ClipSource::Stream(cache) => Arc::as_ptr(cache) as usize,
    }
}

/// The values that a waveform shape depends on. A change of one of them
/// makes the shape again. The place of the clip on the screen is not part of
/// the key: a scroll moves the shape (see [`ClipMesh`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WaveKey {
    buffer: usize,
    params: ClipParams,
    frames_per_tick: f64,
    points_per_tick: f64,
    /// The size of the clip body in points.
    size: Vec2,
}

/// What the note mesh of a MIDI clip depends on: the project revision (each
/// note edit changes it), the tempo, the zoom and the size of the clip body.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NotesKey {
    revision: u64,
    tempo: f64,
    points_per_tick: f64,
    size: Vec2,
}

/// The shape of the content of a clip (the waveform or the notes) as one
/// mesh: one line for each pixel column or each note costs much to draw in
/// each frame while the transport plays.
///
/// The mesh is in clip coordinates (the body starts at 0, 0) and covers the
/// visible part of the body and a quarter of the view width on each side. A
/// scroll only moves it, so the shape is made again only for a zoom, an edit
/// or a scroll past the covered part.
pub(super) struct ClipMesh<K> {
    key: K,
    /// The part of the body that the mesh covers, in clip coordinates.
    covered: egui::Rangef,
    mesh: Arc<egui::Mesh>,
    /// The mesh at the place of the last frame on the screen.
    shown: (Vec2, Arc<egui::Mesh>),
}

impl<K: PartialEq> ClipMesh<K> {
    /// Give the mesh for the clip `body` on the screen if the cache has the
    /// shape `key` for the `visible` part, or `None`.
    fn place(&mut self, key: &K, body: Rect, visible: Rect) -> Option<Arc<egui::Mesh>> {
        let need = egui::Rangef::new(visible.left() - body.left(), visible.right() - body.left());
        if self.key != *key || need.min < self.covered.min || need.max > self.covered.max {
            return None;
        }
        // Whole points keep the columns of the waveform on the pixels.
        let offset = body.min.to_vec2().round();
        if self.shown.0 != offset {
            let mut moved = (*self.mesh).clone();
            moved.translate(offset);
            self.shown = (offset, Arc::new(moved));
        }
        Some(Arc::clone(&self.shown.1))
    }

    /// Make a cache entry for the shape `key` made by `make` for the clip
    /// `body` on the screen. `make` gets the body and the part to cover in
    /// clip coordinates. Give the mesh at its place.
    fn make(
        key: K,
        body: Rect,
        visible: Rect,
        view_width: f32,
        make: impl FnOnce(Rect, Rect) -> egui::Mesh,
    ) -> (Self, Arc<egui::Mesh>) {
        let local = Rect::from_min_size(Pos2::ZERO, body.size());
        // A margin of a quarter of the view: each vertex costs in each frame,
        // so a wide margin costs more than the shapes that it saves.
        let margin = view_width * 0.25;
        let covered = egui::Rangef::new(
            (visible.left() - body.left() - margin).max(0.0),
            (visible.right() - body.left() + margin).min(body.width()),
        );
        let part = Rect::from_x_y_ranges(covered, local.y_range());
        let mesh = Arc::new(make(local, part));
        let offset = body.min.to_vec2().round();
        let mut moved = (*mesh).clone();
        moved.translate(offset);
        let shown = Arc::new(moved);
        let entry = Self {
            key,
            covered,
            mesh,
            shown: (offset, Arc::clone(&shown)),
        };
        (entry, shown)
    }
}

/// Make the waveform of the visible part of a clip: one rectangle of one
/// point for each pixel column, as high as the highest sample of the frames
/// under the column.
fn wave_mesh(
    peaks: &Peaks,
    key: &WaveKey,
    body: Rect,
    visible: Rect,
    color: Color32,
) -> egui::Mesh {
    let WaveKey {
        params,
        frames_per_tick: fpt,
        points_per_tick,
        ..
    } = *key;
    let content = params.content_frames().max(1);
    let center = body.center().y;
    let half = body.height() / 2.0;
    let span = (fpt / points_per_tick).ceil() as u64;
    let mut mesh = egui::Mesh::default();
    let mut x = visible.left().floor();
    while x < visible.right() {
        let tick = f64::from(x - body.left()) / points_per_tick;
        let offset = (tick * fpt).max(0.0) as u64;
        let position = if params.looped {
            (offset + params.loop_offset) % content
        } else {
            offset
        };
        if position < content {
            let first = if params.reverse {
                (params.source_end - 1 - position).saturating_sub(span)
            } else {
                params.source_start + position
            };
            let level = peaks.max(first, span) * params.gain;
            let height = (level.min(1.0) * half).max(0.5);
            // The same pixels as a line of one point at `x`: egui puts such
            // a line on the pixel center right of `x`.
            mesh.add_colored_rect(
                Rect::from_x_y_ranges(x..=x + 1.0, center - height..=center + height),
                color,
            );
        }
        x += 1.0;
    }
    mesh
}

/// Make the mesh of the notes of a MIDI clip in the part `visible` of its
/// `body`. `length` is the clip length in ticks. The clip starts at the left
/// edge of the body.
fn notes_mesh(
    midi: &MidiArrangementClip,
    length: f64,
    key: &NotesKey,
    body: Rect,
    visible: Rect,
    ink: Color32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let left = body.left();
    let notes = midi.clip.notes();
    let Some(low) = notes.iter().map(|n| n.pitch).min() else {
        return mesh;
    };
    let high = notes.iter().map(|n| n.pitch).max().unwrap_or(low);
    let range = f32::from(high - low + 1);
    let note_height = (body.height() / range).clamp(1.5, 6.0);
    let content = midi.clip.length();
    let points_per_tick = key.points_per_tick;
    // Each pass of the content, from the offset of the clip.
    let mut pass_start = -midi.offset;
    while pass_start < length {
        for note in notes {
            let start = pass_start + note.start;
            let end = (start + note.length).min(length);
            if end <= 0.0 || start >= length {
                continue;
            }
            let y = body.bottom() - (f32::from(note.pitch - low) + 1.0) / range * body.height();
            let note_rect = Rect::from_min_max(
                Pos2::new(left + (start.max(0.0) * points_per_tick) as f32, y),
                Pos2::new(left + (end * points_per_tick) as f32, y + note_height),
            );
            let shown = note_rect.intersect(visible);
            if shown.is_positive() {
                mesh.add_colored_rect(shown, ink);
            }
        }
        if !midi.clip.looped || content <= 0.0 {
            break;
        }
        pass_start += content;
    }
    mesh
}

/// The clip shapes of the last frame: they stay while nothing changes.
pub(super) struct Shapes {
    /// The waveform overviews, by the address of the audio data.
    peaks: HashMap<usize, Arc<Peaks>>,
    /// The overviews that worker threads make, by buffer address.
    pending: HashSet<usize>,
    /// The finished overviews of the worker threads.
    done: PeaksChannel,
    /// The waveform shapes of the last frame, by clip.
    pub(super) waves: HashMap<ClipId, ClipMesh<WaveKey>>,
    /// The notes of the visible part of each MIDI clip as one mesh.
    notes: HashMap<ClipId, ClipMesh<NotesKey>>,
}

impl Default for Shapes {
    fn default() -> Self {
        Self {
            peaks: HashMap::new(),
            pending: HashSet::new(),
            done: std::sync::mpsc::channel(),
            waves: HashMap::new(),
            notes: HashMap::new(),
        }
    }
}

/// The place of the content of a clip.
struct ContentPlace {
    /// The clip.
    clip: ClipId,
    /// The body of the clip under its title.
    body: Rect,
    /// The part of `body` in the view.
    visible: Rect,
    /// The width of the timeline in points.
    view_width: f32,
    points_per_tick: f64,
    tempo: f64,
}

/// The color of the content of a clip.
const INK: Color32 = Color32::from_black_alpha(150);

/// Draw the content of a clip: the waveform overview of audio in memory, or the MIDI notes.
pub(super) fn draw_content(
    painter: &Painter,
    controller: &Controller,
    state: &mut ArrangementUi,
    block: &ClipBlock<'_>,
) {
    let rect = block.rect;
    let body = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 16.0),
        rect.max - Vec2::new(0.0, 2.0),
    );
    let visible = body.intersect(state.view.timeline);
    if !visible.is_positive() {
        return;
    }
    let place = ContentPlace {
        clip: block.clip.id,
        body,
        visible,
        view_width: state.view.timeline.width(),
        points_per_tick: state.view.points_per_tick(),
        tempo: block.tempo,
    };
    let length = block.clip.length(block.tempo);
    match &block.clip.content {
        TimelineContent::Audio(audio) => {
            let played = audio.playback();
            if played.source.is_placeholder() {
                // The audio of an opened project comes from the import threads.
                let file = block.clip.file.as_deref();
                let mut missing = controller.missing_files().iter();
                let missing = file.is_some_and(|file| missing.any(|m| m == file));
                draw_no_audio(painter, visible, missing);
            } else {
                draw_wave(painter, &mut state.shapes, &place, &played, length);
            }
        }
        TimelineContent::Midi(midi) => {
            let revision = controller.project().revision();
            let mesh = (state.shapes).notes_shape(&place, midi, length, revision);
            painter.add(egui::Shape::Mesh(mesh));
        }
    }
}

/// Draw the grey body of a clip that has no audio yet, or whose file is missing.
fn draw_no_audio(painter: &Painter, visible: Rect, missing: bool) {
    painter.rect_filled(visible, 0.0, Color32::from_black_alpha(40));
    painter.text(
        visible.left_center() + Vec2::new(4.0, 0.0),
        Align2::LEFT_CENTER,
        if missing {
            "file is missing"
        } else {
            "loading…"
        },
        label_font(&painter.ctx().global_style()),
        INK,
    );
}

/// Draw the waveform of the audio that plays, and a mark at each repeat of its content.
/// `length` is the length of the clip in ticks.
///
/// The render of a warped clip plays at the project tempo, so its frames per tick do not
/// depend on warp. A clip that streams from disk draws the overview of its cache file like a
/// clip in memory (D94).
fn draw_wave(
    painter: &Painter,
    shapes: &mut Shapes,
    place: &ContentPlace,
    played: &ClipModel,
    length: f64,
) {
    let params = played.params;
    let fpt = sounder_model::frames_per_tick(played.sample_rate, place.tempo);
    let key = WaveKey {
        buffer: source_key(&played.source),
        params,
        frames_per_tick: fpt,
        points_per_tick: place.points_per_tick,
        size: place.body.size(),
    };
    match shapes.wave_shape(place, key, &played.source, painter.ctx()) {
        Some(mesh) => {
            painter.add(egui::Shape::Mesh(mesh));
        }
        // The overview of new audio comes from a worker thread.
        None => {
            painter.rect_filled(place.visible, 0.0, Color32::from_black_alpha(40));
        }
    }
    if !params.looped {
        return;
    }
    let pass = params.content_frames().max(1) as f64 / fpt;
    let first = ((params.loop_offset as f64 / fpt) - pass).abs();
    let mut tick = if params.loop_offset == 0 { pass } else { first };
    while tick < length {
        let x = place.body.left() + (tick * place.points_per_tick) as f32;
        if x > place.visible.left() && x < place.visible.right() {
            let stroke = Stroke::new(1.0, Color32::from_white_alpha(60));
            painter.vline(x, place.body.y_range(), stroke);
        }
        tick += pass;
    }
}

impl Shapes {
    /// Give the waveform overview of an audio buffer. The first call makes it.
    #[cfg(test)]
    fn peaks_of(&mut self, buffer: &Arc<AudioBuffer>) -> Arc<Peaks> {
        let key = Arc::as_ptr(buffer) as usize;
        Arc::clone(
            self.peaks
                .entry(key)
                .or_insert_with(|| Arc::new(Peaks::new(buffer))),
        )
    }

    /// Give the overview of `source` if it is ready. Else start it on a
    /// worker thread that asks `ctx` for a frame when it ends, and give `None`:
    /// the view draws a grey body until then. A stream reads its cache file
    /// once (D94), or the overview file next to it.
    fn peaks_or_start(&mut self, source: &ClipSource, ctx: &egui::Context) -> Option<Arc<Peaks>> {
        while let Ok((key, peaks, _source)) = self.done.1.try_recv() {
            self.pending.remove(&key);
            self.peaks.insert(key, peaks);
        }
        let key = source_key(source);
        if let Some(peaks) = self.peaks.get(&key) {
            return Some(Arc::clone(peaks));
        }
        if self.pending.insert(key) {
            let source = source.clone();
            let done = self.done.0.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // A stream without a readable file draws a flat line.
                let peaks = Peaks::of_source(&source).unwrap_or_else(|error| {
                    tracing::debug!(%error, "No waveform overview");
                    Peaks::new(&AudioBuffer::new(48_000, Vec::new()))
                });
                let _ = done.send((key, Arc::new(peaks), source));
                ctx.request_repaint();
            });
        }
        None
    }

    /// Give the waveform `key` of a clip, or `None` while a worker thread makes its overview.
    fn wave_shape(
        &mut self,
        place: &ContentPlace,
        key: WaveKey,
        source: &ClipSource,
        ctx: &egui::Context,
    ) -> Option<Arc<egui::Mesh>> {
        let (body, visible) = (place.body, place.visible);
        let cached = self.waves.get_mut(&place.clip);
        if let Some(mesh) = cached.and_then(|wave| wave.place(&key, body, visible)) {
            return Some(mesh);
        }
        let peaks = self.peaks_or_start(source, ctx)?;
        let (entry, mesh) = ClipMesh::make(key, body, visible, place.view_width, |body, part| {
            wave_mesh(&peaks, &key, body, part, INK)
        });
        self.waves.insert(place.clip, entry);
        Some(mesh)
    }

    /// Give the notes of a MIDI clip of `length` ticks as one mesh. It changes only with the
    /// notes, the tempo or the place: a dense pattern is thousands of rectangles.
    fn notes_shape(
        &mut self,
        place: &ContentPlace,
        midi: &MidiArrangementClip,
        length: f64,
        revision: u64,
    ) -> Arc<egui::Mesh> {
        let (body, visible) = (place.body, place.visible);
        let key = NotesKey {
            revision,
            tempo: place.tempo,
            points_per_tick: place.points_per_tick,
            size: body.size(),
        };
        let cached = self.notes.get_mut(&place.clip);
        if let Some(mesh) = cached.and_then(|notes| notes.place(&key, body, visible)) {
            return mesh;
        }
        let (entry, mesh) = ClipMesh::make(key, body, visible, place.view_width, |body, part| {
            notes_mesh(midi, length, &key, body, part, INK)
        });
        self.notes.insert(place.clip, entry);
        mesh
    }

    /// Remove the overviews of audio that no clip plays now, and the
    /// waveform shapes of removed clips.
    pub(super) fn forget_unused(&mut self, tracks: &[TrackModel]) {
        // The render of a warped clip is the audio that plays and that the
        // view draws: keep its overview, not only the one of the source.
        let mut used = HashSet::new();
        let mut clips = HashSet::new();
        for clip in tracks.iter().flat_map(|t| &t.clips) {
            clips.insert(clip.id);
            if let TimelineContent::Audio(audio) = &clip.content {
                used.insert(source_key(&audio.playback().source));
            }
        }
        self.peaks.retain(|key, _| used.contains(key));
        self.waves.retain(|id, _| clips.contains(id));
        self.notes.retain(|id, _| clips.contains(id));
    }
}

#[cfg(test)]
mod tests;
