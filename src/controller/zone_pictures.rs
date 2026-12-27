//! The zones of the Workstations and the waveforms of their samples for the window.
//!
//! The zones are a line of the plugin state, with the frames of the embedded
//! samples. The window asks for them in each frame, so the decoded zones stay here
//! until the state changes. One worker thread reads the samples and makes one
//! waveform for each. A waveform stays until no zone needs it.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use sounder_core::wake::Wake;
use sounder_core::zones::{ZoneDef, ZoneMap};
use sounder_model::TrackId;
use sounder_workstation::samples::read_wav;

use super::Controller;
use super::mods::ModOwner;
use crate::job_queue::JobQueue;

/// The most columns of a waveform.
const COLUMNS: usize = 256;

/// The waveform of a sample: the lowest and the highest value (-1 to 1) of each
/// column, from the start to the end of the sample.
pub type ZoneWave = Arc<[(f32, f32)]>;

/// The zones of a Workstation with the waveforms that are ready.
#[derive(Clone)]
pub struct ZoneView {
    /// The zones.
    pub map: Arc<ZoneMap>,
    /// The waveform of each zone: `None` while the worker reads the sample, and
    /// for a sample that it cannot read.
    pub waves: Vec<Option<ZoneWave>>,
}

/// The decoded zones of one track.
struct Zones {
    /// The project revision of the last check.
    revision: u64,
    /// The hash of the plugin state.
    state: u64,
    map: Arc<ZoneMap>,
    /// The key of the sample of each zone.
    keys: Vec<u64>,
}

/// A sample for the worker thread: zone `zone` of `map`.
struct Job {
    key: u64,
    map: Arc<ZoneMap>,
    zone: usize,
}

/// The decoded zones, the waveforms and their worker thread.
pub(super) struct ZonePictures {
    queue: JobQueue<Job>,
    done: Receiver<(u64, Option<ZoneWave>)>,
    entries: HashMap<TrackId, Zones>,
    /// The waveform of each key, `None` before the job ends and after an error.
    waves: HashMap<u64, Option<ZoneWave>>,
    /// The number of jobs of this controller.
    #[cfg(test)]
    jobs: usize,
}

impl ZonePictures {
    /// Make the queue. The worker thread starts with the first sample and asks
    /// for a frame after each one.
    pub(super) fn new(wake: Wake) -> Self {
        let (tx, done) = channel();
        let queue = JobQueue::new("sounder-zone-picture", move |job: Job| {
            let wave = job.map.zones.get(job.zone).and_then(zone_wave);
            // Without a receiver the program closes.
            let _ = tx.send((job.key, wave));
            wake.wake();
        });
        Self {
            queue,
            done,
            entries: HashMap::new(),
            waves: HashMap::new(),
            #[cfg(test)]
            jobs: 0,
        }
    }

    /// Give the zones of `track` in the project state `revision`. `state` gives
    /// the plugin state.
    fn entry<'a>(&mut self, track: TrackId, revision: u64, state: impl Fn() -> &'a [u8]) -> &Zones {
        let known = self.entries.remove(&track);
        let entry = match known {
            Some(entry) if entry.revision == revision => entry,
            known => {
                let state = state();
                let hash = hash_of(&state);
                match known {
                    Some(entry) if entry.state == hash => Zones { revision, ..entry },
                    _ => {
                        let map =
                            sounder_core::zones::decode_zones(&String::from_utf8_lossy(state));
                        Zones {
                            revision,
                            state: hash,
                            keys: map.zones.iter().map(sample_key).collect(),
                            map: Arc::new(map),
                        }
                    }
                }
            }
        };
        self.entries.entry(track).insert_entry(entry).into_mut()
    }

    /// Give the zones of `track` with their waveforms, and start the jobs of the
    /// samples without one.
    fn view<'a>(
        &mut self,
        track: TrackId,
        revision: u64,
        state: impl Fn() -> &'a [u8],
    ) -> ZoneView {
        while let Ok((key, wave)) = self.done.try_recv() {
            // A key that is not here belongs to a zone that is gone.
            if let Some(place) = self.waves.get_mut(&key) {
                *place = wave;
            }
        }
        let entry = self.entry(track, revision, state);
        let (map, keys) = (Arc::clone(&entry.map), entry.keys.clone());
        for (zone, &key) in keys.iter().enumerate() {
            if let Entry::Vacant(place) = self.waves.entry(key) {
                place.insert(None);
                let map = Arc::clone(&map);
                self.queue.push(Job { key, map, zone }, |_| false);
                #[cfg(test)]
                {
                    self.jobs += 1;
                }
            }
        }
        ZoneView {
            waves: keys.iter().map(|key| self.waves[key].clone()).collect(),
            map,
        }
    }

    /// Forget the zones of the tracks for which `lives` is false and the
    /// waveforms that no zone needs.
    fn clean(&mut self, lives: impl Fn(TrackId) -> bool) {
        self.entries.retain(|track, _| lives(*track));
        let entries = &self.entries;
        let is_used = |key: &u64| entries.values().any(|entry| entry.keys.contains(key));
        self.waves.retain(|key, _| is_used(key));
        self.queue.retain(|job| is_used(&job.key));
    }
}

/// Give the hash of `value`.
fn hash_of(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Give a key of the sample of `zone`: the frames, or the file with its size and
/// the time of its last change.
fn sample_key(zone: &ZoneDef) -> u64 {
    if let Some(data) = &zone.data {
        return hash_of(&data.frames);
    }
    let facts = zone.file.as_ref().and_then(|f| std::fs::metadata(f).ok());
    let facts = facts.map(|facts| (facts.len(), facts.modified().ok()));
    hash_of(&(&zone.file, facts))
}

/// Read the sample of `zone` and give its waveform, or `None` without a sample.
fn zone_wave(zone: &ZoneDef) -> Option<ZoneWave> {
    match (&zone.data, &zone.file) {
        (Some(data), _) => wave_of(&data.frames),
        (None, Some(file)) => wave_of(&read_wav(Path::new(file)).ok()?.data),
        (None, None) => None,
    }
}

/// Give the waveform of `frames`, or `None` for an empty sample.
fn wave_of(frames: &[i16]) -> Option<ZoneWave> {
    let columns = frames.len().min(COLUMNS);
    let column = |n: usize| {
        let part = &frames[n * frames.len() / columns..(n + 1) * frames.len() / columns];
        let ends = part.iter().fold((i16::MAX, i16::MIN), |(low, high), &s| {
            (low.min(s), high.max(s))
        });
        let level = |sample: i16| (f32::from(sample) / f32::from(i16::MAX)).max(-1.0);
        (level(ends.0), level(ends.1))
    };
    (columns > 0).then(|| (0..columns).map(column).collect())
}

impl Controller {
    /// Give the plugin state of the Workstation of `track`, or `None` for
    /// another instrument.
    fn zone_state(&self, track: TrackId) -> Option<&[u8]> {
        let plugin = self.workstation(ModOwner::Track(track)).ok()?;
        let state = self.plugin_ref(plugin).and_then(|p| p.state.as_deref());
        Some(state.unwrap_or_default())
    }

    /// Give the sample zones of the Workstation of `track` for the window: the
    /// same zones as [`Self::zones`], decoded one time for each change of the
    /// state. Gives `None` for another instrument.
    pub fn zone_map(&self, track: TrackId) -> Option<Arc<ZoneMap>> {
        let state = self.zone_state(track)?;
        let mut pictures = self.zone_pictures.borrow_mut();
        let entry = pictures.entry(track, self.project.revision(), || state);
        Some(Arc::clone(&entry.map))
    }

    /// Give the sample zones of the Workstation of `track` with the waveforms of
    /// their samples. A worker thread reads each sample one time, and the
    /// window gets a frame when a waveform is ready. Gives `None` for another
    /// instrument.
    pub fn zone_view(&self, track: TrackId) -> Option<ZoneView> {
        let state = self.zone_state(track)?;
        let revision = self.project.revision();
        let mut pictures = self.zone_pictures.borrow_mut();
        let known = pictures.entries.get(&track).map(|entry| entry.revision);
        let view = pictures.view(track, revision, || state);
        if known != Some(revision) {
            pictures.clean(|track| self.project.track(track).is_some());
        }
        Some(view)
    }
}

#[cfg(test)]
impl Controller {
    /// The number of samples that the zone pictures asked for, for the tests.
    pub(crate) fn zone_picture_jobs(&self) -> usize {
        self.zone_pictures.borrow().jobs
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::zones::EmbeddedSample;

    use super::*;

    fn embedded(frames: Vec<i16>) -> ZoneDef {
        let rate = 48_000.0;
        ZoneDef {
            data: Some(EmbeddedSample { rate, frames }),
            ..ZoneDef::default()
        }
    }

    #[test]
    fn a_waveform_has_the_lowest_and_the_highest_value_of_each_column() {
        let mut frames = vec![0_i16; 25_600];
        frames[150] = i16::MAX;
        frames[25_599] = i16::MIN;
        let wave = zone_wave(&embedded(frames)).unwrap();
        assert_eq!(wave.len(), COLUMNS);
        assert_eq!(wave[0], (0.0, 0.0));
        assert_eq!(wave[1], (0.0, 1.0));
        assert_eq!(wave[255], (-1.0, 0.0));
        let short = zone_wave(&embedded(vec![0, i16::MAX])).unwrap();
        assert_eq!(&short[..], [(0.0, 0.0), (1.0, 1.0)]);
    }

    #[test]
    fn a_zone_without_a_sample_has_no_waveform() {
        assert!(zone_wave(&ZoneDef::default()).is_none());
        assert!(zone_wave(&embedded(Vec::new())).is_none());
        let missing = ZoneDef {
            file: Some("/no/such/file.wav".into()),
            ..ZoneDef::default()
        };
        assert!(zone_wave(&missing).is_none());
    }

    #[test]
    fn a_change_of_the_file_gives_a_new_key() {
        let dir = sounder_test_dir::TestDir::new("zone_picture_key");
        let path = dir.join("a.wav");
        std::fs::write(&path, b"one").unwrap();
        let zone = ZoneDef {
            file: Some(path.to_string_lossy().into_owned()),
            ..ZoneDef::default()
        };
        let key = sample_key(&zone);
        assert_eq!(key, sample_key(&zone));
        std::fs::write(&path, b"other").unwrap();
        assert_ne!(key, sample_key(&zone));
        assert_ne!(
            sample_key(&embedded(vec![1])),
            sample_key(&embedded(vec![2]))
        );
    }
}
