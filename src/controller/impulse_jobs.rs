//! The impulses of the convolution reverbs that a worker thread makes: the
//! parts for the engine and the picture for the window.
//!
//! A change of an impulse value does not make the parts on this thread. A new
//! job of a device replaces its job that waits, so a drag has at most one job
//! at a time and the newest state wins. Between the jobs the worker rests, so a
//! drag needs a small part of a CPU core. The new graph then finds the parts
//! ([`sounder_engine::prepare_impulse`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use sounder_core::wake::Wake;
use sounder_dsp::effects::convolution::{ImpulsePicture, Kernel, changes_impulse};
use sounder_engine::{ImpulseKey, prepare_impulse};
use sounder_model::{DeviceId, DeviceKind, DeviceModel, MacroTarget, RackOwner};

use super::Controller;
use crate::job_queue::JobQueue;

/// The sample rate in Hz of the pictures without an audio output.
const PICTURE_RATE: u32 = 48_000;

/// An impulse for the worker thread.
struct Job {
    key: ImpulseKey,
    model: DeviceModel,
    sample_rate: u32,
}

/// A finished impulse.
struct Done {
    id: DeviceId,
    key: ImpulseKey,
    /// `None` if the file of the impulse is gone.
    made: Option<(Arc<Kernel>, ImpulsePicture)>,
}

/// The jobs of the impulses and their worker thread.
pub(super) struct ImpulseJobs {
    queue: JobQueue<Job>,
    done: Receiver<Done>,
    /// The impulse of the last job of each device.
    asked: HashMap<DeviceId, ImpulseKey>,
    /// The devices that need a new graph after their job.
    changed: HashSet<DeviceId>,
    pictures: HashMap<DeviceId, (ImpulseKey, Arc<ImpulsePicture>)>,
}

impl ImpulseJobs {
    /// Make the queue. The worker thread starts with the first job and asks
    /// for a frame after each one.
    pub(super) fn new(wake: Wake) -> Self {
        let (tx, done) = channel();
        let queue = JobQueue::new("sounder-impulse", move |job: Job| {
            let made = prepare_impulse(&job.model, job.sample_rate);
            let (id, key) = (job.model.id, job.key);
            // Without a receiver the program closes.
            let _ = tx.send(Done { id, key, made });
            wake.wake();
        })
        .with_rests();
        Self {
            queue,
            done,
            asked: HashMap::new(),
            changed: HashSet::new(),
            pictures: HashMap::new(),
        }
    }

    /// Start a job for the impulse `key` of a device, if its last job is another one.
    fn ask(&mut self, key: ImpulseKey, model: &DeviceModel, sample_rate: u32) {
        if self.asked.get(&model.id) == Some(&key) {
            return;
        }
        self.asked.insert(model.id, key.clone());
        let id = model.id;
        let job = Job {
            key,
            model: model.clone(),
            sample_rate,
        };
        self.queue.push(job, |waiting| waiting.model.id == id);
    }
}

impl Controller {
    /// Make the new impulse of a convolution reverb after a change of its
    /// values. The engine gets it when it is ready ([`Self::impulse_tick`]).
    pub(super) fn change_impulse(&mut self, id: DeviceId) {
        let sample_rate = self.sample_rate();
        let Some(model) = self.project.device(id) else {
            return;
        };
        let jobs = self.impulse_jobs.get_mut();
        // A job of the same impulse can be at its end: a new one is safe.
        jobs.asked.remove(&id);
        jobs.changed.insert(id);
        // Without an output only the window needs the impulse, and it asks.
        let Some(sample_rate) = sample_rate else {
            return;
        };
        jobs.ask(ImpulseKey::new(model, sample_rate), model, sample_rate);
    }

    /// Make the new impulses of the convolution reverbs that the macro `index`
    /// of a rack changed: the engine sets only the values of a macro.
    pub(super) fn change_impulses_of_macro(&mut self, owner: RackOwner, index: usize) {
        let Some(rack) = self.project.rack(owner) else {
            return;
        };
        let changed: Vec<DeviceId> = (rack.maps.iter())
            .filter(|map| map.index == index)
            .filter_map(|map| match map.target {
                MacroTarget::Device(id, param) => {
                    let kind = self.project.device(id)?.kind;
                    let is_impulse = kind == DeviceKind::Convolution && changes_impulse(param);
                    is_impulse.then_some(id)
                }
                MacroTarget::ChainInstrument(..) => None,
            })
            .collect();
        for id in changed {
            self.change_impulse(id);
        }
    }

    /// Take the finished impulses. Make a new graph if one is the present
    /// impulse of its device, and tell it. An older one has no effect: its
    /// device has a newer job.
    pub(super) fn impulse_tick(&mut self) -> bool {
        let finished: Vec<Done> = self.impulse_jobs.get_mut().done.try_iter().collect();
        if finished.is_empty() {
            return false;
        }
        let rate = self.sample_rate().unwrap_or(PICTURE_RATE);
        // The parts stay alive until the graph has them.
        let mut held = Vec::new();
        for Done { id, key, made } in finished {
            let device = self.project.device(id);
            let is_new = device.is_some_and(|model| ImpulseKey::new(model, rate) == key);
            let jobs = self.impulse_jobs.get_mut();
            if device.is_none() {
                jobs.asked.remove(&id);
                jobs.changed.remove(&id);
                jobs.pictures.remove(&id);
                continue;
            }
            let Some((kernel, picture)) = made else {
                jobs.asked.remove(&id);
                continue;
            };
            jobs.pictures.insert(id, (key, Arc::new(picture)));
            if is_new && jobs.changed.remove(&id) {
                held.push(kernel);
            }
        }
        if !held.is_empty() {
            self.rebuild_graph();
        }
        !held.is_empty()
    }

    /// Give the picture of the impulse of a convolution reverb. It comes from
    /// a worker thread: until the new one is ready, the old one stays. `None`
    /// before the first one and while the impulse file loads.
    pub fn impulse_picture(&self, id: DeviceId) -> Option<Arc<ImpulsePicture>> {
        let model = self.project.device(id)?;
        if model.kind != DeviceKind::Convolution {
            return None;
        }
        let sample_rate = self.sample_rate().unwrap_or(PICTURE_RATE);
        let key = ImpulseKey::new(model, sample_rate);
        let mut jobs = self.impulse_jobs.borrow_mut();
        if !key.is_loaded() {
            return None;
        }
        let shown = jobs.pictures.get(&id);
        let picture = shown.map(|(_, picture)| Arc::clone(picture));
        if shown.is_none_or(|(shown, _)| *shown != key) {
            jobs.ask(key, model, sample_rate);
        }
        picture
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sounder_dsp::effects::convolution::{LENGTH, SPACE, START, STRETCH, WET};
    use sounder_model::{ChainRef, ChannelTarget};

    use super::*;
    use crate::controller::{DeviceChoice, offline_controller};

    fn controller() -> (Controller, DeviceId) {
        let mut controller = offline_controller();
        let choice = DeviceChoice::Builtin(DeviceKind::Convolution);
        let id = controller
            .insert_device(ChannelTarget::Master, None, &choice)
            .unwrap();
        (controller, id)
    }

    /// Wait for a picture that `is_right` takes.
    fn wait(
        controller: &mut Controller,
        id: DeviceId,
        is_right: impl Fn(&ImpulsePicture) -> bool,
    ) -> Arc<ImpulsePicture> {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            controller.impulse_tick();
            if let Some(picture) = controller.impulse_picture(id).filter(|p| is_right(p)) {
                return picture;
            }
            assert!(Instant::now() < end, "no picture");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_picture_follows_the_values_and_keeps_the_old_one_until_then() {
        let (mut controller, id) = controller();
        assert!(controller.impulse_picture(id).is_none());
        let first = wait(&mut controller, id, |_| true);
        assert_eq!(first.range.0, 0.0);
        controller.set_device_param(id, STRETCH, 2.0).unwrap();
        controller.set_device_param(id, START, 0.5).unwrap();
        let old = controller.impulse_picture(id).unwrap();
        assert!(Arc::ptr_eq(&old, &first));
        let new = wait(&mut controller, id, |p| p.range.0 > 0.0);
        assert!((new.seconds - 2.0 * first.seconds).abs() < 1e-3);
        // Nothing changed: no new picture.
        assert!(Arc::ptr_eq(&controller.impulse_picture(id).unwrap(), &new));
        controller.set_device_param(id, SPACE, 0.0).unwrap();
        wait(&mut controller, id, |p| p.seconds < 2.0);
    }

    /// A drag makes many states. Only the ones that ran and the newest one come back.
    #[test]
    fn a_drag_has_no_queue_of_old_jobs() {
        let (mut controller, id) = controller();
        const STATES: usize = 200;
        for n in 1..=STATES {
            let start = 0.5 * n as f32 / STATES as f32;
            controller.set_device_param(id, START, start).unwrap();
            controller.impulse_picture(id);
        }
        let end = Instant::now() + Duration::from_secs(20);
        let newest = ImpulseKey::new(controller.project().device(id).unwrap(), PICTURE_RATE);
        let mut made = 0;
        loop {
            let jobs = controller.impulse_jobs.get_mut();
            let done = jobs.done.recv_timeout(end - Instant::now()).unwrap();
            made += 1;
            if done.key == newest {
                break;
            }
        }
        assert!(made < STATES / 2, "{made} jobs");
        // The newest one is the last one.
        std::thread::sleep(Duration::from_millis(50));
        assert!(controller.impulse_jobs.get_mut().done.try_recv().is_err());
    }

    /// Wait for the finished job and tell if it made a new graph.
    fn makes_a_graph(controller: &mut Controller, id: DeviceId) -> bool {
        // Without an output the picture starts the job.
        controller.impulse_picture(id);
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if controller.impulse_tick() {
                return true;
            }
            let jobs = controller.impulse_jobs.get_mut();
            let is_ready = jobs.pictures.get(&id).map(|(key, _)| key) == jobs.asked.get(&id);
            if is_ready {
                return false;
            }
            assert!(Instant::now() < end, "no impulse");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Only a change of the impulse makes a new graph, also a change by a macro.
    #[test]
    fn a_new_graph_comes_after_the_impulse() {
        let (mut controller, id) = controller();
        // The first picture alone changes no sound.
        assert!(!makes_a_graph(&mut controller, id));
        controller.set_device_param(id, STRETCH, 1.5).unwrap();
        assert!(makes_a_graph(&mut controller, id));
        controller.set_device_param(id, WET, 0.7).unwrap();
        assert!(!controller.impulse_jobs.get_mut().changed.contains(&id));

        let rack = DeviceChoice::Builtin(DeviceKind::AudioRack);
        let rack = controller
            .insert_device(ChannelTarget::Master, None, &rack)
            .unwrap();
        let owner = RackOwner::Device(rack);
        if controller.project().rack(owner).unwrap().chains.is_empty() {
            controller.add_rack_chain(owner).unwrap();
        }
        let choice = DeviceChoice::Builtin(DeviceKind::Convolution);
        let inner = controller
            .insert_chain_device(ChainRef::Rack(rack, 0), None, &choice)
            .unwrap();
        for (index, param) in [(0, LENGTH), (1, WET)] {
            let target = MacroTarget::Device(inner, param);
            controller.map_macro(owner, index, target).unwrap();
        }
        assert!(!makes_a_graph(&mut controller, inner));
        controller.set_device_param(rack, 1, 0.5).unwrap();
        assert!(!controller.impulse_jobs.get_mut().changed.contains(&inner));
        controller.set_device_param(rack, 0, 0.5).unwrap();
        assert!(makes_a_graph(&mut controller, inner));
        let picture = controller.impulse_picture(inner).unwrap();
        assert!(picture.range.1 < 0.6 * picture.seconds);
    }

    #[test]
    fn a_file_that_does_not_load_has_no_picture() {
        let (mut controller, id) = controller();
        wait(&mut controller, id, |_| true);
        let file = std::path::PathBuf::from("/no/such/folder/hall.wav");
        controller.set_impulse(id, Some(file)).unwrap();
        assert!(controller.impulse_picture(id).is_none());
        controller.set_impulse(id, None).unwrap();
        assert!(controller.impulse_picture(id).is_some());
        // The result for a removed device goes away.
        controller.set_device_param(id, START, 0.2).unwrap();
        controller.impulse_picture(id);
        controller.remove_device(id).unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while !controller.impulse_jobs.get_mut().pictures.is_empty() {
            controller.impulse_tick();
            assert!(Instant::now() < end, "the picture stays");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
