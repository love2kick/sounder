//! The step that a sequencer of a synth plays now, for a picture in the window.
//!
//! The audio thread writes the step into one atomic of the instance after each
//! block. Any thread can read it through a small CLAP extension of Sounder
//! ([`PluginLiveStep`]). A host that does not know the extension never asks for it.

use std::ffi::CStr;
use std::sync::atomic::{AtomicU32, Ordering};

use clack_plugin::extensions::prelude::*;
use clack_plugin::plugin::PluginShared;

/// The code for "no step plays".
const NONE: u32 = 0;

/// Give the code of `step` for a shared atomic: 0 for no step.
pub fn encode_step(step: Option<usize>) -> u32 {
    step.and_then(|step| u32::try_from(step + 1).ok())
        .unwrap_or(NONE)
}

/// Give the step of a code of [`encode_step`].
pub fn decode_step(code: u32) -> Option<usize> {
    code.checked_sub(1).map(|step| step as usize)
}

/// The step that plays now. The audio thread writes it, any thread reads it.
#[derive(Debug, Default)]
pub struct LiveStep(AtomicU32);

impl LiveStep {
    /// Keep `step` as the step that plays now, `None` for no step.
    pub fn set(&self, step: Option<usize>) {
        self.0.store(encode_step(step), Ordering::Relaxed);
    }

    /// Give the step that plays now, if any.
    pub fn get(&self) -> Option<usize> {
        decode_step(self.0.load(Ordering::Relaxed))
    }
}

/// The function table of the extension.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct RawLiveStep {
    /// Give the code of the step (see [`encode_step`]). Any thread can call it.
    get: Option<unsafe extern "C" fn(*const clap_plugin) -> u32>,
}

/// The plugin side of the extension `org.sounder.live-step/1`.
#[derive(Copy, Clone)]
pub struct PluginLiveStep(RawExtension<PluginExtensionSide, RawLiveStep>);

// SAFETY: the identifier belongs to this extension only, and its table is `RawLiveStep`.
unsafe impl Extension for PluginLiveStep {
    const IDENTIFIERS: &[&CStr] = &[c"org.sounder.live-step/1"];
    type ExtensionSide = PluginExtensionSide;

    unsafe fn from_raw(raw: RawExtension<Self::ExtensionSide>) -> Self {
        // SAFETY: the caller guarantees that the pointer has the type of the identifier.
        Self(unsafe { raw.cast() })
    }
}

impl PluginLiveStep {
    /// The extension pointer: the host turns it into the table for [`Self::read`].
    pub fn raw(&self) -> &RawExtension<PluginExtensionSide, RawLiveStep> {
        &self.0
    }

    /// Give the step that `plugin` plays now, if any, with its table `raw`.
    ///
    /// # Safety
    ///
    /// `plugin` must be the live plugin instance that gave `raw`.
    pub unsafe fn read(raw: &RawLiveStep, plugin: *const clap_plugin) -> Option<usize> {
        // SAFETY: the caller guarantees that the plugin lives and that the table is its own.
        raw.get.and_then(|get| decode_step(unsafe { get(plugin) }))
    }
}

/// The shared data of a plugin with a live step.
pub trait LiveStepSource {
    /// The live step of the instance.
    fn live_step(&self) -> &LiveStep;
}

// SAFETY: the table is the `repr(C)` type of the identifier of `PluginLiveStep`.
unsafe impl<P> ExtensionImplementation<P> for PluginLiveStep
where
    for<'a> P: Plugin<Shared<'a>: LiveStepSource + PluginShared<'a>>,
{
    const IMPLEMENTATION: RawExtensionImplementation =
        RawExtensionImplementation::new(&RawLiveStep {
            get: Some(get::<P>),
        });
}

/// Give the code of the live step of `plugin`, for the host.
///
/// # Safety
///
/// `plugin` must be a live instance of the plugin type `P`.
unsafe extern "C" fn get<P>(plugin: *const clap_plugin) -> u32
where
    for<'a> P: Plugin<Shared<'a>: LiveStepSource>,
{
    // SAFETY: the caller guarantees that the plugin is a live instance of `P`.
    let step = unsafe {
        PluginWrapper::<P>::handle(plugin, |plugin| Ok(plugin.shared().live_step().get()))
    };
    encode_step(step.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_goes_through_the_atomic() {
        let live = LiveStep::default();
        assert_eq!(live.get(), None);
        for step in [Some(0), Some(63), None] {
            live.set(step);
            assert_eq!(live.get(), step);
            assert_eq!(decode_step(encode_step(step)), step);
        }
    }
}
