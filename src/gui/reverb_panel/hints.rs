//! What each control does.

use sounder_dsp::effects::reverb::{self, Kind};

/// Tell what a control does.
pub(super) fn control_hint(kind: Kind, index: usize) -> &'static str {
    match index {
        reverb::SIZE if kind == Kind::Classic => "Size sets the decay time in Classic",
        reverb::SIZE => "Room size. The decay time is Decay",
        reverb::DAMPING => "Damping: the high sound decays faster",
        reverb::WIDTH => "Width: 0 % is a mono reverb",
        reverb::PRE_DELAY => "Pre-delay: the time before the first reflection",
        reverb::MIX => "Mix: the dry sound against the wet sound",
        reverb::DECAY => "Decay: the time in which the tail loses 60 dB",
        reverb::BALANCE => "Balance: -100 % is only the early reflections, 100 % only the tail",
        reverb::DIFFUSION => "Diffusion: more gives a softer, denser start of the tail",
        reverb::MODULATION => {
            "Moves the tail a little, so it does not ring. It shortens the decay above 8 kHz"
        }
        reverb::LOW_DECAY => "Low decay: the decay of the low sound, as a factor of Decay",
        reverb::LOW_FREQ => "Low freq: Low decay acts under this frequency",
        reverb::HIGH_FREQ => "High freq: Damping acts above this frequency",
        reverb::LOW_CUT => "Low cut of the wet sound. 20 Hz is off",
        reverb::HIGH_CUT => "High cut of the wet sound. 20 kHz is off",
        _ => "Ducking: the wet sound goes down while the input is loud",
    }
}
