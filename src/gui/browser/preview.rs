//! The sound of the selected item: the preview, the walk through the rows and the facts of a sample.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, RichText, Sense, Stroke, Ui, vec2};

use super::keys::PresetTarget;
use super::{BrowserUi, walk};
use crate::browser::{BrowserItem, Entry, Kind};
use crate::controller::{Controller, Place, TriedSample, TryRequest, TrySound, TryView};
use crate::gui::actions::{Action, SoundAction};
use crate::gui::info::Hint;
use crate::job_queue::JobQueue;
use crate::sample_info::{self, SampleInfo};

/// The most audio files with facts in the cache.
const SAMPLE_CACHE: usize = 200;

/// Facts about audio files, read in a worker thread one file at a time.
#[derive(Default)]
pub(super) struct SampleCache {
    infos: HashMap<PathBuf, Result<SampleInfo, String>>,
    /// The files in the cache, the oldest first.
    order: VecDeque<PathBuf>,
    /// The worker queue and its results. The first request makes them.
    reader: Option<(JobQueue<PathBuf>, Receiver<SampleRead>)>,
    /// The file of the newest request.
    requested: Option<PathBuf>,
}

/// A file and the result of its read.
type SampleRead = (PathBuf, Result<SampleInfo, String>);

impl SampleCache {
    /// Give the facts of an audio file, or `None` while the worker reads it.
    ///
    /// Only the newest request waits: a fast move through the list reads the
    /// file of the last row, not each file on the way.
    fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<&Result<SampleInfo, String>> {
        self.take_results();
        if !self.infos.contains_key(path) && self.requested.as_deref() != Some(path) {
            let (queue, _) = self.reader.get_or_insert_with(|| {
                let (sender, receiver) = mpsc::channel();
                let ctx = ctx.clone();
                let queue = JobQueue::new("sounder-sample-info", move |file: PathBuf| {
                    let info = sample_info::read(&file);
                    // The receiver is gone if the window closed: nothing to do then.
                    let _ = sender.send((file, info));
                    ctx.request_repaint();
                });
                (queue, receiver)
            });
            queue.push(path.to_owned(), |_| true);
            self.requested = Some(path.to_owned());
        }
        self.infos.get(path)
    }

    /// Put the finished reads into the cache.
    fn take_results(&mut self) {
        let Some((_, receiver)) = &self.reader else {
            return;
        };
        while let Ok((path, result)) = receiver.try_recv() {
            if self.requested.as_ref() == Some(&path) {
                self.requested = None;
            }
            if self.infos.contains_key(&path) {
                continue;
            }
            if self.order.len() >= SAMPLE_CACHE
                && let Some(old) = self.order.pop_front()
            {
                self.infos.remove(&old);
            }
            self.order.push_back(path.clone());
            self.infos.insert(path, result);
        }
    }
}

impl BrowserUi {
    /// Let the selected row play when the selection rests on it.
    pub(super) fn wait_for_rest(&mut self, ui: &Ui) {
        self.rest.cancel();
        if let Some(key) = self.selected.as_deref().filter(|_| self.plays()) {
            self.rest.start(key, ui.input(|i| i.time));
        }
    }

    /// Go `steps` rows down (up with a negative number). A compare goes around. Tell if
    /// the row changed.
    pub(super) fn walk(&mut self, ui: &Ui, steps: isize) -> bool {
        let at = walk::position(&self.visible, self.selected.as_deref(), self.selected_at);
        let step = match &self.compare {
            Some(_) => walk::around,
            None => walk::step,
        };
        let Some(next) = step(self.visible.len(), at, steps) else {
            return false;
        };
        self.select(next);
        let moved = at != Some(next);
        if moved {
            self.wait_for_rest(ui);
        }
        moved
    }

    /// Go to the next row (`down`) or the row before that has a sound and no mark, or
    /// tell that there is none. Tell if the row changed.
    pub(super) fn walk_unheard(
        &mut self,
        ui: &Ui,
        controller: &Controller,
        marks: bool,
        down: bool,
    ) -> bool {
        let rows = &self.visible;
        let sounds: Vec<bool> = rows
            .iter()
            .map(|key| self.find(key).is_some_and(|e| has_sound(controller, e)))
            .collect();
        let heard = |i: usize| marks && self.heard.has(&rows[i]);
        let at = walk::position(rows, self.selected.as_deref(), self.selected_at);
        match walk::next_where(rows.len(), at, down, |i| sounds[i] && !heard(i)) {
            Some(next) => {
                self.select(next);
                self.wait_for_rest(ui);
                true
            }
            None => {
                let all = (0..rows.len()).filter(|&i| sounds[i]);
                let count = all.clone().count();
                let done = all.filter(|&i| heard(i)).count();
                self.note = Some(walk::no_next_text(count, done, down));
                false
            }
        }
    }
}

/// End the sound of a compare that ends: the full list has another selected row.
pub(super) fn stop_sound(
    controller: &Controller,
    target: &PresetTarget,
    actions: &mut Vec<Action>,
) {
    if target.tried.is_some() || controller.try_loads() {
        actions.push(SoundAction::DropTry.into());
    }
    if controller.preview_file().is_some() {
        actions.push(SoundAction::StopPreview.into());
    }
}

/// Start the sound of the selected row when the selection rested on it. The list must
/// have the keys, and "Preview" must be on or a compare must run: no sound starts without
/// a key or a click.
pub(super) fn rest_step(
    ui: &Ui,
    controller: &Controller,
    state: &mut BrowserUi,
    preset_target: &PresetTarget,
    actions: &mut Vec<Action>,
) {
    if !(state.keys && state.plays()) {
        state.rest.cancel();
    }
    let Some(key) = state.rest.ready(ui.ctx()) else {
        return;
    };
    let entry = state.selected_entry().filter(|e| e.item.key() == key);
    let Some(entry) = entry else {
        return;
    };
    let swaps = preset_target.sample_swap.is_some() && matches!(entry.item, BrowserItem::Sample(_));
    if swaps
        && preset_target.hears(entry)
        && controller.settings().playing
        && !controller.try_loads()
    {
        // The person came back to the row that the pattern plays.
        return;
    }
    if swaps || has_sound(controller, entry) {
        hear(preset_target, entry, actions);
    } else if controller.preview_file().is_some() {
        // The sound of another row must not seem to be the sound of this one.
        actions.push(SoundAction::StopPreview.into());
    }
}

/// Tell if a row has a sound: a sample, a kit or a preset of an instrument.
fn has_sound(controller: &Controller, entry: &Entry) -> bool {
    match &entry.item {
        BrowserItem::Preset { device, .. } => controller.is_instrument_preset(device),
        item => item.can_preview(),
    }
}

/// Start the sound of a row: the preview of a sample or a kit, the try of a preset, or
/// the try of a sample at the place of a hot-swap.
pub(super) fn hear(target: &PresetTarget, entry: &Entry, actions: &mut Vec<Action>) {
    if let (Some(place), BrowserItem::Sample(_)) = (target.sample_swap, &entry.item) {
        actions.push(Action::Sound(SoundAction::Try(TryRequest {
            sound: TrySound::Item(entry.item.clone()),
            name: entry.name.clone(),
            place,
            view: TryView::Browser,
            chord: false,
        })));
        return;
    }
    if entry.item.can_preview() {
        actions.push(SoundAction::Preview(entry.item.clone()).into());
    }
    preview_preset(target, entry, actions);
}

/// Show what a double-click or Enter does with the selected item, and the
/// facts of a selected audio file.
pub(super) fn where_line<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place>(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut BrowserUi,
    place: &F,
    note: Option<&str>,
) {
    let Some(entry) = state.selected_entry().cloned() else {
        let text = match note {
            Some(note) => RichText::new(note).small(),
            None => RichText::new("Select an item to see where it goes.").weak(),
        };
        ui.add(egui::Label::new(text).truncate())
            .hint("Drag an item to a track, a chain, a slot or a pad.");
        return;
    };
    let text = match controller.plan_item_drop(&entry.item, place(&entry.item, &state.hot_swap)) {
        Ok(plan) => format!(
            "Double-click or Enter: {}. Drag: any track, chain or slot.",
            plan.doing
        ),
        Err(reason) => format!("Double-click: {reason} Drag it to a place that takes it."),
    };
    let text = note.map_or(text, str::to_owned);
    ui.add(egui::Label::new(RichText::new(text).small()).wrap());
    if let (Kind::Sample, BrowserItem::Sample(path)) = (entry.kind(), &entry.item) {
        sample_facts(ui, &mut state.samples, path, ui.available_width(), false);
    }
}

/// Show the facts and the waveform of an audio file, or "Reading…". With `loudness`,
/// a second line has the loudness.
pub(super) fn sample_facts(
    ui: &mut Ui,
    samples: &mut SampleCache,
    path: &Path,
    width: f32,
    loudness: bool,
) {
    match samples.get(ui.ctx(), path) {
        None => {
            ui.weak("Reading the file…");
        }
        Some(Err(error)) => {
            ui.weak(error.as_str());
        }
        Some(Ok(info)) => {
            ui.horizontal(|ui| {
                draw_peaks(ui, &info.peaks, vec2((width * 0.45).min(120.0), 18.0));
                ui.label(RichText::new(info.summary()).small());
            });
            if loudness {
                ui.label(RichText::new(info.level.text()).small());
            }
        }
    }
}

/// Draw a waveform from peak levels, one bar for each value.
fn draw_peaks(ui: &mut Ui, peaks: &[f32], size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let color = ui.visuals().widgets.active.bg_fill;
    let step = rect.width() / peaks.len().max(1) as f32;
    for (index, peak) in peaks.iter().enumerate() {
        let x = rect.left() + (index as f32 + 0.5) * step;
        let half = peak.max(0.02) * rect.height() * 0.5;
        painter.line_segment(
            [
                egui::pos2(x, rect.center().y - half),
                egui::pos2(x, rect.center().y + half),
            ],
            Stroke::new(step.max(1.0), color),
        );
    }
}

/// Show the card of a preset: the device, the tags and who made it.
pub(super) fn preset_card(ui: &mut Ui, entry: &Entry) {
    ui.label(RichText::new(&entry.name).strong());
    let device = entry.group.split(" · ").next().unwrap_or_default();
    ui.label(format!("Device: {device}"));
    if !entry.tags.is_empty() {
        ui.label(format!("Tags: {}", entry.tags.join(", ")));
    }
    let author = if entry.detail == "factory" {
        "Sounder (factory preset)"
    } else {
        "You (user preset)"
    };
    ui.label(format!("By: {author}"));
    ui.weak("Double-click: load it on the selected track. Space: load and play a note.");
}

/// Let the person hear a preset in the song: on the selected track if its instrument
/// takes the preset, else on a new track next to it. The browser then shows how to
/// keep the sound (see [`crate::controller::Try`]).
fn preview_preset(target: &PresetTarget, entry: &Entry, actions: &mut Vec<Action>) {
    let BrowserItem::Preset { device, .. } = &entry.item else {
        return;
    };
    let place = match target.track {
        Some(track) if target.device.as_ref() == Some(device) => {
            Place::Replace(sounder_plugin::Owner::Instrument(track))
        }
        Some(track) => Place::After(track),
        None => Place::NewTrack,
    };
    actions.push(Action::Sound(SoundAction::Try(TryRequest {
        sound: TrySound::Item(entry.item.clone()),
        name: entry.name.clone(),
        place,
        view: TryView::Browser,
        chord: entry.tags.iter().any(|tag| tag == "pad"),
    })));
}

/// Give the preset that the browser lets the person hear now, or `None`.
pub(super) fn browser_try(controller: &Controller) -> Option<&TryRequest> {
    let tried = controller.trying()?.request();
    (tried.view == TryView::Browser).then_some(tried)
}

/// Show the sound that a person hears, with the buttons to keep it or to go back. A
/// sample also shows the old one and the difference of the loudness. A note of the list
/// takes the place of the name.
pub(super) fn try_line(
    ui: &mut Ui,
    controller: &Controller,
    keys: bool,
    note: Option<&str>,
    actions: &mut Vec<Action>,
) {
    let Some(tried) = controller.trying() else {
        return;
    };
    let name = &tried.request().name;
    let text = match (note, tried.sample()) {
        (Some(note), _) => note.to_owned(),
        (None, Some(sample)) => format!("Trying {name} on {}.", sample.place),
        (None, None) => {
            let track = controller.project().track(tried.track());
            let track = track.map_or_else(String::new, |t| format!("{} {}", t.id, t.name));
            let new = if tried.adds() { "the new track " } else { "" };
            format!("Trying {name} on {new}{track}.")
        }
    };
    ui.add(egui::Label::new(RichText::new(text).small().strong()).truncate());
    if let Some(sample) = tried.sample() {
        let text = RichText::new(level_text(sample)).small();
        ui.add(egui::Label::new(text).truncate())
            .hint("The loudness against the old sound. Sounder does not change the level.");
    }
    ui.horizontal(|ui| {
        let keep = ui.small_button("Keep");
        if keep.hint("Keep this sound: one undo step").clicked() {
            actions.push(SoundAction::KeepTry.into());
        }
        let back = ui.small_button("Back");
        let hint = match tried.sample() {
            Some(sample) => format!("Back to {}", sample.before),
            None => "The sound from before the first preview comes back".to_owned(),
        };
        if back.hint(hint).clicked() {
            actions.push(SoundAction::DropTry.into());
        }
        if keys {
            let text = RichText::new("Enter: keep · Esc: back").small();
            ui.add(egui::Label::new(text).truncate());
        }
    });
}

/// Tell what a tried sample replaces and how much louder it is, for example "3.2 dB
/// louder than kick_01".
fn level_text(sample: &TriedSample) -> String {
    let before = &sample.before;
    match sample.louder_db {
        None => format!("Before: {before}"),
        Some(db) if db.abs() < 0.05 => format!("As loud as {before}"),
        Some(db) if db > 0.0 => format!("{db:.1} dB louder than {before}"),
        Some(db) => format!("{:.1} dB quieter than {before}", -db),
    }
}
