//! What the controls of a band do.

use sounder_dsp::effects::distortion::{self, Kind};

use super::NO_DRIVE;

/// Tell what a control of the page "Dynamics" does.
pub(super) fn shaping_hint(place: &distortion::BandParams, index: usize) -> Option<&'static str> {
    let hints = [
        (
            place.gate,
            "Gate: the band opens when the input of the device is louder than this level. \
             -80 dB is off",
        ),
        (
            place.gate_amount,
            "Amount: 100 % silences the parts under the threshold, -100 % the parts above it",
        ),
        (
            place.gate_release,
            "Release: the time in which the gate closes",
        ),
        (
            place.dynamics,
            "Dynamics: to the left Thick (lifts quiet parts), to the right Sharp (louder \
             attacks, shorter tails)",
        ),
        (
            place.feedback,
            "Feedback: a part of the output goes back to the input and rings. It ends 2 s after \
             the input",
        ),
        (
            place.feedback_freq,
            "Freq: the tone at which the feedback rings",
        ),
        (
            place.spread,
            "Spread: 0 % is a mono feedback, 100 % keeps left and right apart, -100 % crosses them",
        ),
        (
            place.width,
            "Width: 0 % is mono, 100 % leaves the image as it is, 200 % is wide",
        ),
    ];
    let hint = hints.into_iter().find(|(own, _)| *own == index);
    hint.map(|(_, hint)| hint)
}

/// Tell what Shape does for a type.
pub(super) fn shape_hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Clean => NO_DRIVE,
        Kind::Soft => "Shape: the lower half clips earlier (even harmonics)",
        Kind::Tube => "Shape: the offset of the tube (more even harmonics)",
        Kind::Hard => "Shape: the width of the knee. 0 % is a hard clip",
        Kind::Fuzz => "Shape: a dead zone. The end of a note breaks up",
        Kind::Fold => "Shape: from a round fold to a sharp fold",
        Kind::Rectify => "Shape: turns the lower half up. 100 % is one octave higher",
        Kind::Crush => "Shape: fewer steps",
        Kind::Cross => "Shape: the gap around zero (thin and buzzy)",
        Kind::Slew => "Shape: slower changes (dull and soft)",
    }
}
