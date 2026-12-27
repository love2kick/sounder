//! The places of the parameters of the gate, the limiter and the clipper in
//! their common panel, and their hints.

use sounder_dsp::effects::{clipper, gate, limiter};
use sounder_engine::DeviceKind;

/// A line of the history with a handle.
pub(super) struct Line {
    /// The name of the handle for the accessibility tools.
    pub name: &'static str,
    /// The character in the handle.
    pub text: &'static str,
    /// The parameter that the handle changes.
    pub index: usize,
    /// What the parameter does.
    pub help: &'static str,
}

/// The places of the parameters of one of the devices.
pub(super) struct Places {
    /// The threshold or the ceiling. The keys Up and Down move it.
    pub line: Line,
    /// The parameter of the keys Left and Right and its step.
    pub along: Option<(usize, f32)>,
    /// The parameter of the keys Page Up and Page Down in dB.
    pub page: usize,
    /// The parameters of "Reset levels".
    pub levels: &'static [usize],
    /// The groups of the knobs: the parameters and their labels.
    pub knobs: &'static [&'static [(usize, &'static str)]],
    /// The hint of the history.
    pub hint: &'static str,
}

impl Places {
    /// Give the places of a device kind, or `None` for a device without this panel.
    pub(super) fn of(kind: DeviceKind) -> Option<&'static Self> {
        match kind {
            DeviceKind::Gate => Some(&GATE),
            DeviceKind::Limiter => Some(&LIMITER),
            DeviceKind::Clipper => Some(&CLIPPER),
            _ => None,
        }
    }
}

/// The level at which the gate closes: the threshold minus Return.
pub(super) const CLOSING: Line = Line {
    name: "Closing line handle",
    text: "C",
    index: gate::RETURN,
    help: "the gate closes this much under the threshold",
};

/// The gain of the closed gate.
pub(super) const RANGE: Line = Line {
    name: "Range line handle",
    text: "R",
    index: gate::RANGE,
    help: "the gain while the gate is closed",
};

const GATE: Places = Places {
    line: Line {
        name: "Threshold line handle",
        text: "T",
        index: gate::THRESHOLD,
        help: "louder sound opens the gate",
    },
    along: Some((gate::RETURN, 1.0)),
    page: gate::RANGE,
    levels: &[gate::THRESHOLD, gate::RETURN, gate::RANGE],
    knobs: &[
        &[
            (gate::THRESHOLD, "Threshold"),
            (gate::RETURN, "Return"),
            (gate::RANGE, "Range"),
        ],
        &[
            (gate::ATTACK, "Attack"),
            (gate::HOLD, "Hold"),
            (gate::RELEASE, "Release"),
        ],
        &[
            (gate::LOW_CUT, "SC low cut"),
            (gate::HIGH_CUT, "SC high cut"),
        ],
    ],
    hint: "The last 5 seconds. Area: the level that the detector hears. Line from the top: the gain. \
           Strip at the bottom: the gate is open, or weak in the hold time. Dashed lines: the gate \
           opens at \"T\" and closes at \"C\".\nRight-click for the menu.",
};

const CUT_HINT: &str = "The last 5 seconds after Gain. Area: the output. Part over it in the warning \
                        color: the sound that is gone. Dashed line: the ceiling.\nRight-click for \
                        the menu.";

const LIMITER: Places = Places {
    line: Line {
        name: "Ceiling line handle",
        text: "C",
        index: limiter::CEILING,
        help: "no peak of the output goes over it",
    },
    along: None,
    page: limiter::GAIN,
    levels: &[limiter::GAIN, limiter::CEILING],
    knobs: &[
        &[(limiter::GAIN, "Gain"), (limiter::CEILING, "Ceiling")],
        &[
            (limiter::RELEASE, "Release"),
            (limiter::LOOKAHEAD, "Lookahead"),
        ],
    ],
    hint: CUT_HINT,
};

const CLIPPER: Places = Places {
    line: Line {
        name: "Ceiling line handle",
        text: "C",
        index: clipper::CEILING,
        help: "no sample of the output goes over it",
    },
    along: Some((clipper::KNEE, 0.05)),
    page: clipper::GAIN,
    levels: &[clipper::GAIN, clipper::CEILING, clipper::KNEE],
    knobs: &[
        &[
            (clipper::GAIN, "Gain"),
            (clipper::CEILING, "Ceiling"),
            (clipper::KNEE, "Knee"),
        ],
        &[(clipper::MIX, "Mix")],
    ],
    hint: CUT_HINT,
};

/// Tell what the control with a label does.
pub(super) fn control_hint(label: &str) -> &'static str {
    match label {
        "Threshold" => "Threshold: the gate opens when the detector hears a level over it",
        "Return" => {
            "Return: the gate closes this much under the threshold. More of it stops a flutter"
        }
        "Range" => "Range: the gain while the gate is closed. -80 dB is silence",
        "Attack" => "Attack: the time in which the gate opens",
        "Hold" => "Hold: the time that the gate stays open after the level fell",
        "Release" => "Release: the time in which the gain comes back",
        "Lookahead" => "Lookahead: the gain falls before a peak comes. It is latency",
        "Gain" => {
            "Gain: the gain before the cut. More gain gives a louder sound and more cut peaks"
        }
        "Ceiling" => "Ceiling: the highest peak of the output",
        "Knee" => "Knee: 0 % cuts hard, more bends the curve softly before the ceiling",
        "Mix" => "Mix: less than 100 % adds the dry sound",
        "SC low cut" => {
            "Side-chain low cut: the detector does not hear the bass, so a kick does not open the \
             gate. The sound itself keeps it. 20 Hz is off"
        }
        _ => {
            "Side-chain high cut: the detector does not hear the high sound, so a hi-hat does not \
             open the gate. The sound itself keeps it. 20 kHz is off"
        }
    }
}
