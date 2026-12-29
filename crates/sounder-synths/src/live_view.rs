//! Values of a synth that change with the sound, for the live pictures in the window.
//!
//! The synth tells the number of its values ([`crate::SynthDef::LIVE_VALUES`]) and their meaning.
//! While a window reads them, the audio thread writes all values about 100 times in one second
//! into atomics of the instance. Each read asks for the values of the next [`WATCH_FRAMES`]
//! frames, so the work ends by itself when no window looks. A small CLAP extension of Sounder
//! ([`PluginLiveView`]) gives the values to the host. No side waits for the other one.

use std::ffi::CStr;
use std::sync::atomic::{AtomicU32, Ordering, fence};

use clack_plugin::extensions::prelude::*;
use clack_plugin::plugin::PluginShared;

/// The frames for which the audio thread writes the values after a read: a quarter of a second or
/// more.
const WATCH_FRAMES: u32 = 48_000;

/// The least frames between two writes: 10 ms at 48 kHz.
pub const WRITE_FRAMES: u32 = 480;

/// The tries of a read while the audio thread writes at the same time.
const TRIES: usize = 4;

/// The live values of one instance. The audio thread writes them, any thread reads them.
#[derive(Debug, Default)]
pub struct LiveView {
    /// The values as `f32` bits.
    values: Box<[AtomicU32]>,
    /// Goes up by 2 with each write. It is odd during a write, and 0 before the first one.
    count: AtomicU32,
    /// The frames until the audio thread stops to write.
    watch: AtomicU32,
}

impl LiveView {
    /// Make a view with `values` values. 0 for a synth without live values.
    pub fn new(values: usize) -> Self {
        Self {
            values: (0..values).map(|_| AtomicU32::new(0)).collect(),
            ..Self::default()
        }
    }

    /// Tell that a block of `frames` begins. Give `true` while a window looks at the values.
    pub fn pass(&self, frames: u32) -> bool {
        let left = self.watch.load(Ordering::Relaxed);
        if left == 0 {
            return false;
        }
        // A read in this moment sets the time again: its value stays.
        let _ = self.watch.compare_exchange(
            left,
            left.saturating_sub(frames),
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        true
    }

    /// Write all values. Only the audio thread calls this.
    pub fn write(&self, values: &[f32]) {
        let count = self.count.load(Ordering::Relaxed);
        self.count.store(count.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (slot, value) in self.values.iter().zip(values) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
        self.count.store(count.wrapping_add(2), Ordering::Release);
    }

    /// Read the values of one write into `out` and ask for the next ones. Give the count of the
    /// write: the same count means the same values. `None` before the first write.
    pub fn read(&self, out: &mut [f32]) -> Option<u32> {
        if self.values.is_empty() {
            return None;
        }
        self.watch.store(WATCH_FRAMES, Ordering::Relaxed);
        for _ in 0..TRIES {
            let count = self.count.load(Ordering::Acquire);
            if count == 0 {
                return None;
            }
            for (out, slot) in out.iter_mut().zip(&self.values) {
                *out = f32::from_bits(slot.load(Ordering::Relaxed));
            }
            fence(Ordering::Acquire);
            if count.is_multiple_of(2) && self.count.load(Ordering::Relaxed) == count {
                return Some(count);
            }
            std::hint::spin_loop();
        }
        None
    }
}

/// The function table of the extension.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct RawLiveView {
    /// Read the values (see [`LiveView::read`]) into a list with a length. Give the count, or 0
    /// for no values. Any thread can call it.
    read: Option<unsafe extern "C" fn(*const clap_plugin, *mut f32, u32) -> u32>,
}

/// The plugin side of the extension `org.sounder.live-view/1`.
#[derive(Copy, Clone)]
pub struct PluginLiveView(RawExtension<PluginExtensionSide, RawLiveView>);

// SAFETY: the identifier belongs to this extension only, and its table is `RawLiveView`.
unsafe impl Extension for PluginLiveView {
    const IDENTIFIERS: &[&CStr] = &[c"org.sounder.live-view/1"];
    type ExtensionSide = PluginExtensionSide;

    unsafe fn from_raw(raw: RawExtension<Self::ExtensionSide>) -> Self {
        // SAFETY: the caller guarantees that the pointer has the type of the identifier.
        Self(unsafe { raw.cast() })
    }
}

impl PluginLiveView {
    /// The extension pointer: the host turns it into the table for [`Self::read`].
    pub fn raw(&self) -> &RawExtension<PluginExtensionSide, RawLiveView> {
        &self.0
    }

    /// Read the live values of `plugin` into `out` with its table `raw` (see [`LiveView::read`]).
    ///
    /// # Safety
    ///
    /// `plugin` must be the live plugin instance that gave `raw`.
    pub unsafe fn read(
        raw: &RawLiveView,
        plugin: *const clap_plugin,
        out: &mut [f32],
    ) -> Option<u32> {
        let length = u32::try_from(out.len()).ok()?;
        // SAFETY: the caller guarantees that the plugin lives and that the table is its own. The
        // list has the given length.
        let count = unsafe { raw.read?(plugin, out.as_mut_ptr(), length) };
        (count != 0).then_some(count)
    }
}

/// The shared data of a plugin with live values.
pub trait LiveViewSource {
    /// The live values of the instance.
    fn live_view(&self) -> &LiveView;
}

// SAFETY: the table is the `repr(C)` type of the identifier of `PluginLiveView`.
unsafe impl<P> ExtensionImplementation<P> for PluginLiveView
where
    for<'a> P: Plugin<Shared<'a>: LiveViewSource + PluginShared<'a>>,
{
    const IMPLEMENTATION: RawExtensionImplementation =
        RawExtensionImplementation::new(&RawLiveView {
            read: Some(read::<P>),
        });
}

/// Read the live values of `plugin`, for the host.
///
/// # Safety
///
/// `plugin` must be a live instance of the plugin type `P`, and `out` a list of `length` values.
unsafe extern "C" fn read<P>(plugin: *const clap_plugin, out: *mut f32, length: u32) -> u32
where
    for<'a> P: Plugin<Shared<'a>: LiveViewSource>,
{
    if out.is_null() {
        return 0;
    }
    // SAFETY: the caller guarantees the list and its length.
    let out = unsafe { std::slice::from_raw_parts_mut(out, length as usize) };
    // SAFETY: the caller guarantees that the plugin is a live instance of `P`.
    let count = unsafe {
        PluginWrapper::<P>::handle(plugin, |plugin| Ok(plugin.shared().live_view().read(out)))
    };
    count.flatten().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_read_asks_for_values_and_the_work_ends_without_reads() {
        let view = LiveView::new(3);
        let mut out = [0.0; 3];
        assert!(!view.pass(512), "nobody looks");
        assert_eq!(view.read(&mut out), None);
        assert!(view.pass(512));
        view.write(&[0.5, -1.0, 440.0]);
        let first = view.read(&mut out).unwrap();
        assert_eq!(out, [0.5, -1.0, 440.0]);
        assert_eq!(view.read(&mut out), Some(first), "the same values");
        view.write(&[0.0; 3]);
        assert_ne!(view.read(&mut out), Some(first));
        let blocks = (0..1_000).take_while(|_| view.pass(512)).count();
        assert_eq!(blocks, (WATCH_FRAMES as usize).div_ceil(512));
    }

    #[test]
    fn a_view_without_values_does_no_work() {
        let view = LiveView::new(0);
        assert_eq!(view.read(&mut []), None);
        assert!(!view.pass(512));
    }

    /// Each read has the values of one write, also while the other thread writes.
    #[test]
    fn a_read_never_mixes_two_writes() {
        let view = Arc::new(LiveView::new(64));
        let writer = Arc::clone(&view);
        let thread = std::thread::spawn(move || {
            for n in 0..20_000 {
                writer.write(&[n as f32; 64]);
            }
        });
        let mut out = [0.0; 64];
        while !thread.is_finished() {
            if view.read(&mut out).is_some() {
                assert!(out.iter().all(|value| *value == out[0]), "{out:?}");
            }
        }
        thread.join().unwrap();
    }
}
