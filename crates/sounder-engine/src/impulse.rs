//! The impulses of the convolution reverbs: the files that the application
//! loaded and the finished parts for the engine.
//!
//! The parts of an impulse take some milliseconds. So a graph with the same
//! impulse as a running one uses the same parts, and the application can make the
//! parts of a new impulse on a worker thread before it makes the graph.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use sounder_dsp::Convolution;
use sounder_dsp::effects::convolution::{
    ImpulsePicture, Kernel, Shape, factory_impulse, prepare, space,
};
use sounder_model::DeviceModel;

/// The impulse of a convolution reverb: the left and the right side at the engine rate.
pub type Impulse = Arc<[Vec<f32>; 2]>;

/// The impulse files that the application loaded, by file and sample rate.
///
/// The application puts an impulse here after its import, then makes a new
/// render graph. A convolution reverb with a file that is not here is silent.
pub fn impulses() -> &'static Mutex<HashMap<(PathBuf, u32), Impulse>> {
    static IMPULSES: OnceLock<Mutex<HashMap<(PathBuf, u32), Impulse>>> = OnceLock::new();
    IMPULSES.get_or_init(Mutex::default)
}

/// The place that an impulse comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Source {
    File(PathBuf),
    /// A factory space by its number.
    Space(usize),
}

/// The content of an impulse: two reverbs with the same key have the same sound of the impulse.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImpulseKey {
    source: Source,
    sample_rate: u32,
    /// The bits of the [`Shape`].
    shape: [u32; 5],
}

impl ImpulseKey {
    /// Give the key of a convolution reverb at a sample rate in Hz.
    pub fn new(model: &DeviceModel, sample_rate: u32) -> Self {
        Self {
            source: match &model.impulse {
                Some(file) => Source::File(file.clone()),
                None => Source::Space(space(&model.params)),
            },
            sample_rate,
            shape: Shape::new(&model.params).bits(),
        }
    }

    /// Give the impulse without its changes, or `None` for a file that is not loaded.
    fn source(&self) -> Option<Impulse> {
        static SPACES: OnceLock<Mutex<HashMap<(usize, u32), Impulse>>> = OnceLock::new();
        match &self.source {
            Source::File(file) => {
                let key = (file.clone(), self.sample_rate);
                lock(impulses()).get(&key).cloned()
            }
            Source::Space(space) => {
                let mut spaces = lock(SPACES.get_or_init(Mutex::default));
                let made = spaces.entry((*space, self.sample_rate));
                let make = || Arc::new(factory_impulse(*space, self.sample_rate as f32));
                Some(Arc::clone(made.or_insert_with(make)))
            }
        }
    }

    /// Tell if the source of the impulse is there: a file can still load.
    pub fn is_loaded(&self) -> bool {
        match &self.source {
            Source::File(file) => lock(impulses()).contains_key(&(file.clone(), self.sample_rate)),
            Source::Space(_) => true,
        }
    }
}

/// The finished parts that a graph or the application holds.
fn kernels() -> &'static Mutex<HashMap<ImpulseKey, Weak<Kernel>>> {
    static KERNELS: OnceLock<Mutex<HashMap<ImpulseKey, Weak<Kernel>>>> = OnceLock::new();
    KERNELS.get_or_init(Mutex::default)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // The maps stay valid after a panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Make the parts and the picture of the impulse of a convolution reverb, or
/// give `None` if its file is not loaded. The next graph uses the parts
/// while the caller holds them. This takes up to some 100 ms: call it on a worker thread.
pub fn prepare_impulse(
    model: &DeviceModel,
    sample_rate: u32,
) -> Option<(Arc<Kernel>, ImpulsePicture)> {
    let key = ImpulseKey::new(model, sample_rate);
    let source = key.source()?;
    let shape = Shape::new(&model.params);
    let (kernel, picture) = prepare([&source[0], &source[1]], &shape, sample_rate as f32);
    Some((keep(key, kernel), picture))
}

/// Keep the parts for the graphs that come. The same parts from another thread win.
fn keep(key: ImpulseKey, kernel: Kernel) -> Arc<Kernel> {
    let mut kernels = lock(kernels());
    if let Some(kernel) = kernels.get(&key).and_then(Weak::upgrade) {
        return kernel;
    }
    kernels.retain(|_, kernel| kernel.strong_count() > 0);
    let kernel = Arc::new(kernel);
    kernels.insert(key, Arc::downgrade(&kernel));
    kernel
}

/// Make a convolution reverb for a device model. Call this in the UI thread.
pub(crate) fn convolution_device(model: &DeviceModel, sample_rate: u32) -> Convolution {
    let key = ImpulseKey::new(model, sample_rate);
    let made = lock(kernels()).get(&key).and_then(Weak::upgrade);
    let rate = sample_rate as f32;
    let kernel = made
        .or_else(|| prepare_impulse(model, sample_rate).map(|(kernel, _)| kernel))
        .unwrap_or_else(|| Arc::new(Kernel::new([&[], &[]], rate)));
    Convolution::with_kernel(rate, &model.params, kernel)
}

#[cfg(test)]
mod tests {
    use sounder_dsp::effects::convolution::{PARAMS, PRE_DELAY, SPACE, START};
    use sounder_model::{ChannelTarget, DeviceKind, Project};

    use super::*;

    fn model(changes: &[(usize, f32)]) -> DeviceModel {
        let mut params = sounder_dsp::param::defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        let mut project = Project::new();
        let master = ChannelTarget::Master;
        let id = project.add_device(master, DeviceKind::Convolution, params);
        project.device(id.unwrap()).unwrap().clone()
    }

    /// Only the source and the shape make a new impulse, and the graphs share it.
    #[test]
    fn reverbs_with_the_same_impulse_share_its_parts() {
        let rate = 44_100;
        let first = model(&[(SPACE, 0.0), (START, 0.1)]);
        let (kernel, _) = prepare_impulse(&first, rate).unwrap();
        let others = Arc::strong_count(&kernel);
        let later = model(&[(SPACE, 0.0), (START, 0.1), (PRE_DELAY, 30.0)]);
        let device = convolution_device(&later, rate);
        assert_eq!(Arc::strong_count(&kernel), others + 1);
        drop(device);
        let _other = convolution_device(&model(&[(SPACE, 0.0), (START, 0.2)]), rate);
        assert_eq!(Arc::strong_count(&kernel), others);
        // No one holds the parts: they go.
        let key = ImpulseKey::new(&first, rate);
        drop(kernel);
        assert!(
            lock(kernels())
                .get(&key)
                .is_none_or(|k| k.strong_count() == 0)
        );
    }

    #[test]
    fn a_file_that_is_not_loaded_has_no_impulse() {
        let mut model = model(&[]);
        model.impulse = Some(PathBuf::from("/no/such/folder/p168.wav"));
        assert!(!ImpulseKey::new(&model, 48_000).is_loaded());
        assert!(prepare_impulse(&model, 48_000).is_none());
        // A silent reverb.
        let mut device = convolution_device(&model, 48_000);
        let mut out = (0..4_096).map(|_| sounder_dsp::Device::process(&mut device, 1.0, 1.0));
        assert!(out.by_ref().take(500).all(|x| x == (0.0, 0.0)));
    }
}
