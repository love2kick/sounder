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

/// The sound that a person tries, its phrase and the samples on their way.
#[derive(Debug, Default)]
pub(super) struct TryState {
    sound: Option<Try>,
    phrase: Option<Phrase>,
    loads: TryLoads,
}

impl TryState {
    /// The time of the next job of the phrase, or `None`.
    pub(super) fn due(&self) -> Option<Instant> {
        self.phrase.as_ref().and_then(Phrase::due)
    }
}

/// The samples on their way to a try.
#[derive(Debug, Default)]
struct TryLoads {
    /// The newest request, until its file is in memory.
    waiting: Option<TryLoad>,
    /// The number of the last request.
    ticket: u64,
    /// Why the last sample gives no try, until the browser takes it.
    problem: Option<String>,
    /// The item that an edit kept, until the window counts its use.
    kept: Option<BrowserItem>,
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
struct Phrase {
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
    fn due(&self) -> Option<Instant> {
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
        self.tries.sound.as_ref()
    }

    /// Tell if the sound of the try has no samples: it is silent.
    pub fn try_is_silent(&self) -> bool {
        let track = self
            .tries
            .sound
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
        self.tries
            .sound
            .as_ref()
            .map_or(&self.project, |t| &t.base.project)
    }

    /// The project from before the try, for a change of all project states.
    pub(super) fn project_before_try(&mut self) -> Option<&mut Project> {
        self.tries.sound.as_mut().map(|t| &mut t.base.project)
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
        self.tries.loads.waiting = None;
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
        if self
            .tries
            .sound
            .as_ref()
            .is_some_and(|t| t.request == request)
        {
            // The track has the sound: only the phrase plays again.
            self.end_phrase();
            self.start_phrase(true);
            return Ok(());
        }
        let same = |t: &Try| {
            t.request.view == request.view
                && place_track(t.request.place) == place_track(request.place)
        };
        if !self.tries.sound.as_ref().is_some_and(same) {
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
        self.tries.loads.waiting.is_some()
    }

    /// Give one time why the last sample gave no try, for example a file that is too long.
    pub fn take_try_problem(&mut self) -> Option<String> {
        self.tries.loads.problem.take()
    }

    /// Give one time the item that an edit kept (see [`Controller::keep_try_for_edit`]).
    pub fn take_kept_item(&mut self) -> Option<BrowserItem> {
        self.tries.loads.kept.take()
    }

    /// Load the sample of `request`. [`Controller::finish_try_load`] goes on with it.
    fn load_try(&mut self, request: TryRequest) {
        let TrySound::Item(BrowserItem::Sample(path)) = &request.sound else {
            return;
        };
        let known = self.tries.sound.as_ref().and_then(Try::sample);
        // The worker measures the old sample one time, with the first new one.
        let before = match (known, self.sample_place(request.place)) {
            (None, Some((track, index))) => self.sample_of(track, index),
            _ => None,
        };
        let before = before.map(|sample| Arc::clone(&sample.buffer));
        let path = path.clone();
        self.tries.loads.ticket += 1;
        let ticket = self.tries.loads.ticket;
        self.tries.loads.waiting = Some(TryLoad { ticket, request });
        self.tries.loads.problem = None;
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
        let Some(TryLoad { request, .. }) =
            self.tries.loads.waiting.take_if(|l| l.ticket == ticket)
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
        self.tries.loads.problem = done.err();
    }

    /// Put the sound of `request` into the song: `sample` for a sample, else the item.
    fn place_try(
        &mut self,
        request: TryRequest,
        sample: Option<LoadedSample>,
    ) -> Result<(), String> {
        self.end_phrase();
        let last = self.tries.sound.take();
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
                self.tries.sound = Some(Try {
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
                self.tries.sound = last;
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
        let marks = self.agents.take_marks();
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
        self.agents.put_marks(marks);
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
                self.plugin_links.forget_drags(owner);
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
        self.tries.loads.waiting = None;
        let tried = self.tries.sound.take()?;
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
            if let TrySound::Item(item) = &kept.request.sound {
                self.tries.loads.kept = Some(item.clone());
            }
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
        self.tries.loads.waiting = None;
        let Some(tried) = self.tries.sound.take() else {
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
        self.tries.loads.waiting = None;
        let target = self
            .tries
            .sound
            .as_ref()
            .and_then(Try::sample)
            .map(|s| s.target);
        if target == Some((track, index)) {
            self.drop_try();
        }
    }

    /// End the try for "Undo". Give its name, or `None` if no try runs.
    pub(super) fn undo_try(&mut self) -> Option<String> {
        let label = self.tries.sound.as_ref().map(|t| t.texts.0.clone());
        self.drop_try().then_some(label).flatten()
    }

    /// End the try because of another act (a save, an export, a recording, an
    /// agent), and tell it.
    pub fn stop_try(&mut self) {
        let name = self.tries.sound.as_ref().map(|t| t.request.name.clone());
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
        self.tries.sound = None;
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
        let on_try = (self.tries.sound.as_ref())
            .is_some_and(|t| t.adds && place_track(place) == Some(t.track));
        if sound && !on_try {
            self.drop_try();
        }
    }

    /// Tell if a parameter change of the plugin `owner` belongs to the try.
    pub(super) fn is_tried_plugin(&self, owner: Owner) -> bool {
        self.tries
            .sound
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
        let Some(tried) = &self.tries.sound else {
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
            self.tries.phrase = Some(Phrase {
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
        let Some(mut phrase) = self.tries.phrase.take() else {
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
            self.tries.phrase = Some(phrase);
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
            self.tries.phrase = Some(phrase);
        }
    }

    /// End the phrase and each of its notes that sounds.
    fn end_phrase(&mut self) {
        let Some(phrase) = self.tries.phrase.take() else {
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
mod tests;
