//! The places of the parameters of the two compressors in their common panel, and their hints.

use sounder_dsp::effects::{compressor, glue};

/// The places of the parameters of one of the two devices.
pub(super) struct Places {
    pub threshold: usize,
    pub ratio: usize,
    pub knee: usize,
    pub makeup: usize,
    pub detector: usize,
    pub cuts: [usize; 2],
    /// The switch next to the detector: its parameter and its hint.
    pub switch: (usize, &'static str),
    /// The first row of the knobs: the parameters and their labels.
    pub dynamics: &'static [(usize, &'static str)],
    /// The second row of the knobs.
    pub output: &'static [(usize, &'static str)],
}

pub(super) const COMPRESSOR: Places = Places {
    threshold: compressor::THRESHOLD,
    ratio: compressor::RATIO,
    knee: compressor::KNEE,
    makeup: compressor::MAKEUP,
    detector: compressor::DETECTOR,
    cuts: [compressor::LOW_CUT, compressor::HIGH_CUT],
    switch: (
        compressor::AUTO_RELEASE,
        "Auto release: after a long loud part the gain comes back slower (8 times Release), after \
         a short peak it comes back with Release",
    ),
    dynamics: &[
        (compressor::THRESHOLD, "Threshold"),
        (compressor::RATIO, "Ratio"),
        (compressor::KNEE, "Knee"),
        (compressor::ATTACK, "Attack"),
        (compressor::RELEASE, "Release"),
        (compressor::LOOKAHEAD, "Lookahead"),
    ],
    output: &[
        (compressor::MAKEUP, "Makeup"),
        (compressor::MIX, "Mix"),
        (compressor::LOW_CUT, "SC low cut"),
        (compressor::HIGH_CUT, "SC high cut"),
    ],
};

pub(super) const GLUE: Places = Places {
    threshold: glue::THRESHOLD,
    ratio: glue::RATIO,
    knee: glue::KNEE,
    makeup: glue::MAKEUP,
    detector: glue::DETECTOR,
    cuts: [glue::LOW_CUT, glue::HIGH_CUT],
    switch: (
        glue::SOFT_CLIP,
        "Soft clip: round off the peaks of the output under 0 dBFS",
    ),
    dynamics: &[
        (glue::THRESHOLD, "Threshold"),
        (glue::RATIO, "Ratio"),
        (glue::KNEE, "Knee"),
        (glue::ATTACK, "Attack"),
        (glue::RELEASE, "Release"),
    ],
    output: &[
        (glue::RANGE, "Range"),
        (glue::MAKEUP, "Makeup"),
        (glue::MIX, "Mix"),
        (glue::LOW_CUT, "SC low cut"),
        (glue::HIGH_CUT, "SC high cut"),
    ],
};

/// Tell what the control with a label does.
pub(super) fn control_hint(label: &str) -> &'static str {
    match label {
        "Threshold" => "Threshold: sound over this level gets quieter",
        "Ratio" => "Ratio: 4:1 lets 1 dB of each 4 dB over the threshold through",
        "Knee" => "Knee: a wide knee starts to compress softly under the threshold",
        "Attack" => "Attack: the time in which the gain goes down",
        "Release" => "Release: the time in which the gain comes back",
        "Lookahead" => "Lookahead: the gain falls before a peak comes. It is latency",
        "Range" => "Range: the most gain reduction",
        "Makeup" => "Makeup: the gain of the compressed sound",
        "Mix" => "Mix: less than 100 % adds the dry sound (parallel compression)",
        "SC low cut" => {
            "Side-chain low cut: the detector does not hear the bass. The sound itself keeps it. \
             20 Hz is off"
        }
        _ => {
            "Side-chain high cut: the detector does not hear the high sound. The sound itself \
             keeps it. 20 kHz is off"
        }
    }
}
