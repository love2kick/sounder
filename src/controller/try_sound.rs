//! A try: a person hears a sound in the song before the choice.
//!
//! [`Controller::try_sound`] puts a sound on a real track (a new one, or the
//! track whose instrument it replaces) and plays a short phrase. The next sound
//! at the same place takes the place of the last one. Then the person keeps the
//! sound ([`Controller::keep_try`], one undo step) or drops it
//! ([`Controller::drop_try`]).
//!
//! The try keeps the project from before it and does not write
//! into the undo history. Thus a dropped try leaves the project, the undo steps and
//! the redo steps equal. A save, an autosave and the unsaved mark use the project
//! from before the try ([`Controller::saved_project`]).
//!
//! A sample can also be a try, in the place of the sample of a drum pad or of the
//! Sampler. Only the file changes. The file loads on a worker thread, and the old
//! sample plays until the new one is in memory. The newest request wins. While the
//! transport plays, no phrase starts: the pattern plays the new sample.
//!
//! No way leaves a try behind:
//!
//! - A save, an export, a render, a recording, an undo, another project and an
//!   agent first drop the try ([`Controller::stop_try`]).
//! - Another edit of the person keeps the try as its own undo step before the edit
//!   (`checkpoint`): the person goes on with the sound.
//! - The window drops a try whose view is gone.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::drums::{PADS, VOICE, VOICE_NAMES, Voice, pad_param};
use sounder_engine::{InstrumentKind, Queued, TrackId};
use sounder_io::import::{ImportError, ImportedAudio, ImportedSource};
use sounder_model::{ChainRef, InstrumentModel, Project, SamplerSample};
use sounder_plugin::Owner;

use super::browser::place_track;
use super::midi::sample_voice;
use super::{Controller, LearnTarget, NoticeKind, Place};
use crate::browser::BrowserItem;
use crate::importer::ImportKind;
use crate::preview_level::PreviewLevel;

/// The longest time that the phrase waits for the samples of a kit.
const SAMPLE_WAIT: Duration = Duration::from_secs(3);

/// The time between two looks at samples that load.
const SAMPLE_CHECK: Duration = Duration::from_millis(15);

/// The velocity of the phrase.
const VELOCITY: u8 = 100;

/// The view that shows a try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryView {
    /// The window "Add instrument" or "Replace instrument".
    Window,
    /// The browser: a preview of a preset.
    Browser,
}

/// The sound of a try.
#[derive(Debug, Clone, PartialEq)]
pub enum TrySound {
    /// The default MIDI track.
    Default,
    /// An instrument, a preset of an instrument, a track preset, a kit, or a sample for
    /// a place of [`Controller::sample_place`].
    Item(BrowserItem),
}

/// A sound that a person wants to hear at a place.
#[derive(Debug, Clone, PartialEq)]
pub struct TryRequest {
    /// The sound.
    pub sound: TrySound,
    /// The name of the sound for people.
    pub name: String,
    /// Where it goes: a new track, or the instrument that it replaces.
    pub place: Place,
    /// The view that asks for it.
    pub view: TryView,
    /// Tells if the phrase is a chord, for a sound with the tag "pad".
    pub chord: bool,
}

/// The state from before a try.
#[derive(Debug, Clone)]
struct Base {
    project: Project,
    preset_names: HashMap<Owner, String>,
    keys: Option<TrackId>,
}

/// A sound that is in the project now: its track, the name of the undo step with the
/// message after it, and the MIDI learn connections of the old instrument.
type Placed = (TrackId, (String, String), Vec<LearnTarget>);

/// A sample in memory for a try, with its level and the level of the sample that it
/// replaces.
type LoadedSample = (Arc<AudioBuffer>, Option<PreviewLevel>, Option<PreviewLevel>);

/// The facts of a try of a sample.
#[derive(Debug, Clone, PartialEq)]
pub struct TriedSample {
    /// The place for people, for example "pad 1 of 3 Drums".
    pub place: String,
    /// What comes back without the try: the name of the old sample, the voice of the
    /// pad, or "the empty pad".
    pub before: String,
    /// The loudness against the old sample in dB, or `None` without two loudness values.
    pub louder_db: Option<f32>,
    /// The track and the index of the sample.
    target: (TrackId, usize),
    /// The level of the old sample.
    before_level: Option<PreviewLevel>,
}

/// A sample that loads for a try.
#[derive(Debug)]
pub(super) struct TryLoad {
    ticket: u64,
    request: TryRequest,
}

/// The samples on their way to a try.
#[derive(Debug, Default)]
pub(super) struct TryLoads {
    /// The newest request, until its file is in memory.
    waiting: Option<TryLoad>,
    /// The number of the last request.
    ticket: u64,
    /// Why the last sample gives no try, until the browser takes it.
    problem: Option<String>,
}

/// A try that runs.
#[derive(Debug)]
pub struct Try {
    request: TryRequest,
    /// The track that plays the sound.
    track: TrackId,
    /// Tells if the try made the track.
    adds: bool,
    /// The name of the undo step, and the message after it.
    texts: (String, String),
    base: Base,
    /// The MIDI learn connections that go away with the old instrument.
    unlearned: Vec<LearnTarget>,
    /// The facts of a sample, or `None` for another sound.
    sample: Option<TriedSample>,
}

impl Try {
    /// The request that the try plays now.
    pub fn request(&self) -> &TryRequest {
        &self.request
    }

    /// The track that plays the sound.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// Tell if the try made its track.
    pub fn adds(&self) -> bool {
        self.adds
    }

    /// The facts of the try of a sample, or `None` for another sound.
    pub fn sample(&self) -> Option<&TriedSample> {
        self.sample.as_ref()
    }
}

/// A sound that the person kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The request of the sound.
    pub request: TryRequest,
    /// The track of the sound.
    pub track: TrackId,
    /// Tells if the track is new.
    pub adds: bool,
    /// The message for the person.
    pub done: String,
}

/// The phrase of a try, from [`Controller::tick`].
#[derive(Debug)]
pub(super) struct Phrase {
    track: TrackId,
    /// The notes in the order of time: seconds, pitch and velocity (0 ends a note).
    notes: Vec<(f64, u8, u8)>,
    /// The number of notes that went to the engine.
    sent: usize,
    /// The time of the first note, or `None` while the samples load.
    start: Option<Instant>,
    asked: Instant,
}

impl Phrase {
    /// Give the time of the next job of the phrase.
    pub(super) fn due(&self) -> Option<Instant> {
        match self.start {
            None => Some(Instant::now() + SAMPLE_CHECK),
            Some(start) => {
                let (at, ..) = self.notes.get(self.sent)?;
                Some(start + Duration::from_secs_f64(*at))
            }
        }
    }
}

/// Give the notes of a phrase with `beat` seconds for each beat: the pads 1, 3 and
/// 1 of a drum machine, a chord, or one note.
fn phrase_notes(pads: Option<&[u8]>, chord: bool, beat: f64) -> Vec<(f64, u8, u8)> {
    let notes: Vec<(f64, f64, u8)> = match (pads, chord) {
        (Some(pads), _) => [0, 2, 0]
            .iter()
            .enumerate()
            .filter_map(|(step, pad)| {
                let start = step as f64 * beat / 2.0;
                Some((start, start + beat / 2.0, *pads.get(*pad)?))
            })
            .collect(),
        (None, true) => [60, 64, 67].map(|pitch| (0.0, 2.0 * beat, pitch)).into(),
        (None, false) => vec![(0.0, beat, 60)],
    };
    let mut events: Vec<_> = notes
        .into_iter()
        .flat_map(|(start, end, pitch)| [(start, pitch, VELOCITY), (end, pitch, 0)])
        .collect();
    // The end of a note comes before the start of the next one.
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
    events
}

impl Controller {
    /// The try that runs, or `None`.
    pub fn trying(&self) -> Option<&Try> {
        self.trying.as_ref()
    }

    /// Tell if the sound of the try has no samples: it is silent.
    pub fn try_is_silent(&self) -> bool {
        let track = self
            .trying
            .as_ref()
            .and_then(|t| self.project.track(t.track));
        track.is_some_and(|t| match &t.instrument {
            Some(i) => {
                matches!(i.kind, InstrumentKind::Sampler | InstrumentKind::Drums)
                    && i.samples.iter().all(Option::is_none)
                    && i.zones.is_empty()
            }
            None => true,
        })
    }

    /// Tell if a preset ID belongs to an instrument. An effect has no try.
    pub fn is_instrument_preset(&self, device: &str) -> bool {
        matches!(self.preset_item(device), Ok(BrowserItem::Instrument(_)))
    }

    /// The project without the try: a save, an autosave and the unsaved mark use it.
    pub(super) fn saved_project(&self) -> &Project {
        self.trying
            .as_ref()
            .map_or(&self.project, |t| &t.base.project)
    }

    /// The project from before the try, for a change of all project states.
    pub(super) fn project_before_try(&mut self) -> Option<&mut Project> {
        self.trying.as_mut().map(|t| &mut t.base.project)
    }

    /// Play a sound at a place. A try at the same place gets the new sound, a
    /// try at another place ends first. The undo history does not change.
    ///
    /// # Errors
    ///
    /// Gives a message during a recording, for an item that is no sound, and if the
    /// sound does not load. Then the last sound of the try stays, or nothing changes.
    /// A sample loads after this call: [`Controller::take_try_problem`] has its message.
    pub fn try_sound(&mut self, request: TryRequest) -> Result<(), String> {
        self.try_loads.waiting = None;
        if self.records_now() {
            return Err("Stop the recording to try sounds.".into());
        }
        match &request.sound {
            TrySound::Default | TrySound::Item(BrowserItem::Instrument(_)) => {}
            TrySound::Item(BrowserItem::Track(_) | BrowserItem::Kit(_)) => {}
            TrySound::Item(BrowserItem::Preset { device, .. })
                if self.is_instrument_preset(device) => {}
            TrySound::Item(BrowserItem::Sample(path))
                if self.sample_place(request.place).is_some() =>
            {
                if crate::midi_file::is_midi_file(path) {
                    let name = &request.name;
                    return Err(format!("{name} is a MIDI file. It has no sound to try."));
                }
            }
            TrySound::Item(item) => {
                return Err(format!("{} is no instrument.", self.item_name(item)));
            }
        }
        self.leave_reference("a try");
        if self.trying.as_ref().is_some_and(|t| t.request == request) {
            // The track has the sound: only the phrase plays again.
            self.end_phrase();
            self.start_phrase(true);
            return Ok(());
        }
        let same = |t: &Try| {
            t.request.view == request.view
                && place_track(t.request.place) == place_track(request.place)
        };
        if !self.trying.as_ref().is_some_and(same) {
            self.drop_try();
        }
        if matches!(request.sound, TrySound::Item(BrowserItem::Sample(_))) {
            self.load_try(request);
            return Ok(());
        }
        self.place_try(request, None)
    }

    /// Give the track and the index of the sample that a try at `place` replaces: a
    /// pad of a drum machine, or the sample of the Sampler. `None` for other places.
    pub fn sample_place(&self, place: Place) -> Option<(TrackId, usize)> {
        let kind = |track| Some(self.project.track(track)?.instrument.as_ref()?.kind);
        match place {
            Place::Pad(track, pad) if pad < PADS => {
                (kind(track) == Some(InstrumentKind::Drums)).then_some((track, pad))
            }
            Place::Replace(Owner::Instrument(track)) => {
                (kind(track) == Some(InstrumentKind::Sampler)).then_some((track, 0))
            }
            _ => None,
        }
    }

    /// Tell if a sample loads for a try.
    pub fn try_loads(&self) -> bool {
        self.try_loads.waiting.is_some()
    }

    /// Give one time why the last sample gave no try, for example a file that is too long.
    pub fn take_try_problem(&mut self) -> Option<String> {
        self.try_loads.problem.take()
    }

    /// Load the sample of `request`. [`Controller::finish_try_load`] goes on with it.
    fn load_try(&mut self, request: TryRequest) {
        let TrySound::Item(BrowserItem::Sample(path)) = &request.sound else {
            return;
        };
        let known = self.trying.as_ref().and_then(Try::sample);
        // The worker measures the old sample one time, with the first new one.
        let before = match (known, self.sample_place(request.place)) {
            (None, Some((track, index))) => self.sample_of(track, index),
            _ => None,
        };
        let before = before.map(|sample| Arc::clone(&sample.buffer));
        let path = path.clone();
        self.try_loads.ticket += 1;
        let ticket = self.try_loads.ticket;
        self.try_loads.waiting = Some(TryLoad { ticket, request });
        self.try_loads.problem = None;
        let rate = self.import_rate();
        self.importer
            .start(path, ImportKind::Try { ticket, before }, rate);
    }

    /// The sample `index` of the instrument of a track, or `None`.
    fn sample_of(&self, track: TrackId, index: usize) -> Option<&SamplerSample> {
        self.project
            .track(track)?
            .instrument
            .as_ref()?
            .sample(index)
    }

    /// Put a sample that is in memory now into the song, if it is the newest request.
    /// `levels` are the levels of the sample and of the one that it replaces.
    pub(super) fn finish_try_load(
        &mut self,
        ticket: u64,
        result: Result<ImportedAudio, ImportError>,
        levels: (Option<PreviewLevel>, Option<PreviewLevel>),
    ) {
        let Some(TryLoad { request, .. }) = self.try_loads.waiting.take_if(|l| l.ticket == ticket)
        else {
            return;
        };
        let name = request.name.clone();
        let done = match result {
            Err(error) => Err(format!("Cannot load {name}: {error}.")),
            Ok(_) if self.records_now() => Err("Stop the recording to try sounds.".into()),
            Ok(audio) => match audio.source {
                ImportedSource::Stream(_) => {
                    Err(format!("{name} is too long to try: it streams from disk."))
                }
                ImportedSource::Memory(_) if audio.sample_rate != self.import_rate() => {
                    // The output got another sample rate during the load.
                    self.load_try(request);
                    Ok(())
                }
                ImportedSource::Memory(buffer) => {
                    // The try has the place of a preview that still plays.
                    if self.preview_file().is_some() {
                        self.stop_preview();
                    }
                    self.place_try(request, Some((buffer, levels.0, levels.1)))
                }
            },
        };
        self.try_loads.problem = done.err();
    }

    /// Put the sound of `request` into the song: `sample` for a sample, else the item.
    fn place_try(
        &mut self,
        request: TryRequest,
        sample: Option<LoadedSample>,
    ) -> Result<(), String> {
        self.end_phrase();
        let last = self.trying.take();
        let keys = self.keys.track;
        let (project, names) = (self.project.clone(), self.preset_names.clone());
        let base = match &last {
            // Each sound starts from the project before the try.
            Some(last) => {
                let before = last.base.project.clone();
                self.put_project(before, &last.base, Some(last.track), Some(&request));
                self.preset_names.clone_from(&last.base.preset_names);
                last.base.clone()
            }
            None => self.base_of_try(request.place),
        };
        // The facts come from the project before the try.
        let facts = sample.as_ref().and_then(|(_, level, before)| {
            let known = last.as_ref().and_then(Try::sample);
            let before = known.map_or(*before, |s| s.before_level);
            self.tried_sample(request.place, (*level, before))
        });
        match self.put_try(&request, sample.map(|(buffer, ..)| buffer)) {
            Ok((track, texts, unlearned)) => {
                self.trying = Some(Try {
                    request,
                    track,
                    adds: base.project.track(track).is_none(),
                    texts,
                    base,
                    unlearned,
                    sample: facts,
                });
                self.start_phrase(false);
                Ok(())
            }
            Err(message) => {
                self.put_project(project, &base, last.as_ref().map(|t| t.track), None);
                self.preset_names = names;
                self.keys.track = keys;
                self.trying = last;
                self.rebuild_graph();
                Err(message)
            }
        }
    }

    /// Give the facts of a sample at `place` from the project before the try. `levels`
    /// are the levels of the new and of the old sample.
    fn tried_sample(
        &self,
        place: Place,
        levels: (Option<PreviewLevel>, Option<PreviewLevel>),
    ) -> Option<TriedSample> {
        let target @ (track, index) = self.sample_place(place)?;
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        let loudness = |level: Option<PreviewLevel>| level.and_then(|l| l.loudness);
        let (new, old) = (loudness(levels.0), loudness(levels.1));
        let before = before_text(instrument, index);
        Some(TriedSample {
            place: match place {
                Place::Pad(..) => self.chain_name(ChainRef::Pad(track, index)),
                _ => format!("the Sampler of {}", self.track_name(track)),
            },
            // A synthesized voice has a sample in memory that nobody hears.
            louder_db: new
                .zip(old)
                .filter(|_| plays_sample(instrument, index))
                .map(|(new, old)| new - old),
            before,
            target,
            before_level: levels.1,
        })
    }

    /// Give the state of now for a try at `place`.
    fn base_of_try(&mut self, place: Place) -> Base {
        let track = place_track(place).and_then(|id| self.project.track(id));
        let instrument = track.and_then(|t| t.instrument.as_ref());
        if instrument.is_some_and(|i| i.plugin.is_some()) {
            // The old plugin comes back with its current state.
            self.store_plugin_states();
        }
        Base {
            project: self.project.clone(),
            preset_names: self.preset_names.clone(),
            keys: self.keys.track,
        }
    }

    /// Put a tried sample at its place. Only the file changes: a pad with a synthesized
    /// voice also gets the voice "Sample". Give the texts of the undo step.
    fn put_sample(
        &mut self,
        request: &TryRequest,
        buffer: Arc<AudioBuffer>,
    ) -> Result<(String, String), String> {
        let TrySound::Item(BrowserItem::Sample(path)) = &request.sound else {
            return Err("The sound is no sample.".into());
        };
        let facts = self.tried_sample(request.place, (None, None));
        let TriedSample { place, target, .. } = facts.ok_or("The place takes no sample now.")?;
        let track = self.project.track_mut(target.0);
        let instrument = track
            .and_then(|t| t.instrument.as_mut())
            .ok_or("The track has no instrument.")?;
        let sample = SamplerSample {
            buffer,
            file: Some(path.clone()),
            warp: None,
            render: None,
        };
        instrument.set_sample(target.1, Some(sample));
        sample_voice(instrument, target.1);
        self.rebuild_graph();
        let name = &request.name;
        Ok((
            format!("Sample {name} on {place}"),
            format!("{name} is on {place}"),
        ))
    }

    /// Put the sound of `request` (`sample` for a sample) into the project. Give its
    /// track, the texts of the
    /// undo step and the MIDI learn connections of the old instrument. The undo
    /// history, the connections and the agent marks stay as they are.
    fn put_try(
        &mut self,
        request: &TryRequest,
        sample: Option<Arc<AudioBuffer>>,
    ) -> Result<Placed, String> {
        let is_sample = sample.is_some();
        let old: Vec<TrackId> = self.project.tracks().iter().map(|t| t.id).collect();
        let revision = self.project.revision();
        let history = std::mem::take(&mut self.history);
        let marks = std::mem::take(&mut self.agent_marks);
        let map = self.learn.map.clone();
        let result = match (&request.sound, sample) {
            (_, Some(buffer)) => self.put_sample(request, buffer),
            (TrySound::Default, None) => {
                let after = place_track(request.place);
                let place = self.place_next_to(after).map(|p| self.place_text(&p));
                self.add_default_midi_track(after).and_then(|id| {
                    let name = self.project.track(id).map_or("", |t| t.name.as_str());
                    Ok(("Add MIDI track".into(), format!("{name} added {}", place?)))
                })
            }
            (TrySound::Item(item), None) => {
                let plan = self.plan_item_drop(item, request.place);
                plan.and_then(|plan| {
                    self.put_item(item, request.place)?;
                    Ok((plan.doing, plan.done))
                })
            }
        };
        self.history = history;
        self.agent_marks = marks;
        let kept = std::mem::replace(&mut self.learn.map, map);
        let texts = result?;
        let targets = self.learn.map.iter().map(|(_, target)| *target);
        let unlearned = targets
            .filter(|target| !kept.iter().any(|(_, t)| t == target))
            .collect();
        let new = self.project.tracks().iter().map(|t| t.id);
        let track = new
            .into_iter()
            .find(|id| !old.contains(id))
            .or_else(|| place_track(request.place))
            .ok_or("The sound has no track.")?;
        if self.project.revision() == revision {
            // The track had this sound already: the engine still has the last one.
            self.rebuild_graph();
        }
        // A sample leaves the keys to the track that the person selected.
        if !is_sample {
            // An audio track does not take the keys.
            let _ = self.set_keys_track(track);
        }
        Ok((track, texts, unlearned))
    }

    /// Put `project` in the place of the project of a try. The arm, the monitor and
    /// the transport settings stay. The plugins of the try stop, and the next graph
    /// starts them with the state of its project. The caller sends the graph.
    ///
    /// `track` is the track of the try, `next` the request of the next sound.
    fn put_project(
        &mut self,
        mut project: Project,
        base: &Base,
        track: Option<TrackId>,
        next: Option<&TryRequest>,
    ) {
        // A preset loads into the plugin that runs: a new instance is slow.
        let stays = track.zip(next).and_then(|(track, next)| match &next.sound {
            TrySound::Item(BrowserItem::Preset { device, .. }) => {
                let owner = Owner::Instrument(track);
                (self.preset_id(owner).as_ref() == Some(device)).then_some(owner)
            }
            _ => None,
        });
        for (owner, _) in self.plugin_list() {
            if Some(owner) != stays && is_tried(base, track, owner) {
                self.plugins.retire(owner);
                self.plugin_edits.retain(|(edited, _), _| *edited != owner);
            }
        }
        project.transport = self.project.transport;
        for (id, armed, monitor) in self.track_flags() {
            // Each change of a track is a new revision: change only what is different.
            if project
                .track(id)
                .is_some_and(|t| (t.armed, t.monitor) != (armed, monitor))
                && let Some(track) = project.track_mut(id)
            {
                (track.armed, track.monitor) = (armed, monitor);
            }
        }
        self.project = project;
    }

    /// Keep the sound of the try as one undo step. Give what the person kept, or
    /// `None` if no try runs.
    pub fn keep_try(&mut self) -> Option<Kept> {
        self.try_loads.waiting = None;
        let tried = self.trying.take()?;
        if self.project.revision() != tried.base.project.revision() {
            self.history
                .record(&tried.texts.0, None, &tried.base.project);
            if tried.adds {
                // The number of the new track can be that of a track whose add was undone.
                self.forget_note_tracks(&[tried.track]);
            }
            self.notes_after_step();
            self.person_edit();
            self.project.touch();
        }
        let gone = |target: &LearnTarget| tried.unlearned.contains(target);
        self.learn.map.retain(|(_, target)| !gone(target));
        Some(Kept {
            request: tried.request,
            track: tried.track,
            adds: tried.adds,
            done: tried.texts.1,
        })
    }

    /// Keep the sound of the try before another edit of the person, and tell it.
    pub(super) fn keep_try_for_edit(&mut self) {
        if let Some(kept) = self.keep_try() {
            let text = format!(
                "{}. The edit after it keeps the sound that you tried. Undo takes it back.",
                kept.done
            );
            self.notice(NoticeKind::Info, text);
        }
    }

    /// End the try and put back the project from before it. The undo history, the
    /// keys track and the preset names are as before. Gives `false` if no try runs.
    pub fn drop_try(&mut self) -> bool {
        self.try_loads.waiting = None;
        let Some(tried) = self.trying.take() else {
            return false;
        };
        self.end_phrase();
        if tried.adds {
            // A later track can get the number of this track.
            self.record.forget_captured(tried.track);
        }
        let before = tried.base.project.clone();
        self.put_project(before, &tried.base, Some(tried.track), None);
        self.preset_names = tried.base.preset_names;
        if tried.sample.is_none() && self.keys.track == Some(tried.track) {
            self.keys.track = tried.base.keys;
        }
        if let Some((track, index)) = tried.sample.map(|s| s.target) {
            self.reload_at_rate(track, index);
        }
        self.rebuild_graph();
        self.sync_plugin_kits();
        true
    }

    /// Load a sample again if the output got another sample rate during its try.
    fn reload_at_rate(&mut self, track: TrackId, index: usize) {
        let rate = self.import_rate();
        let sample = self.sample_of(track, index);
        let wrong = sample.filter(|s| s.buffer.frames() > 0 && s.buffer.sample_rate() != rate);
        if let Some(file) = wrong.and_then(|s| s.file.clone()) {
            self.importer
                .start(file, ImportKind::ReloadSample(track, index), rate);
        }
    }

    /// End the try of a sample before another file goes to the same place, for example
    /// with a double-click: the person chose the other one.
    pub(super) fn end_try_of_sample(&mut self, track: TrackId, index: usize) {
        self.try_loads.waiting = None;
        let target = self.trying.as_ref().and_then(Try::sample).map(|s| s.target);
        if target == Some((track, index)) {
            self.drop_try();
        }
    }

    /// End the try for "Undo". Give its name, or `None` if no try runs.
    pub(super) fn undo_try(&mut self) -> Option<String> {
        let label = self.trying.as_ref().map(|t| t.texts.0.clone());
        self.drop_try().then_some(label).flatten()
    }

    /// End the try because of another act (a save, an export, a recording, an
    /// agent), and tell it.
    pub fn stop_try(&mut self) {
        let name = self.trying.as_ref().map(|t| t.request.name.clone());
        if self.drop_try()
            && let Some(name) = name
        {
            self.notice(
                NoticeKind::Info,
                format!("The try of {name} ended. The song is as before it."),
            );
        }
    }

    /// Forget the try without its old project: another project is open.
    pub(super) fn forget_try(&mut self) {
        self.end_phrase();
        self.trying = None;
    }

    /// End the try before `item` goes to `place`: the person chose another sound. An
    /// effect or a sample for another place is an edit that keeps the try, and so is an
    /// item for the track of the try.
    pub fn end_try_before(&mut self, item: &BrowserItem, place: Place) {
        if matches!(item, BrowserItem::Sample(_))
            && let Some((track, index)) = self.sample_place(place)
        {
            self.end_try_of_sample(track, index);
            return;
        }
        let sound = match item {
            BrowserItem::Preset { device, .. } => self.is_instrument_preset(device),
            BrowserItem::Instrument(_) | BrowserItem::Track(_) | BrowserItem::Kit(_) => true,
            BrowserItem::Effect(_) | BrowserItem::Sample(_) | BrowserItem::Wavetable(_) => false,
        };
        let on_try =
            (self.trying.as_ref()).is_some_and(|t| t.adds && place_track(place) == Some(t.track));
        if sound && !on_try {
            self.drop_try();
        }
    }

    /// Tell if a parameter change of the plugin `owner` belongs to the try.
    pub(super) fn is_tried_plugin(&self, owner: Owner) -> bool {
        self.trying
            .as_ref()
            .is_some_and(|t| is_tried(&t.base, Some(t.track), owner))
    }

    /// Tell if something records now, or waits for its start.
    fn records_now(&self) -> bool {
        let records = |lane: &sounder_engine::LaneStatus| {
            lane.recording.is_some() || matches!(lane.queued, Some(Queued::Record(_)))
        };
        self.is_arrangement_recording()
            || self.overdub()
            || self.clip_overdub().is_some()
            || self.session.values().any(records)
    }

    // --- The phrase ---

    /// Start the phrase of the try. A drum machine waits for its samples. A sample plays
    /// one hit, and `again` tells that the person asks for it: else the pattern plays the
    /// sample while the transport plays.
    fn start_phrase(&mut self, again: bool) {
        let Some(tried) = &self.trying else {
            return;
        };
        let track = tried.track;
        let plays = self
            .project
            .track(track)
            .is_some_and(|t| t.instrument.is_some());
        let hit = tried.sample.as_ref().map(|s| s.target.1);
        if hit.is_some() && self.settings.playing && !again {
            if let TrySound::Item(item) = &tried.request.sound {
                let item = item.clone();
                self.note_heard(item);
            }
            return;
        }
        if plays {
            let pads = self.pad_notes(track);
            let beat = 60.0 / self.settings.tempo.max(1.0);
            // The pad of a tried sample plays alone.
            let notes = match hit.and_then(|pad| pads.as_ref()?.get(pad).copied()) {
                Some(note) => vec![(0.0, note, VELOCITY), (beat, note, 0)],
                None => {
                    let pads = pads.as_ref().map(<[u8; _]>::as_slice);
                    phrase_notes(pads, tried.request.chord, beat)
                }
            };
            self.phrase = Some(Phrase {
                track,
                notes,
                sent: 0,
                // A tried sample is in memory.
                start: hit.map(|_| Instant::now()),
                asked: Instant::now(),
            });
            if let TrySound::Item(item) = &tried.request.sound
                && !self.try_is_silent()
            {
                let item = item.clone();
                self.note_heard(item);
            }
        }
        self.phrase_tick();
    }

    /// Send the notes of the phrase whose time came.
    pub(super) fn phrase_tick(&mut self) {
        let Some(mut phrase) = self.phrase.take() else {
            return;
        };
        let samples = self.project.track(phrase.track);
        let samples = samples
            .and_then(|t| t.instrument.as_ref())
            .map(|i| &i.samples);
        let loads = samples.is_some_and(|samples| {
            let mut samples = samples.iter().flatten();
            samples.any(|s| s.file.is_some() && s.buffer.frames() == 0)
        });
        if phrase.start.is_none() && (!loads || phrase.asked.elapsed() > SAMPLE_WAIT) {
            phrase.start = Some(Instant::now());
        }
        let Some(start) = phrase.start else {
            self.phrase = Some(phrase);
            return;
        };
        let now = start.elapsed().as_secs_f64();
        while let Some(&(at, pitch, velocity)) = phrase.notes.get(phrase.sent)
            && at <= now
        {
            self.preview_note(phrase.track, pitch, velocity);
            phrase.sent += 1;
        }
        if phrase.sent < phrase.notes.len() {
            self.phrase = Some(phrase);
        }
    }

    /// End the phrase and each of its notes that sounds.
    fn end_phrase(&mut self) {
        let Some(phrase) = self.phrase.take() else {
            return;
        };
        let (sent, rest) = phrase.notes.split_at(phrase.sent);
        for &(_, pitch, velocity) in rest {
            // A note whose end did not go out: its start did, if it is in `sent`.
            if velocity == 0 && sent.iter().any(|&(_, p, v)| p == pitch && v > 0) {
                self.preview_note(phrase.track, pitch, 0);
            }
        }
    }
}

/// Tell if an instrument plays its sample `index`: a sampler, or a pad with the voice
/// "Sample".
fn plays_sample(instrument: &InstrumentModel, index: usize) -> bool {
    let voice = instrument.params.get(pad_param(index, VOICE));
    instrument.kind != InstrumentKind::Drums
        || voice.is_some_and(|v| Voice::from_value(*v) == Voice::Sample)
}

/// Give what the sample `index` of an instrument plays, for people.
fn before_text(instrument: &InstrumentModel, index: usize) -> String {
    if !plays_sample(instrument, index) {
        let voice = instrument.params.get(pad_param(index, VOICE));
        let voice = Voice::from_value(voice.copied().unwrap_or(0.0));
        return format!("the voice {}", VOICE_NAMES[voice.value() as usize]);
    }
    let file = instrument.sample(index).and_then(|s| s.file.as_ref());
    match file.and_then(|f| f.file_stem()) {
        Some(name) => name.to_string_lossy().into_owned(),
        None if instrument.sample(index).is_some() => "the old sample".into(),
        None if instrument.kind == InstrumentKind::Drums => "the empty pad".into(),
        None => "the empty Sampler".into(),
    }
}

/// Tell if the plugin `owner` belongs to a try: the instrument of its `track`, or a
/// plugin that the project before the try does not have.
fn is_tried(base: &Base, track: Option<TrackId>, owner: Owner) -> bool {
    match owner {
        Owner::Instrument(id) => Some(id) == track || base.project.track(id).is_none(),
        Owner::Device(id) => base.project.device(id).is_none(),
        Owner::Chain(id) => base.project.chain_instrument(id).is_none(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use sounder_dsp::drums::{LEVEL, TUNE};
    use sounder_io::export::{FileType, WavFormat};

    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use crate::project_io::{ExportContent, ExportRange, ExportRequest};

    fn preset(device: &str, file: &str) -> BrowserItem {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("presets");
        BrowserItem::Preset {
            device: device.into(),
            path: root.join(device).join(format!("{file}.sounderpreset")),
        }
    }

    fn synth2(file: &str) -> BrowserItem {
        preset("builtin.synth2", file)
    }

    fn request(item: BrowserItem, place: Place) -> TryRequest {
        TryRequest {
            sound: TrySound::Item(item),
            name: "Test sound".into(),
            place,
            view: TryView::Window,
            chord: false,
        }
    }

    fn builtin(kind: InstrumentKind) -> InstrumentChoice {
        InstrumentChoice::Builtin(kind)
    }

    /// A saved project with a Synth v2 track, one undone edit and its redo step.
    fn song() -> (Controller, TrackId) {
        let mut c = offline_controller();
        c.new_project();
        let synth = NewTrack::Midi(Some(builtin(InstrumentKind::Synth2)));
        let track = c.add_track(synth, None).unwrap();
        c.rename_track(track, "Bass").unwrap();
        c.rename_track(track, "Lead").unwrap();
        c.undo().unwrap();
        c.set_project_file(None);
        assert!(!c.is_dirty());
        (c, track)
    }

    /// The things that a dropped try must leave equal.
    fn state(c: &mut Controller) -> (String, usize, Vec<String>, Option<TrackId>, bool) {
        let redo = c.redo_label().map(str::to_owned).into_iter();
        let labels = c.undo_label().map(str::to_owned).into_iter().chain(redo);
        let labels = labels.collect();
        let dirty = c.is_dirty();
        let text = c.project_file_text();
        (text, c.history_depth(), labels, c.keys_track(), dirty)
    }

    /// The pitches that still sound after the commands to the engine.
    fn held(c: &Controller) -> Vec<String> {
        let mut held: Vec<String> = Vec::new();
        for text in c.sent.iter().filter(|t| t.starts_with("TrackNote(")) {
            let (note, velocity) = text.rsplit_once(", ").unwrap();
            held.retain(|n| n != note);
            if velocity != "0)" {
                held.push(note.to_owned());
            }
        }
        held
    }

    fn notes(c: &Controller) -> usize {
        let sent = c.sent.iter();
        sent.filter(|t| t.starts_with("TrackNote(")).count()
    }

    #[test]
    fn a_try_that_ends_with_esc_leaves_the_project_and_the_undo_history_equal() {
        let (mut c, track) = song();
        let before = state(&mut c);
        let instrument = Owner::Instrument(track);
        for place in [
            Place::After(track),
            Place::Replace(instrument),
            Place::NewTrack,
        ] {
            c.try_sound(request(synth2("Air pad"), place)).unwrap();
            assert_ne!(c.project().revision(), c.saved_project().revision());
            let tried = c.trying().unwrap();
            assert_eq!(tried.adds(), !matches!(place, Place::Replace(_)));
            assert_eq!(c.keys_track(), Some(tried.track()));
            assert!(!held(&c).is_empty(), "the phrase plays");
            assert!(c.drop_try());
            assert_eq!(state(&mut c), before, "{place:?}");
            assert_eq!(c.preset_name(instrument), None);
            assert!(held(&c).is_empty(), "a note stays: {:?}", held(&c));
        }
        assert!(!c.drop_try());
        // The redo step still works.
        c.redo().unwrap();
        assert_eq!(c.project().track(track).unwrap().name, "Lead");
    }

    #[test]
    fn a_try_with_three_sounds_then_enter_is_one_undo_step() {
        let (mut c, track) = song();
        let (text, depth, ..) = state(&mut c);
        let place = Place::After(track);
        let sampler = BrowserItem::Instrument(builtin(InstrumentKind::Sampler));
        for item in [synth2("Air pad"), sampler, synth2("Acid line")] {
            c.try_sound(request(item, place)).unwrap();
            assert_eq!(c.project().tracks().len(), 2, "one track for all sounds");
            assert_eq!(c.history_depth(), depth);
        }
        let kept = c.keep_try().unwrap();
        assert!(kept.adds && c.trying().is_none());
        assert_eq!(
            c.preset_name(Owner::Instrument(kept.track)),
            Some("Acid line")
        );
        assert_eq!(c.history_depth(), depth + 1);
        assert!(c.is_dirty());
        // The result is the one of a direct choice.
        let tried = c.project_file_text();
        c.undo().unwrap();
        assert_eq!(c.project_file_text(), text);
        c.use_item(&synth2("Acid line"), place).unwrap();
        assert_eq!(c.project_file_text(), tried);
    }

    /// B-1: a row of previews keeps the sound from before the first one.
    #[test]
    fn five_previews_then_esc_or_enter_leave_no_step_or_one() {
        let (mut c, track) = song();
        let before = state(&mut c);
        let place = Place::Replace(Owner::Instrument(track));
        let names = [
            "Air pad",
            "Acid line",
            "Analog bass",
            "Arp saw",
            "Bell keys",
        ];
        let preview = |c: &mut Controller| {
            for name in names {
                c.try_sound(request(synth2(name), place)).unwrap();
            }
        };
        preview(&mut c);
        c.drop_try();
        assert_eq!(state(&mut c), before);
        preview(&mut c);
        c.keep_try().unwrap();
        assert_eq!(c.history_depth(), before.1 + 1);
        assert_eq!(c.preset_name(Owner::Instrument(track)), Some("Bell keys"));
        c.undo().unwrap();
        assert_eq!(c.project_file_text(), before.0);
    }

    #[test]
    fn a_save_and_an_autosave_never_hold_a_try() {
        let dir = std::env::temp_dir().join(format!("sounder-test-try-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut c, track) = song();
        let before = c.project_file_text();
        let try_it = |c: &mut Controller| {
            c.try_sound(request(synth2("Air pad"), Place::After(track)))
                .unwrap();
            assert_eq!(c.project().tracks().len(), 2);
        };
        try_it(&mut c);
        assert!(!c.is_dirty(), "a try is no unsaved change");
        assert_eq!(c.project_file_text(), before);
        let path = c.save_project(Some(dir.join("song"))).unwrap();
        assert!(c.trying().is_none());
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("Air pad"), "the file has the try");
        // The stop of the program during a try, with an unsaved edit before it.
        c.rename_track(track, "Edited").unwrap();
        try_it(&mut c);
        c.autosave_now();
        let autosave = crate::project_io::autosave_path(Some(&path));
        let saved = std::fs::read_to_string(&autosave).unwrap();
        assert!(saved.contains("Edited") && !saved.contains("Air pad"));
        c.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_and_redo_end_the_try() {
        let (mut c, track) = song();
        let before = state(&mut c);
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        c.undo().unwrap();
        assert_eq!(state(&mut c), before, "the undo takes back only the try");
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        c.redo().unwrap();
        assert_eq!(c.project().tracks().len(), 1);
        assert_eq!(c.project().track(track).unwrap().name, "Lead");
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        c.step_history(-1);
        assert_eq!(state(&mut c), before);
    }

    /// Another edit must not lose the sound, and must not hide it in its own step.
    #[test]
    fn an_edit_during_a_try_keeps_the_sound_as_its_own_step() {
        let (mut c, track) = song();
        let depth = c.history_depth();
        let place = Place::Replace(Owner::Instrument(track));
        c.try_sound(request(synth2("Air pad"), place)).unwrap();
        c.rename_track(track, "Pad").unwrap();
        assert!(c.trying().is_none());
        assert_eq!(c.history_depth(), depth + 2);
        c.undo().unwrap();
        assert_eq!(c.preset_name(Owner::Instrument(track)), Some("Air pad"));
        c.undo().unwrap();
        // An edit of several parts is one step after the step of the try.
        c.try_sound(request(synth2("Air pad"), place)).unwrap();
        let eq = crate::controller::DeviceChoice::Builtin(sounder_model::DeviceKind::Eq);
        c.use_item(&BrowserItem::Effect(eq), Place::Track(track))
            .unwrap();
        assert_eq!(c.history_depth(), depth + 2);
    }

    #[test]
    fn a_recording_and_a_try_do_not_run_together() {
        let (mut c, track) = song();
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        c.set_overdub(true);
        assert!(c.trying().is_none(), "the recording ends the try");
        let error = c.try_sound(request(synth2("Air pad"), Place::After(track)));
        assert_eq!(error.unwrap_err(), "Stop the recording to try sounds.");
        assert_eq!(c.project().tracks().len(), 1);
    }

    #[test]
    fn a_render_and_an_export_start_without_the_try() {
        let (mut c, track) = song();
        c.insert_timeline_midi_clip(track, 0.0, 3_840.0).unwrap();
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        // The offline controller can refuse the render: the try ends before it.
        let _ = c.freeze_all_midi();
        assert!(c.trying().is_none());
        assert_eq!(c.project().tracks().len(), 1);
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        let dir = std::env::temp_dir().join(format!("sounder-test-try-x-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        c.start_export(ExportRequest {
            path: dir.join("mix.wav"),
            file_type: FileType::Wav,
            format: WavFormat::Int24,
            dither: false,
            range: ExportRange::Bars(1, 2),
            tail_seconds: 0.0,
            content: ExportContent::default(),
            mp3: Default::default(),
            target: None,
        })
        .unwrap();
        assert!(c.trying().is_none());
        assert_eq!(c.project().tracks().len(), 1);
        c.cancel_export();
        while c.export_progress().is_some() {
            std::thread::sleep(Duration::from_millis(5));
            c.tick();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_project_forgets_the_try() {
        let (mut c, track) = song();
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        c.new_project();
        assert!(c.trying().is_none());
        assert!(held(&c).is_empty());
        assert!(!c.drop_try(), "the old project does not come back");
    }

    #[test]
    fn a_sound_that_does_not_load_changes_nothing() {
        let (mut c, track) = song();
        let before = state(&mut c);
        let place = Place::After(track);
        let missing = || BrowserItem::Instrument(InstrumentChoice::Plugin("org.none".into()));
        c.try_sound(request(missing(), place)).unwrap_err();
        c.try_sound(request(synth2("No such file"), place))
            .unwrap_err();
        c.try_sound(request(preset("builtin.reverb", "Hall"), place))
            .unwrap_err();
        let wave = BrowserItem::Sample(PathBuf::from("/no.wav"));
        c.try_sound(request(wave, place)).unwrap_err();
        assert!(c.trying().is_none());
        assert_eq!(state(&mut c), before);
        // The sound before the one that fails stays.
        c.try_sound(request(synth2("Air pad"), place)).unwrap();
        c.try_sound(request(missing(), place)).unwrap_err();
        let tried = c.trying().unwrap().track();
        assert_eq!(c.preset_name(Owner::Instrument(tried)), Some("Air pad"));
        c.drop_try();
        assert_eq!(state(&mut c), before);
    }

    /// A try at another place, or of the other view, starts from the song.
    #[test]
    fn a_try_at_another_place_ends_the_first_one() {
        let (mut c, track) = song();
        let before = state(&mut c);
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        let place = Place::Replace(Owner::Instrument(track));
        let mut other = request(synth2("Acid line"), place);
        other.view = TryView::Browser;
        c.try_sound(other).unwrap();
        assert_eq!(c.project().tracks().len(), 1);
        c.drop_try();
        assert_eq!(state(&mut c), before);
    }

    #[test]
    fn a_try_keeps_the_learn_connections_until_the_choice() {
        let (mut c, track) = song();
        let target = LearnTarget::Instrument(track, 0);
        c.learn.map.push(((0, 20), target));
        let place = Place::Replace(Owner::Instrument(track));
        let sampler = || BrowserItem::Instrument(builtin(InstrumentKind::Sampler));
        c.try_sound(request(sampler(), place)).unwrap();
        c.drop_try();
        assert_eq!(c.learned(), [((0, 20), target)]);
        c.try_sound(request(sampler(), place)).unwrap();
        assert!(c.try_is_silent());
        c.keep_try().unwrap();
        assert!(c.learned().is_empty());
    }

    #[test]
    fn a_plugin_try_gives_the_old_plugin_back() {
        let (mut c, _) = song();
        crate::controller::register_builtin_synths();
        let empty = std::env::temp_dir().join(format!("sounder-try-{}", std::process::id()));
        let scanner = sounder_plugin::Scanner::InProcess;
        c.set_plugin_catalog(sounder_plugin::catalog::scan(
            &[empty],
            &scanner,
            None,
            false,
        ));
        let mono = InstrumentChoice::Plugin(sounder_mono::ID.into());
        let track = c.add_track(NewTrack::Midi(Some(mono)), None).unwrap();
        c.set_instrument_param(track, 0, 0.25).unwrap();
        c.store_plugin_states();
        let before = state(&mut c);
        let place = Place::Replace(Owner::Instrument(track));
        let fm6 = InstrumentChoice::Plugin(sounder_fm6::ID.into());
        c.try_sound(request(BrowserItem::Instrument(fm6), place))
            .unwrap();
        c.drop_try();
        assert_eq!(state(&mut c), before);
        // The state of the plugin that runs is the old one, too.
        c.store_plugin_states();
        assert_eq!(c.project_file_text(), before.0);
    }

    #[test]
    fn the_phrase_of_a_kit_waits_for_its_samples() {
        let (mut c, track) = song();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let kits = std::fs::read_dir(root.join("demo/kits")).unwrap();
        let kit = kits
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "sounderkit"))
            .unwrap();
        c.try_sound(request(BrowserItem::Kit(kit), Place::After(track)))
            .unwrap();
        let loads = |c: &Controller| c.phrase.as_ref().is_some_and(|p| p.start.is_none());
        assert!(!loads(&c) || notes(&c) == 0, "a note before the samples");
        let start = Instant::now();
        while c.phrase.is_some() {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the phrase hangs"
            );
            c.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(notes(&c), 6, "three hits");
        assert!(held(&c).is_empty());
        assert!(!c.try_is_silent());
        c.drop_try();
        assert_eq!(c.project().tracks().len(), 1);
    }

    #[test]
    fn a_phrase_is_one_note_a_chord_or_three_pads() {
        assert_eq!(
            phrase_notes(None, false, 0.5),
            [(0.0, 60, 100), (0.5, 60, 0)]
        );
        let chord = phrase_notes(None, true, 0.5);
        assert_eq!(chord.iter().filter(|n| n.0 == 1.0 && n.2 == 0).count(), 3);
        let pads: Vec<_> = phrase_notes(Some(&[36, 37, 38]), true, 1.0);
        let starts = pads.iter().filter(|n| n.2 > 0).map(|n| n.1);
        assert_eq!(starts.collect::<Vec<_>>(), [36, 38, 36]);
        assert_eq!(pads[1], (0.5, 36, 0), "the end comes before the next start");
    }

    // --- Samples (phase 192) ---

    /// A folder with short tones that goes away at the end of the test.
    struct Tones(PathBuf);

    impl Tones {
        /// Write `count` tones of 0.1 s, `hit_0` to `hit_<count - 1>`: each one is 1 dB
        /// louder than the one before.
        fn new(name: &str, count: usize) -> Self {
            let dir = format!("sounder-test-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let tones = Self(dir);
            for n in 0..count {
                let level = 0.02 * 10.0_f32.powf(n as f32 / 20.0);
                let wave = (0..4_800).map(|i| (i as f32 * 0.05).sin() * level);
                let buffer = AudioBuffer::new(48_000, vec![wave.collect()]);
                crate::audio_edit::write_wav(&tones.path(n), &buffer).unwrap();
            }
            tones
        }

        fn path(&self, n: usize) -> PathBuf {
            self.0.join(format!("hit_{n}.wav"))
        }

        /// Give the request of the browser for tone `n`.
        fn request(&self, n: usize, place: Place) -> TryRequest {
            sample_request(self.path(n), place)
        }
    }

    impl Drop for Tones {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample_request(path: PathBuf, place: Place) -> TryRequest {
        TryRequest {
            name: path.file_stem().unwrap().to_string_lossy().into_owned(),
            sound: TrySound::Item(BrowserItem::Sample(path)),
            place,
            view: TryView::Browser,
            chord: false,
        }
    }

    fn wait(c: &mut Controller) {
        assert!(c.wait_for_imports(Duration::from_secs(20)));
    }

    /// Give a song with a drum machine: pad 1 has tone 0 with its own level and tune. It
    /// has undo steps, a redo step and no unsaved change.
    fn drum_song(tones: &Tones) -> (Controller, TrackId) {
        let (mut c, _) = song();
        let drums = NewTrack::Midi(Some(builtin(InstrumentKind::Drums)));
        let track = c.add_track(drums, None).unwrap();
        c.load_sample(track, 0, tones.path(0)).unwrap();
        wait(&mut c);
        for (param, value) in [(LEVEL, -7.0), (TUNE, 3.0)] {
            c.set_instrument_param(track, pad_param(0, param), value)
                .unwrap();
        }
        c.rename_track(track, "Drums").unwrap();
        c.rename_track(track, "Redo").unwrap();
        c.undo().unwrap();
        c.set_project_file(None);
        (c, track)
    }

    fn try_it(c: &mut Controller, request: TryRequest) {
        c.try_sound(request).unwrap();
        wait(c);
    }

    /// Acceptance test 1 of phase 192, with 30 tries and the acts between them.
    #[test]
    fn tries_of_a_sample_leave_nothing_or_one_step() {
        let tones = Tones::new("try-pad", 6);
        let (mut c, track) = drum_song(&tones);
        let before = state(&mut c);
        let place = Place::Pad(track, 0);
        for round in 0..6 {
            for n in 1..6 {
                try_it(&mut c, tones.request(n, place));
                assert_eq!(c.sample_file(track, 0), Some(tones.path(n).as_path()));
                assert_eq!(c.history_depth(), before.1);
                assert!(!c.is_dirty(), "a try is no unsaved change");
                assert_eq!(c.project_file_text(), before.0, "a save has no try");
            }
            // The transport and the selected track do not end the try.
            match round {
                0 => c.play(),
                1 => c.stop(),
                2 => c.set_keys_track(TrackId(1)).unwrap(),
                _ => {}
            }
        }
        c.set_keys_track(track).unwrap();
        c.set_keys_track(before.3.unwrap()).unwrap();
        assert!(c.drop_try());
        assert_eq!(state(&mut c), before);
        for n in 1..6 {
            try_it(&mut c, tones.request(n, place));
        }
        let kept = c.keep_try().unwrap();
        assert_eq!(kept.done, format!("hit_5 is on pad 1 of {track} Drums"));
        assert_eq!(c.history_depth(), before.1 + 1);
        let label = format!("Sample hit_5 on pad 1 of {track} Drums");
        assert_eq!(c.undo_label(), Some(label.as_str()));
        assert_eq!(c.sample_file(track, 0), Some(tones.path(5).as_path()));
        let params = &c.project().track(track).unwrap().instrument.as_ref();
        let params = &params.unwrap().params;
        assert_eq!(params[pad_param(0, LEVEL)], -7.0);
        assert_eq!(params[pad_param(0, TUNE)], 3.0);
        c.undo().unwrap();
        assert_eq!(c.project_file_text(), before.0);
    }

    /// Acceptance test 2: the old sample plays until the new one is ready, and the
    /// newest request wins.
    #[test]
    fn the_old_sample_stays_until_the_newest_one_is_in_memory() {
        let tones = Tones::new("try-load", 4);
        let (mut c, track) = drum_song(&tones);
        let place = Place::Pad(track, 0);
        let old = tones.path(0);
        for n in 1..4 {
            c.try_sound(tones.request(n, place)).unwrap();
            assert!(c.try_loads() && c.trying().is_none());
            assert_eq!(c.sample_file(track, 0), Some(old.as_path()));
        }
        while let Some(done) = {
            let pending = c.importer.pending() > 0;
            std::thread::sleep(Duration::from_millis(5));
            pending.then(|| c.importer.poll())
        } {
            if let Some(done) = done {
                c.handle_import(done);
            }
            let file = c.sample_file(track, 0).unwrap();
            assert!(file == old || file == tones.path(3), "{}", file.display());
        }
        assert_eq!(c.sample_file(track, 0), Some(tones.path(3).as_path()));
        // Esc, a kept edit or an agent before the end of a load: the sample does not come.
        c.try_sound(tones.request(1, place)).unwrap();
        c.stop_try();
        assert!(!c.try_loads());
        wait(&mut c);
        assert!(c.trying().is_none());
        assert_eq!(c.sample_file(track, 0), Some(old.as_path()));
    }

    /// Acceptance test 5, and the other files without a sound.
    #[test]
    fn a_file_without_a_sound_tells_the_reason_and_the_last_try_stays() {
        let tones = Tones::new("try-reason", 2);
        let (mut c, track) = drum_song(&tones);
        let place = Place::Pad(track, 0);
        let long = tones.0.join("long.wav");
        let wave = vec![0.1; 48_000];
        crate::audio_edit::write_wav(&long, &AudioBuffer::new(48_000, vec![wave])).unwrap();
        c.set_stream_threshold(0.5);
        c.try_sound(sample_request(long.clone(), place)).unwrap();
        wait(&mut c);
        let problem = c.take_try_problem().unwrap();
        assert_eq!(problem, "long is too long to try: it streams from disk.");
        assert!(c.trying().is_none() && c.take_try_problem().is_none());
        try_it(&mut c, tones.request(1, place));
        for (path, text) in [(long, "too long"), (tones.0.join("no.wav"), "Cannot load")] {
            try_it(&mut c, sample_request(path, place));
            assert!(c.take_try_problem().unwrap().contains(text));
            assert_eq!(c.sample_file(track, 0), Some(tones.path(1).as_path()));
        }
        let midi = sample_request(tones.0.join("beat.mid"), place);
        assert!(c.try_sound(midi).unwrap_err().contains("MIDI file"));
        // Other places take no sample as a try.
        for place in [Place::Track(track), Place::Pad(track, PADS)] {
            c.try_sound(tones.request(1, place)).unwrap_err();
        }
        assert!(c.trying().is_some());
        c.set_overdub(true);
        let error = c.try_sound(tones.request(1, place)).unwrap_err();
        assert_eq!(error, "Stop the recording to try sounds.");
    }

    /// LS-8: one hit while the transport stops, nothing by itself while it plays.
    #[test]
    fn a_tried_sample_plays_one_hit_only_without_the_pattern() {
        let tones = Tones::new("try-hit", 3);
        let (mut c, track) = drum_song(&tones);
        let place = Place::Pad(track, 0);
        let play = |c: &mut Controller| {
            while c.phrase.is_some() {
                c.tick();
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        c.sent.clear();
        try_it(&mut c, tones.request(1, place));
        play(&mut c);
        assert_eq!(notes(&c), 2, "one start and one end: {:?}", c.sent);
        assert!(held(&c).is_empty());
        assert!(c.sent.iter().any(|s| s.ends_with(", 36, 100)")));
        assert_eq!(c.heard_item().unwrap().0, 1);
        c.settings.playing = true;
        c.sent.clear();
        try_it(&mut c, tones.request(2, place));
        assert_eq!(notes(&c), 0);
        assert_eq!(c.heard_item().unwrap().0, 2, "the pattern plays it");
        // Space asks for a hit.
        try_it(&mut c, tones.request(2, place));
        assert!(notes(&c) > 0);
        let transport = ["Play", "Stop", "Locate", "Seek"];
        let moves = |s: &&String| transport.iter().any(|t| s.starts_with(t));
        assert_eq!(c.sent.iter().find(moves), None);
    }

    /// The facts of the try line, and the ways back to a voice and to an empty pad.
    #[test]
    fn a_try_tells_what_it_replaces_and_the_difference_of_the_loudness() {
        let tones = Tones::new("try-facts", 5);
        let (mut c, track) = drum_song(&tones);
        for (n, db) in [(3, 3.0), (4, 4.0), (0, 0.0)] {
            try_it(&mut c, tones.request(n, Place::Pad(track, 0)));
            let sample = c.trying().unwrap().sample().unwrap();
            assert_eq!(sample.place, format!("pad 1 of {track} Drums"));
            assert_eq!(sample.before, "hit_0");
            let louder = sample.louder_db.unwrap();
            assert!((louder - db).abs() < 0.1, "{louder}");
        }
        c.drop_try();
        // Pad 2 has a synthesized voice, and pad 3 has nothing.
        let voice = pad_param(2, VOICE);
        c.set_instrument_param(track, voice, Voice::Sample.value())
            .unwrap();
        let before = c.project_file_text();
        for (pad, text) in [(1, "the voice "), (2, "the empty pad")] {
            try_it(&mut c, tones.request(1, Place::Pad(track, pad)));
            let sample = c.trying().unwrap().sample().unwrap();
            assert!(sample.before.starts_with(text), "{}", sample.before);
            assert_eq!(sample.louder_db, None);
            assert!(!c.try_is_silent());
            let instrument = c.project().track(track).unwrap().instrument.as_ref();
            assert!(plays_sample(instrument.unwrap(), pad));
            c.drop_try();
            assert_eq!(c.project_file_text(), before);
        }
    }

    /// A double-click or a drop on the pad of the try is one step from the song before it.
    #[test]
    fn a_load_at_the_place_of_the_try_is_one_step() {
        let tones = Tones::new("try-choose", 4);
        let (mut c, track) = drum_song(&tones);
        let before = state(&mut c);
        let place = Place::Pad(track, 0);
        try_it(&mut c, tones.request(1, place));
        // The first click of the double-click starts a try, too.
        c.try_sound(tones.request(2, place)).unwrap();
        let item = BrowserItem::Sample(tones.path(2));
        c.end_try_before(&item, place);
        c.use_item(&item, place).unwrap();
        wait(&mut c);
        assert!(c.trying().is_none() && !c.try_loads());
        assert_eq!(c.sample_file(track, 0), Some(tones.path(2).as_path()));
        assert_eq!(c.history_depth(), before.1 + 1);
        c.undo().unwrap();
        assert_eq!(c.project_file_text(), before.0);
        // An edit during the try keeps the sample as its own step.
        let depth = c.history_depth();
        try_it(&mut c, tones.request(3, place));
        c.set_instrument_param(track, pad_param(0, LEVEL), -3.0)
            .unwrap();
        assert!(c.trying().is_none());
        assert_eq!(c.history_depth(), depth + 2);
        assert_eq!(c.sample_file(track, 0), Some(tones.path(3).as_path()));
    }

    /// A walk over many samples keeps the old one and the last one in memory.
    #[test]
    fn a_walk_frees_the_samples_that_the_person_left() {
        let tones = Tones::new("try-memory", 40);
        let (mut c, track) = drum_song(&tones);
        let place = Place::Pad(track, 0);
        let mut buffers = Vec::new();
        for n in 1..40 {
            try_it(&mut c, tones.request(n, place));
            buffers.push(Arc::downgrade(&c.sample_of(track, 0).unwrap().buffer));
            let live = buffers.iter().filter(|b| b.strong_count() > 0).count();
            assert_eq!(live, 1, "after sample {n}");
        }
        c.drop_try();
        assert!(buffers.iter().all(|b| b.strong_count() == 0));
    }

    #[test]
    fn the_sampler_tries_a_sample_and_a_saved_file_never_has_it() {
        let tones = Tones::new("try-sampler", 3);
        let (mut c, track) = song();
        c.set_instrument(track, Some(builtin(InstrumentKind::Sampler)))
            .unwrap();
        c.load_sample(track, 0, tones.path(0)).unwrap();
        wait(&mut c);
        let place = Place::Replace(Owner::Instrument(track));
        assert_eq!(c.sample_place(place), Some((track, 0)));
        let before = c.project_file_text();
        try_it(&mut c, tones.request(1, place));
        let sample = c.trying().unwrap().sample().unwrap();
        assert_eq!(sample.place, format!("the Sampler of {track} Bass"));
        // The stop of the program during a try.
        let path = c.save_project(Some(tones.0.join("song"))).unwrap();
        c.rename_track(track, "Edited").unwrap();
        try_it(&mut c, tones.request(2, place));
        c.autosave_now();
        let autosave = crate::project_io::autosave_path(Some(&path));
        for file in [&path, &autosave] {
            let text = std::fs::read_to_string(file).unwrap();
            assert!(text.contains("hit_0") && !text.contains("hit_1"));
            assert!(!text.contains("hit_2"));
        }
        assert!(before.contains("hit_0"));
        c.shutdown();
        let _ = std::fs::remove_file(autosave);
    }

    /// The output got another rate during the try: the old sample loads again.
    #[test]
    fn the_old_sample_comes_back_at_the_rate_of_the_output() {
        let tones = Tones::new("try-rate", 2);
        let (mut c, track) = drum_song(&tones);
        let instrument = c.project.track_mut(track).unwrap().instrument.as_mut();
        let old = SamplerSample {
            buffer: Arc::new(AudioBuffer::new(44_100, vec![vec![0.1; 4_410]])),
            ..instrument.as_ref().unwrap().sample(0).unwrap().clone()
        };
        instrument.unwrap().set_sample(0, Some(old));
        try_it(&mut c, tones.request(1, Place::Pad(track, 0)));
        c.drop_try();
        wait(&mut c);
        let sample = c.sample_of(track, 0).unwrap();
        assert_eq!(sample.file, Some(tones.path(0)));
        assert_eq!(sample.buffer.sample_rate(), 48_000);
    }
}
