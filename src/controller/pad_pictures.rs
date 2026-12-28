//! The pictures of the drum pads for the window (see [`PadPicture`]).
//!
//! One worker thread makes the pictures. A new request replaces the request
//! that waits, so a knob drag has at most one render at a time and the newest
//! state wins. Between the renders the worker rests. A cache by content keeps
//! the last pictures.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Weak};

use sounder_core::buffer::AudioBuffer;
use sounder_core::wake::Wake;
use sounder_dsp::drums::{CHOKE, NOTE, PAD_PARAMS, SEND, SEND_TO, VOICE, VOLUME, Voice, pad_param};
use sounder_engine::{InstrumentKind, PadSound, TrackId, impulses};
use sounder_model::{DeviceId, DeviceKind, DeviceModel, InstrumentModel};

use super::Controller;
use crate::job_queue::JobQueue;
use crate::pad_picture::PadPicture;

/// The number of pictures that the cache keeps. A picture has about 100 kB.
const CACHE: usize = 64;

/// The pad parameters that do not change the sound of one hit.
const SILENT_PARAMS: [usize; 4] = [NOTE, SEND, SEND_TO, CHOKE];

/// A render for the worker thread.
struct Job {
    key: u64,
    rate: u32,
    sound: PadSound,
}

/// A picture with its key (see [`content_key`]).
type Keyed = (u64, Arc<PadPicture>);

/// The state of a pad that shows.
struct Place {
    /// The project state and the sample rate of `key`, or `None` to
    /// calculate the key each time.
    state: Option<(u64, u32)>,
    /// The key of the content.
    key: u64,
    /// The newest picture: its key is not `key` while a render runs.
    picture: Option<Keyed>,
}

/// A picture in the cache.
struct Cached {
    key: u64,
    picture: Arc<PadPicture>,
    /// The key has the address of the sample. The weak reference holds the
    /// address, so no other sample can get it while the picture is here.
    _sample: Option<Weak<AudioBuffer>>,
}

/// The pad pictures and their worker thread.
pub(super) struct PadPictures {
    queue: JobQueue<Job>,
    done: Receiver<Cached>,
    /// The newest pictures are at the end.
    cache: VecDeque<Cached>,
    places: HashMap<(TrackId, usize), Place>,
    /// The key of the last job.
    asked: Option<u64>,
    /// The number of jobs of this controller.
    #[cfg(test)]
    jobs: usize,
}

impl PadPictures {
    /// Make the queue. The worker thread starts with the first picture and
    /// asks for a frame after each one.
    pub(super) fn new(wake: Wake) -> Self {
        let (tx, done) = channel();
        let queue = JobQueue::new("sounder-pad-picture", move |job: Job| {
            let picture = PadPicture::new(&job.sound, job.rate);
            let made = Cached {
                key: job.key,
                picture: Arc::new(picture),
                _sample: job.sound.sample.as_ref().map(Arc::downgrade),
            };
            // Without a receiver the program closes.
            let _ = tx.send(made);
            wake.wake();
        })
        .with_rests();
        Self {
            queue,
            done,
            cache: VecDeque::new(),
            places: HashMap::new(),
            asked: None,
            #[cfg(test)]
            jobs: 0,
        }
    }

    /// Take a picture from the cache and make it the newest one.
    fn cached(&mut self, key: u64) -> Option<Keyed> {
        let at = self.cache.iter().position(|c| c.key == key)?;
        let entry = self.cache.remove(at)?;
        let picture = Arc::clone(&entry.picture);
        self.cache.push_back(entry);
        Some((key, picture))
    }

    /// Give the picture of the pad at `place` with its key. `state` is the
    /// project state and the sample rate. `sound` makes the content.
    fn show(
        &mut self,
        place: (TrackId, usize),
        state: (u64, u32),
        sound: impl Fn() -> PadSound,
    ) -> Option<Keyed> {
        while let Ok(made) = self.done.try_recv() {
            self.cache.push_back(made);
            if self.cache.len() > CACHE {
                self.cache.pop_front();
            }
        }
        let old = self.places.remove(&place);
        let (known, old) = match old {
            Some(old) => (old.state.map(|state| (state, old.key)), old.picture),
            None => (None, None),
        };
        let (key, memo) = match known {
            Some((known, key)) if known == state => (key, Some(state)),
            _ => {
                let sound = sound();
                let key = content_key(&sound, state.1);
                (key, settled(&sound, state.1).then_some(state))
            }
        };
        let picture = if old.as_ref().is_some_and(|(shown, _)| *shown == key) {
            old
        } else if let Some(new) = self.cached(key) {
            Some(new)
        } else {
            self.ask(key, state.1, sound);
            // The old picture stays until the new one is ready.
            old
        };
        let place_state = Place {
            state: memo,
            key,
            picture: picture.clone(),
        };
        self.places.insert(place, place_state);
        picture
    }

    /// Start the render of `key`, if it is not the last job.
    fn ask(&mut self, key: u64, rate: u32, sound: impl Fn() -> PadSound) {
        if self.asked == Some(key) {
            return;
        }
        self.asked = Some(key);
        let sound = sound();
        // Any waiting job is old: the user sees only the newest state.
        self.queue.push(Job { key, rate, sound }, |_| true);
        #[cfg(test)]
        {
            self.jobs += 1;
        }
    }
}

/// Give a key of the things that change the picture of a pad. The mutes, the
/// sends and the other pads are not in it.
fn content_key(sound: &PadSound, rate: u32) -> u64 {
    let mut hasher = DefaultHasher::new();
    rate.hash(&mut hasher);
    let params = (0..PAD_PARAMS).filter(|param| !SILENT_PARAMS.contains(param));
    for index in params
        .map(|param| pad_param(sound.pad, param))
        .chain([VOLUME])
    {
        sound
            .params
            .get(index)
            .map(|v| v.to_bits())
            .hash(&mut hasher);
    }
    (sound.sample.as_ref().map(|s| Arc::as_ptr(s) as usize)).hash(&mut hasher);
    if !sound.chain.is_empty() {
        sound.tempo.to_bits().hash(&mut hasher);
        // The text of a value that cannot be written is empty: the picture
        // then does not follow this effect.
        serde_json::to_string(&sound.chain)
            .unwrap_or_default()
            .hash(&mut hasher);
        settled(sound, rate).hash(&mut hasher);
    }
    hasher.finish()
}

/// Tell if the impulse files of the convolution reverbs are loaded. The
/// import of a file is not a change of the project.
fn settled(sound: &PadSound, rate: u32) -> bool {
    let mut files = Vec::new();
    each_device(&sound.chain, &mut |device| {
        if device.kind == DeviceKind::Convolution {
            files.extend(device.impulse.clone());
        }
    });
    files.is_empty()
        || impulses().lock().is_ok_and(|store| {
            files
                .into_iter()
                .all(|file| store.contains_key(&(file, rate)))
        })
}

/// Call `f` for each device of a chain, also in the racks.
fn each_device<'a>(chain: &'a [DeviceModel], f: &mut dyn FnMut(&'a DeviceModel)) {
    for device in chain {
        f(device);
        for inner in device.rack.iter().flat_map(|rack| &rack.chains) {
            each_device(&inner.devices, f);
        }
    }
}

/// Give the sound of pad `pad` of a drum machine at `tempo` BPM.
fn pad_sound(instrument: &InstrumentModel, pad: usize, rate: u32, tempo: f64) -> PadSound {
    let mut chain: Vec<DeviceModel> = instrument
        .pad_chain(pad)
        .iter()
        // The render has no plugins (PE-2).
        .filter(|device| device.kind != DeviceKind::Plugin)
        .cloned()
        .collect();
    for (index, device) in chain.iter_mut().enumerate() {
        if device.kind == DeviceKind::Patch {
            // A patch shows its signals by its ID: the render must not write
            // to the display of the patch that plays.
            device.id = DeviceId(u32::MAX - index as u32);
        }
    }
    PadSound {
        pad,
        params: instrument.params.clone(),
        // As in the engine: a sample with another rate waits for its import.
        sample: instrument
            .sample(pad)
            .map(|sample| Arc::clone(sample.playback()))
            .filter(|buffer| buffer.sample_rate() == rate),
        chain,
        tempo,
    }
}

/// Tell if pad `pad` plays a sample whose import for the sample rate `rate`
/// is not complete.
fn waits_for_sample(instrument: &InstrumentModel, pad: usize, rate: u32) -> bool {
    let voice = instrument.params.get(pad_param(pad, VOICE)).copied();
    Voice::from_value(voice.unwrap_or_default()) == Voice::Sample
        && instrument.sample(pad).is_some_and(|sample| {
            let buffer = sample.playback();
            buffer.frames() == 0 || buffer.sample_rate() != rate
        })
}

impl Controller {
    /// Tell why a drum pad with a sample has no sound and no picture: the
    /// file is missing or not loaded. Gives `None` if the sample is ready.
    pub fn pad_sample_problem(&self, track: TrackId, pad: usize) -> Option<&'static str> {
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        if !waits_for_sample(instrument, pad, self.import_rate()) {
            return None;
        }
        let file = instrument.sample(pad)?.file.as_ref();
        if file.is_some_and(|file| self.missing_files().contains(file)) {
            Some("The sample file is missing.")
        } else {
            Some("The sample is not loaded yet.")
        }
    }

    /// Give the picture of a drum pad (from 0) with a key that changes with
    /// the picture. Without a picture of the current state, start its render
    /// on the worker thread and give the last picture of the pad, or `None`.
    /// A pad whose sample is not loaded has no picture.
    /// The window gets a frame when the new picture is ready.
    pub fn pad_picture(&self, track: TrackId, pad: usize) -> Option<Keyed> {
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        if instrument.kind != InstrumentKind::Drums {
            return None;
        }
        let rate = self.import_rate();
        if waits_for_sample(instrument, pad, rate) {
            return None;
        }
        let tempo = self.play_tempo();
        // The tempo of the transport is not in the project revision.
        let mut state = DefaultHasher::new();
        (self.project.revision(), tempo.to_bits()).hash(&mut state);
        self.pad_pictures
            .borrow_mut()
            .show((track, pad), (state.finish(), rate), || {
                pad_sound(instrument, pad, rate, tempo)
            })
    }

    /// Give the names of the plugins in the chain of a drum pad: the picture
    /// of the pad does not have them.
    pub fn pad_plugins(&self, track: TrackId, pad: usize) -> Vec<String> {
        let mut names = Vec::new();
        if let Some(instrument) = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
        {
            each_device(instrument.pad_chain(pad), &mut |device| {
                if device.kind == DeviceKind::Plugin && !device.bypass {
                    names.push(device.name().into_owned());
                }
            });
        }
        names
    }
}

#[cfg(test)]
impl Controller {
    /// The number of renders that the pad pictures asked for, for the tests.
    pub(crate) fn pad_picture_jobs(&self) -> usize {
        self.pad_pictures.borrow().jobs
    }

    /// Tell if the picture of the current state of a pad is ready, for the tests.
    pub(crate) fn pad_picture_ready(&self, track: TrackId, pad: usize) -> bool {
        let picture = self.pad_picture(track, pad);
        let pictures = self.pad_pictures.borrow();
        let place = pictures.places.get(&(track, pad));
        picture.is_some_and(|(shown, _)| place.is_some_and(|place| place.key == shown))
    }

    /// Change the first device in the chain of a pad to a plugin that does
    /// not run, for the tests.
    pub(crate) fn make_pad_plugin(&mut self, track: TrackId, pad: usize) {
        let track = self.project.track_mut(track).unwrap();
        let chain = &mut track.instrument.as_mut().unwrap().pad_chains[pad];
        chain[0].kind = DeviceKind::Plugin;
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sounder_dsp::drums::{CUTOFF, DECAY, FILTER, LEVEL, OUTPUT, PADS, mute_param, solo_param};
    use sounder_model::ChainRef;

    use super::*;
    use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

    /// A controller with a drum machine.
    fn drums() -> (Controller, TrackId) {
        let mut c = offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
        (c, track)
    }

    /// Wait until the picture of the current state of a pad is ready.
    fn picture(c: &Controller, track: TrackId, pad: usize) -> Arc<PadPicture> {
        let start = Instant::now();
        loop {
            let picture = c.pad_picture(track, pad);
            let key = c.pad_pictures.borrow().places[&(track, pad)].key;
            if let Some((shown, picture)) = picture
                && shown == key
            {
                return picture;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "no picture");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn set(c: &mut Controller, track: TrackId, pad: usize, param: usize, value: f32) {
        c.set_instrument_param(track, pad_param(pad, param), value)
            .unwrap();
    }

    /// PE-1: the level, the decay, the cutoff and an effect change the picture.
    #[test]
    fn the_controls_and_an_effect_change_the_picture() {
        let (mut c, track) = drums();
        let first = picture(&c, track, 2);
        set(&mut c, track, 2, LEVEL, -12.0);
        let quiet = picture(&c, track, 2);
        assert!((first.peak / quiet.peak - 3.98).abs() < 0.05);
        assert_ne!(first.wave, quiet.wave);
        assert_ne!(first.spectrogram, quiet.spectrogram);

        set(&mut c, track, 2, DECAY, 1.0);
        let long = picture(&c, track, 2);
        assert!(long.length > quiet.length * 2.0);

        set(&mut c, track, 2, FILTER, 1.0);
        set(&mut c, track, 2, CUTOFF, 300.0);
        let dark = picture(&c, track, 2);
        let high = |p: &PadPicture| p.spectrogram.level(20, p.spectrogram.rows - 10);
        assert!(high(&dark) < high(&long) - 20.0);

        let reverb = DeviceChoice::Builtin(DeviceKind::Reverb);
        c.insert_chain_device(ChainRef::Pad(track, 2), None, &reverb)
            .unwrap();
        let wet = picture(&c, track, 2);
        assert!(
            wet.length > dark.length * 1.2,
            "{} {}",
            wet.length,
            dark.length
        );
        let id = c.project().track(track).unwrap().instrument.as_ref();
        let id = id.unwrap().pad_chain(2)[0].id;
        c.set_device_bypass(id, true).unwrap();
        assert_eq!(picture(&c, track, 2).wave, dark.wave);
    }

    /// PE-1: a mute, a solo, a send and another pad do not change the
    /// picture, and they start no render.
    #[test]
    fn a_mute_and_other_pads_start_no_render() {
        let (mut c, track) = drums();
        let first = picture(&c, track, 0);
        let jobs = c.pad_picture_jobs();
        c.set_instrument_param(track, mute_param(0), 1.0).unwrap();
        c.set_instrument_param(track, solo_param(4), 1.0).unwrap();
        set(&mut c, track, 0, SEND, 0.5);
        set(&mut c, track, 7, LEVEL, -3.0);
        assert!(Arc::ptr_eq(&picture(&c, track, 0), &first));
        assert_eq!(c.pad_picture_jobs(), jobs);
        // The state of an undo comes from the cache.
        set(&mut c, track, 0, LEVEL, -3.0);
        picture(&c, track, 0);
        set(&mut c, track, 0, LEVEL, 0.0);
        assert!(Arc::ptr_eq(&picture(&c, track, 0), &first));
        assert_eq!(c.pad_picture_jobs(), jobs + 1);
    }

    /// PE-3: during a knob drag the old picture stays, at most one job waits
    /// and the newest state wins.
    #[test]
    fn a_drag_keeps_the_old_picture_and_the_newest_state_wins() {
        let (mut c, track) = drums();
        let first = picture(&c, track, 0);
        let hold = Instant::now() + Duration::from_millis(300);
        c.pad_pictures.borrow().queue.wait_until(hold);
        for step in 1..=20 {
            set(&mut c, track, 0, LEVEL, -0.5 * step as f32);
            let (_, shown) = c.pad_picture(track, 0).expect("the old picture");
            assert!(Arc::ptr_eq(&shown, &first));
            assert!(c.pad_pictures.borrow().queue.len() <= 1);
        }
        let last = picture(&c, track, 0);
        assert!((first.peak / last.peak - 3.16).abs() < 0.05);
        assert_eq!(c.pad_pictures.borrow().cache.len(), 2, "two renders ran");
    }

    /// PE-2: a plugin of the chain is not in the picture, and its name is
    /// known. A bypassed plugin changes nothing that plays.
    #[test]
    fn a_plugin_is_named_and_not_rendered() {
        let (mut c, track) = drums();
        set(&mut c, track, 0, OUTPUT, 1.0);
        let dry = picture(&c, track, 0);
        let mut instrument = c.project.track(track).unwrap().instrument.clone().unwrap();
        let mut device = DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(900),
            kind: DeviceKind::Plugin,
            params: Vec::new(),
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        };
        for bypass in [false, true] {
            device.bypass = bypass;
            *instrument.pad_chain_mut(0) = vec![device.clone()];
            c.project.track_mut(track).unwrap().instrument = Some(instrument.clone());
            assert_eq!(c.pad_plugins(track, 0).len(), usize::from(!bypass));
            assert!(Arc::ptr_eq(&picture(&c, track, 0), &dry));
        }
    }

    /// Each pad of the default kit has a picture with a sound. A pad without a sample is silent.
    #[test]
    fn each_voice_has_a_picture() {
        let (mut c, track) = drums();
        for pad in 0..PADS {
            let picture = picture(&c, track, pad);
            assert!(picture.peak > 0.01 && picture.length > 0.01, "pad {pad}");
        }
        set(&mut c, track, 0, VOICE, Voice::Sample.value());
        assert_eq!(picture(&c, track, 0).peak, 0.0);
    }
}
