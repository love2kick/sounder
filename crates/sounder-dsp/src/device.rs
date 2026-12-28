//! The device interface: one interface for effects and instruments.
//!
//! A device has a fixed list of parameters (see [`crate::ParamInfo`]). The
//! project model keeps the parameter values as plain data: that is the saved
//! state of a device. A new device instance gets the values with
//! [`load_params`].
//!
//! The engine processes one frame at a time, because the transport and the
//! clip launches are exact to the sample. Thus [`Device::process`] takes one
//! stereo frame. [`Device::process_block`] processes a block with the same
//! result, for benchmarks and for a later block engine.

use crate::trace::TracePoint;
use crate::transport::TransportInfo;

/// A unit that changes or makes a stereo signal.
///
/// All methods run in the audio thread: they must not allocate, lock or do I/O.
pub trait Device: Send {
    /// Change parameter `index`. An index out of range does nothing.
    ///
    /// A continuous parameter moves to the new value in a short ramp, so a
    /// change has no zipper noise.
    fn set_param(&mut self, index: usize, value: f32);

    /// Process one stereo frame. Give the output frame.
    fn process(&mut self, left: f32, right: f32) -> (f32, f32);

    /// Process a block of frames in place.
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            (*l, *r) = self.process(*l, *r);
        }
    }

    /// Process stereo frames in place with the same result as [`Device::process`]
    /// for each frame.
    ///
    /// The device chain of the engine calls it for each part of a block. A
    /// device that has work it does not need in each frame overrides it.
    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        for frame in frames {
            *frame = self.process(frame.0, frame.1);
        }
    }

    /// Tell if the device is at rest: silence in gives silence out, and no
    /// state moves on in silence (no LFO, no envelope that still recovers, no
    /// echo that waits in a delay line). Then the engine can skip blocks of a
    /// silent track while the song plays, with the same sound. The default is
    /// `false`.
    fn at_rest(&self) -> bool {
        false
    }

    /// Tell if a sound waits in the device and comes out later, after a time
    /// of silence at the output (an echo). The engine does not let the device
    /// sleep then, also not while the transport stops. The default is `false`.
    fn has_echo(&self) -> bool {
        false
    }

    /// Move over `frames` frames of silence (see [`crate::silence`]) at the
    /// input without a call for each frame, and give `true`.
    ///
    /// A device gives `true` only if [`Device::process`] would give silence for
    /// each of the frames. Its state is then the same as after these calls: an
    /// LFO and an envelope run on, bit for bit. If this is not certain (a tail, a
    /// ramp), the device gives `false` and changes nothing.
    /// The default is `false`: the engine then calls [`Device::process_frames`].
    fn skip_silence(&mut self, frames: usize) -> bool {
        let _ = frames;
        false
    }

    /// The delay of the output in frames. The engine compensates it.
    ///
    /// The value must not change after the device is made: a change of the
    /// latency needs a new device.
    fn latency(&self) -> u32 {
        0
    }

    /// Tell the device the tempo in quarter notes per minute. Tempo-synced devices use it.
    fn set_tempo(&mut self, _bpm: f64) {}

    /// Tell the device the transport at the first frame of the next frames.
    ///
    /// The engine calls it at the start of each graph block and after each
    /// jump. Plugins and devices that follow the song position use it.
    fn set_transport(&mut self, _transport: &TransportInfo) {}

    /// Tell the device how many frames the position of [`Device::set_transport`]
    /// is ahead of its input: the latency compensation reads the song ahead,
    /// and the devices before this one delay the audio.
    ///
    /// A device that cuts the audio on the grid to the frame uses it. The
    /// others follow the transport as it is.
    fn set_transport_lead(&mut self, _frames: i64) {}

    /// Tell the device that a note of its track starts `frames` frames after the first frame of
    /// the next [`Device::process_frames`]. The modulators start again there.
    fn note_start(&mut self, _frames: usize) {}

    /// Clear the internal state (delay lines, filter memory, envelopes).
    fn reset(&mut self) {}

    /// End the processing: the device leaves the audio thread and plays no more.
    ///
    /// The audio thread calls it on the devices of a graph that goes back to the UI thread. A
    /// plugin can need this call there. Does not allocate or free memory. The default does nothing.
    fn stop_processing(&mut self) {}

    /// The ID of the plugin instance behind the device, or 0 for a built-in device.
    ///
    /// A graph swap moves a device to the new graph only if the IDs are the
    /// same. Thus a new plugin instance never gets the state of an old one.
    fn instance_key(&self) -> u64 {
        0
    }

    /// Tell if the device is a plugin, or holds one. A plugin runs only on
    /// the audio thread. A built-in device with a state key (the convolution
    /// reverb) is no plugin.
    fn is_plugin(&self) -> bool {
        false
    }

    /// Tell if the device must run on the audio thread, not on a worker
    /// thread. A plugin must, except a built-in Sounder synth in this
    /// process: it is part of the program, like a built-in device.
    fn needs_audio_thread(&self) -> bool {
        self.is_plugin()
    }

    /// Set all parameters, for example after a graph swap. Does not allocate.
    ///
    /// The default calls [`Self::set_param`] for each value. A plugin sends
    /// the values over the next blocks instead, so a full event list of one
    /// block loses no value.
    fn set_params(&mut self, params: &[f32]) {
        for (index, value) in params.iter().enumerate() {
            self.set_param(index, *value);
        }
    }

    /// Tell if the device is a stand-in for a running plugin instance. A
    /// graph swap gives it the running instance with the same
    /// [`Self::instance_key`].
    fn is_stand_in(&self) -> bool {
        false
    }

    /// Give the side-chain input frame for the next [`Self::process`] call.
    ///
    /// The engine calls it before each frame only for a device with a
    /// side-chain source. Dynamics devices use it for their detector instead
    /// of the input.
    fn set_sidechain(&mut self, _left: f32, _right: f32) {}

    /// The current gain reduction in dB: 0 or less. Only dynamics devices reduce the gain.
    ///
    /// The engine reads it once in each block for the meter of the device.
    fn gain_reduction(&self) -> f32 {
        0.0
    }

    /// Tell the device if a panel shows the history of its levels. A device
    /// without a detector does nothing. The sound does not change.
    fn set_traced(&mut self, _on: bool) {}

    /// Give the levels since the last call, a time of `seconds` seconds, while
    /// [`Device::set_traced`] is on. The default is `None`.
    fn take_trace(&mut self, _seconds: f32) -> Option<TracePoint> {
        None
    }

    /// Give a value that the window shows on the display of the device, for
    /// example the cutoff that an LFO moves. The default (`NaN`) shows nothing.
    fn display_value(&self) -> f32 {
        f32::NAN
    }

    /// Give the output of a modulator (see [`crate::modulator`]), or `None`
    /// for a device that is not one. The render graph reads it at each
    /// automation read and moves the targets of the modulator.
    fn modulation(&self) -> Option<f32> {
        None
    }

    /// Tell if [`Device::modulation`] goes from -1 to 1 now (else from 0 to 1).
    fn modulation_is_bipolar(&self) -> bool {
        true
    }

    /// Give the values of a loudness meter, or `None` for a device that does not measure now.
    fn loudness(&self) -> Option<crate::loudness::Loudness> {
        None
    }

    /// Start the values of [`Device::loudness`] again. The sound does not change.
    fn reset_loudness(&mut self) {}

    /// Give the device as [`std::any::Any`], so a graph swap can find a
    /// device type of another crate (a Sounder Patch effect) and move its
    /// program into the running device. The default is `None`.
    fn device_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }
}

/// Set all parameters of a device from saved values. A missing value keeps the current value.
pub fn load_params(device: &mut dyn Device, values: &[f32]) {
    for (index, value) in values.iter().enumerate() {
        device.set_param(index, *value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device that adds its parameter 0 to both sides.
    struct Offset(f32);

    impl Device for Offset {
        fn set_param(&mut self, index: usize, value: f32) {
            if index == 0 {
                self.0 = value;
            }
        }

        fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
            (left + self.0, right + self.0)
        }
    }

    #[test]
    fn block_gives_same_result_as_frames() {
        let mut device = Offset(0.5);
        let mut left = [0.0, 1.0];
        let mut right = [2.0, 3.0];
        device.process_block(&mut left, &mut right);
        assert_eq!(left, [0.5, 1.5]);
        assert_eq!(right, [2.5, 3.5]);
    }

    #[test]
    fn load_params_sets_values() {
        let mut device = Offset(0.0);
        load_params(&mut device, &[0.25, 9.0]);
        assert_eq!(device.process(0.0, 0.0), (0.25, 0.25));
    }
}
