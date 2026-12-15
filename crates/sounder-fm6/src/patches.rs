//! The factory patches of FM6, written in the units of the voice format.
//!
//! All patches are original: they are made for Sounder, not copied from a
//! patch of the reference. Each patch is also a voice of the factory bank
//! (`presets/org.sounder.fm6/FM6 Factory.syx`).

use crate::sysex::{self, OPERATOR_SIZE, Voice};

/// The settings of one operator in the units of the voice format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Op {
    /// The envelope rates 1 to 4 (0 to 99).
    pub rates: [u8; 4],
    /// The envelope levels 1 to 4 (0 to 99).
    pub levels: [u8; 4],
    /// The break point of the key scaling (0 to 99, 39 is middle C).
    pub break_point: u8,
    /// The left and right key scaling depths (0 to 99).
    pub depths: [u8; 2],
    /// The left and right key scaling curves: 0 -lin, 1 -exp, 2 +exp, 3 +lin.
    pub curves: [u8; 2],
    /// The keyboard rate scaling (0 to 7).
    pub rate_scaling: u8,
    /// The amplitude modulation sensitivity (0 to 3).
    pub amp_mod: u8,
    /// The velocity sensitivity (0 to 7).
    pub velocity: u8,
    /// The output level (0 to 99).
    pub level: u8,
    /// Tells if the frequency is fixed (not from the key).
    pub fixed: bool,
    /// The coarse frequency (0 to 31).
    pub coarse: u8,
    /// The fine frequency (0 to 99).
    pub fine: u8,
    /// The detune (-7 to 7).
    pub detune: i8,
}

/// Make an operator with a frequency ratio `coarse`, an output level and an envelope.
pub const fn op(coarse: u8, level: u8, rates: [u8; 4], levels: [u8; 4]) -> Op {
    Op {
        rates,
        levels,
        break_point: 39,
        depths: [0, 0],
        curves: [0, 0],
        rate_scaling: 0,
        amp_mod: 0,
        velocity: 0,
        level,
        fixed: false,
        coarse,
        fine: 0,
        detune: 0,
    }
}

/// An operator that is silent.
pub const OFF: Op = op(1, 0, [99, 99, 99, 99], [99, 99, 99, 0]);

impl Op {
    /// Give the operator with the fine frequency `fine`.
    pub const fn fine(mut self, fine: u8) -> Self {
        self.fine = fine;
        self
    }

    /// Give the operator with the detune `detune`.
    pub const fn det(mut self, detune: i8) -> Self {
        self.detune = detune;
        self
    }

    /// Give the operator with the velocity sensitivity `velocity`.
    pub const fn vel(mut self, velocity: u8) -> Self {
        self.velocity = velocity;
        self
    }

    /// Give the operator with the keyboard rate scaling `scaling`.
    pub const fn rs(mut self, scaling: u8) -> Self {
        self.rate_scaling = scaling;
        self
    }

    /// Give the operator with the amplitude modulation sensitivity `sensitivity`.
    pub const fn ams(mut self, sensitivity: u8) -> Self {
        self.amp_mod = sensitivity;
        self
    }

    /// Give the operator with a fixed frequency.
    pub const fn fixed(mut self) -> Self {
        self.fixed = true;
        self
    }

    /// Give the operator with a key level scaling: break point, depths and curves.
    pub const fn scale(mut self, break_point: u8, depths: [u8; 2], curves: [u8; 2]) -> Self {
        self.break_point = break_point;
        self.depths = depths;
        self.curves = curves;
        self
    }

    /// Give the 21 bytes of the operator in the voice format.
    fn bytes(&self) -> [u8; OPERATOR_SIZE] {
        let r = self.rates;
        let l = self.levels;
        [
            r[0],
            r[1],
            r[2],
            r[3],
            l[0],
            l[1],
            l[2],
            l[3],
            self.break_point,
            self.depths[0],
            self.depths[1],
            self.curves[0],
            self.curves[1],
            self.rate_scaling,
            self.amp_mod,
            self.velocity,
            self.level,
            u8::from(self.fixed),
            self.coarse,
            self.fine,
            (self.detune + 7) as u8,
        ]
    }
}

/// The LFO settings of a patch in the units of the voice format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lfo {
    /// The speed (0 to 99).
    pub speed: u8,
    /// The delay (0 to 99).
    pub delay: u8,
    /// The pitch modulation depth (0 to 99).
    pub pitch_depth: u8,
    /// The amplitude modulation depth (0 to 99).
    pub amp_depth: u8,
    /// The wave: 0 triangle, 1 saw down, 2 saw up, 3 square, 4 sine, 5 sample and hold.
    pub wave: u8,
    /// The pitch modulation sensitivity (0 to 7).
    pub pitch_sens: u8,
}

/// The LFO of the init voice: no modulation.
pub const LFO_OFF: Lfo = Lfo {
    speed: 35,
    delay: 0,
    pitch_depth: 0,
    amp_depth: 0,
    wave: 0,
    pitch_sens: 3,
};

/// A sine vibrato that comes after a delay.
pub const fn vibrato(speed: u8, delay: u8, depth: u8) -> Lfo {
    Lfo {
        speed,
        delay,
        pitch_depth: depth,
        amp_depth: 0,
        wave: 4,
        pitch_sens: 3,
    }
}

/// A sine tremolo (amplitude modulation) without delay.
pub const fn tremolo(speed: u8, depth: u8) -> Lfo {
    Lfo {
        speed,
        delay: 0,
        pitch_depth: 0,
        amp_depth: depth,
        wave: 4,
        pitch_sens: 3,
    }
}

/// The pitch envelope without a pitch change.
pub const PITCH_FLAT: [u8; 8] = [99, 99, 99, 99, 50, 50, 50, 50];

/// One patch: the settings of a voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patch {
    /// The name (at most 10 characters: the voice format keeps 10).
    pub name: &'static str,
    /// The algorithm (1 to 32).
    pub algorithm: u8,
    /// The feedback (0 to 7).
    pub feedback: u8,
    /// Operators 1 to 6.
    pub ops: [Op; 6],
    /// The pitch envelope: rates 1 to 4, then levels 1 to 4.
    pub pitch: [u8; 8],
    /// The LFO.
    pub lfo: Lfo,
    /// The transpose in semitones (-24 to 24).
    pub transpose: i8,
}

impl Patch {
    /// Give the voice of the patch. Operator and LFO key sync are on, as in the init voice.
    pub fn voice(&self) -> Voice {
        let mut data = [0; sysex::VOICE_SIZE];
        for (index, op) in self.ops.iter().enumerate() {
            let start = sysex::operator_offset(index + 1);
            data[start..start + OPERATOR_SIZE].copy_from_slice(&op.bytes());
        }
        data[126..134].copy_from_slice(&self.pitch);
        let lfo = self.lfo;
        data[134..145].copy_from_slice(&[
            self.algorithm - 1,
            self.feedback,
            1,
            lfo.speed,
            lfo.delay,
            lfo.pitch_depth,
            lfo.amp_depth,
            1,
            lfo.wave,
            lfo.pitch_sens,
            (self.transpose + 24) as u8,
        ]);
        let mut voice = Voice(data);
        voice.set_name(self.name);
        voice
    }
}

/// Make a patch with a flat pitch envelope and no transpose.
const fn patch(name: &'static str, algorithm: u8, feedback: u8, ops: [Op; 6], lfo: Lfo) -> Patch {
    Patch {
        name,
        algorithm,
        feedback,
        ops,
        pitch: PITCH_FLAT,
        lfo,
        transpose: 0,
    }
}

/// The init voice: operator 1 alone, a sine.
pub const INIT: Patch = patch(
    "Init",
    1,
    0,
    [
        op(1, 99, [99, 99, 99, 99], [99, 99, 99, 0]),
        OFF,
        OFF,
        OFF,
        OFF,
        OFF,
    ],
    LFO_OFF,
);

/// The envelope of a sustained organ.
const ORGAN_RATES: [u8; 4] = [99, 99, 99, 85];
/// The levels of a sustained organ.
const ORGAN_LEVELS: [u8; 4] = [99, 99, 99, 0];

/// The rates of a slow pad.
const PAD_RATES: [u8; 4] = [30, 25, 25, 40];

/// The 32 factory patches, in the order of the factory bank.
pub const PATCHES: [Patch; 32] = [
    patch(
        "Tine Piano",
        5,
        6,
        [
            op(1, 92, [96, 25, 25, 67], [99, 75, 0, 0])
                .vel(2)
                .rs(3)
                .scale(60, [0, 30], [0, 0]),
            op(14, 58, [95, 50, 35, 78], [99, 75, 0, 0]).vel(7).rs(3),
            op(1, 89, [95, 20, 20, 50], [99, 95, 0, 0])
                .vel(2)
                .rs(3)
                .det(2),
            op(1, 80, [95, 29, 20, 50], [99, 95, 0, 0])
                .vel(6)
                .rs(3)
                .det(-2),
            op(1, 87, [95, 20, 20, 50], [99, 95, 0, 0])
                .vel(2)
                .rs(3)
                .det(-2),
            op(1, 72, [95, 29, 20, 50], [99, 95, 0, 0]).vel(6).rs(3),
        ],
        vibrato(34, 33, 0),
    ),
    patch(
        "Soft Piano",
        5,
        0,
        [
            op(1, 93, [90, 30, 28, 60], [99, 80, 0, 0]).vel(3).rs(2),
            op(1, 70, [90, 40, 30, 60], [99, 70, 0, 0]).vel(6).rs(2),
            op(1, 88, [90, 30, 28, 60], [99, 80, 0, 0])
                .vel(3)
                .rs(2)
                .det(3),
            op(3, 55, [90, 50, 30, 60], [99, 60, 0, 0]).vel(7).rs(2),
            op(2, 80, [90, 32, 28, 60], [99, 70, 0, 0])
                .vel(3)
                .rs(2)
                .det(-3),
            op(1, 60, [90, 50, 30, 60], [99, 60, 0, 0]).vel(6),
        ],
        LFO_OFF,
    ),
    patch(
        "Reed Piano",
        5,
        0,
        [
            op(1, 93, [95, 35, 25, 65], [99, 85, 0, 0])
                .vel(3)
                .rs(2)
                .ams(1),
            op(1, 78, [95, 45, 35, 65], [99, 70, 0, 0]).vel(7).rs(2),
            op(1, 86, [95, 35, 25, 65], [99, 85, 0, 0])
                .vel(3)
                .det(4)
                .ams(1),
            op(3, 62, [95, 55, 35, 65], [99, 60, 0, 0]).vel(7),
            OFF,
            OFF,
        ],
        tremolo(32, 12),
    ),
    patch(
        "Bright EP",
        5,
        6,
        [
            op(1, 92, [96, 28, 25, 67], [99, 75, 0, 0]).vel(2).rs(3),
            op(14, 68, [95, 55, 35, 78], [99, 70, 0, 0]).vel(7).rs(3),
            op(1, 88, [95, 24, 20, 50], [99, 92, 0, 0])
                .vel(2)
                .rs(3)
                .det(3),
            op(1, 86, [95, 32, 20, 50], [99, 90, 0, 0])
                .vel(6)
                .rs(3)
                .det(-3),
            op(1, 85, [95, 24, 20, 50], [99, 92, 0, 0]).vel(2).rs(3),
            op(3, 70, [95, 40, 20, 50], [99, 80, 0, 0]).vel(6).rs(3),
        ],
        LFO_OFF,
    ),
    patch(
        "Glass Bell",
        5,
        0,
        [
            op(1, 90, [99, 30, 20, 40], [99, 80, 0, 0]).vel(2),
            op(4, 80, [99, 35, 25, 40], [99, 70, 0, 0]).fine(50).vel(5),
            op(1, 84, [99, 25, 20, 40], [99, 80, 0, 0]).det(3),
            op(7, 70, [99, 40, 25, 40], [99, 60, 0, 0]).vel(5),
            op(2, 80, [99, 22, 20, 40], [99, 80, 0, 0]).det(-3),
            op(7, 72, [99, 30, 25, 40], [99, 60, 0, 0]).fine(5),
        ],
        LFO_OFF,
    ),
    patch(
        "Tube Bell",
        5,
        0,
        [
            op(1, 92, [95, 33, 25, 35], [99, 0, 0, 0]),
            op(3, 80, [95, 33, 25, 35], [99, 0, 0, 0]).fine(50),
            op(1, 88, [95, 30, 25, 35], [99, 0, 0, 0]).det(2),
            op(3, 78, [95, 30, 25, 35], [99, 0, 0, 0]).fine(50).det(-2),
            op(2, 80, [95, 36, 25, 35], [99, 0, 0, 0]),
            op(5, 70, [95, 36, 25, 35], [99, 0, 0, 0]).fine(25),
        ],
        LFO_OFF,
    ),
    patch(
        "Marimba",
        5,
        0,
        [
            op(1, 95, [99, 55, 30, 60], [99, 0, 0, 0]).vel(3).rs(3),
            op(4, 72, [99, 72, 30, 60], [99, 0, 0, 0]).vel(6).rs(3),
            op(4, 75, [99, 70, 30, 60], [99, 0, 0, 0]).vel(4).rs(3),
            op(10, 62, [99, 80, 30, 60], [99, 0, 0, 0]).vel(6),
            OFF,
            OFF,
        ],
        LFO_OFF,
    ),
    patch(
        "Vibraphone",
        5,
        0,
        [
            op(1, 93, [99, 30, 25, 50], [99, 60, 0, 0]).vel(3).ams(2),
            op(4, 64, [99, 60, 30, 50], [99, 0, 0, 0]).vel(6),
            op(1, 85, [99, 30, 25, 50], [99, 60, 0, 0]).det(4).ams(2),
            op(10, 52, [99, 70, 30, 50], [99, 0, 0, 0]).vel(6),
            OFF,
            OFF,
        ],
        tremolo(30, 40),
    ),
    patch(
        "Kalimba",
        5,
        0,
        [
            op(1, 95, [99, 58, 30, 55], [99, 0, 0, 0]).vel(4),
            op(6, 68, [99, 85, 30, 55], [99, 0, 0, 0]).vel(7),
            op(3, 76, [99, 70, 30, 55], [99, 0, 0, 0]).fine(50),
            op(1, 60, [99, 80, 30, 55], [99, 0, 0, 0]),
            OFF,
            OFF,
        ],
        LFO_OFF,
    ),
    patch(
        "Clav",
        3,
        5,
        [
            op(1, 93, [99, 60, 30, 80], [99, 60, 0, 0]).vel(4).rs(3),
            op(1, 80, [99, 70, 40, 80], [99, 50, 0, 0]).vel(7),
            op(3, 70, [99, 75, 40, 80], [99, 40, 0, 0]).vel(6),
            op(2, 80, [99, 60, 30, 80], [99, 60, 0, 0]).vel(4),
            op(5, 70, [99, 75, 40, 80], [99, 40, 0, 0]).vel(6),
            op(1, 60, [99, 75, 40, 80], [99, 40, 0, 0]),
        ],
        LFO_OFF,
    ),
    patch(
        "Cembalo",
        5,
        6,
        [
            op(1, 92, [99, 40, 30, 70], [99, 0, 0, 0]).vel(1).rs(4),
            op(3, 82, [99, 45, 30, 70], [99, 0, 0, 0]).vel(3),
            op(2, 86, [99, 42, 30, 70], [99, 0, 0, 0]).det(3).rs(4),
            op(5, 78, [99, 50, 30, 70], [99, 0, 0, 0]).vel(3),
            op(4, 80, [99, 45, 30, 70], [99, 0, 0, 0]).det(-3).rs(4),
            op(1, 70, [99, 50, 30, 70], [99, 0, 0, 0]),
        ],
        LFO_OFF,
    ),
    Patch {
        pitch: [84, 95, 95, 60, 47, 50, 50, 50],
        ..patch(
            "Brass Band",
            18,
            6,
            [
                op(1, 96, [72, 76, 99, 71], [99, 88, 96, 0]).vel(1),
                op(1, 80, [62, 51, 29, 71], [82, 95, 96, 0]).vel(2),
                op(1, 78, [77, 76, 82, 71], [99, 98, 98, 0]).vel(2),
                op(1, 74, [77, 36, 41, 71], [99, 98, 98, 0]),
                op(1, 68, [77, 36, 41, 71], [99, 98, 98, 0]),
                op(1, 60, [77, 36, 41, 71], [99, 98, 98, 0]),
            ],
            vibrato(37, 50, 5),
        )
    },
    patch(
        "Hard Brass",
        22,
        6,
        [
            op(1, 93, [65, 40, 30, 65], [99, 90, 85, 0]).vel(2),
            op(1, 82, [55, 40, 30, 65], [99, 90, 85, 0]).vel(3),
            op(1, 88, [65, 40, 30, 65], [99, 90, 85, 0]).det(3),
            op(1, 86, [65, 40, 30, 65], [99, 90, 85, 0]).det(-3),
            op(1, 0, [65, 40, 30, 65], [99, 90, 85, 0]),
            op(1, 82, [55, 40, 30, 65], [99, 90, 85, 0]).vel(3),
        ],
        vibrato(35, 55, 6),
    ),
    patch(
        "Poly Brass",
        16,
        7,
        [
            op(1, 97, [70, 50, 30, 60], [99, 90, 85, 0]),
            op(1, 85, [50, 40, 30, 60], [99, 85, 80, 0]).vel(4),
            op(2, 75, [60, 40, 30, 60], [99, 80, 75, 0]),
            op(1, 70, [60, 40, 30, 60], [99, 80, 75, 0]),
            op(1, 72, [55, 40, 30, 60], [99, 85, 80, 0]).det(5),
            op(1, 70, [55, 40, 30, 60], [99, 85, 80, 0]).det(-5),
        ],
        LFO_OFF,
    ),
    patch(
        "Strings",
        1,
        5,
        [
            op(1, 92, [45, 30, 30, 50], [99, 95, 90, 0]).ams(1),
            op(1, 76, [40, 30, 30, 50], [99, 90, 85, 0]),
            op(1, 90, [42, 30, 30, 50], [99, 95, 90, 0]).det(6).ams(1),
            op(1, 74, [40, 30, 30, 50], [99, 90, 85, 0]).det(-4),
            op(3, 60, [40, 30, 30, 50], [99, 90, 85, 0]),
            op(1, 60, [40, 30, 30, 50], [99, 90, 85, 0]),
        ],
        vibrato(30, 45, 6),
    ),
    patch(
        "Warm Pad",
        5,
        3,
        [
            op(1, 90, PAD_RATES, [99, 95, 90, 0]),
            op(1, 68, PAD_RATES, [99, 90, 85, 0]),
            op(1, 88, PAD_RATES, [99, 95, 90, 0]).det(5),
            op(2, 60, PAD_RATES, [99, 90, 85, 0]),
            op(1, 86, PAD_RATES, [99, 95, 90, 0]).det(-5),
            op(1, 64, PAD_RATES, [99, 90, 85, 0]),
        ],
        Lfo {
            pitch_sens: 2,
            ..vibrato(25, 0, 4)
        },
    ),
    patch(
        "Choir Pad",
        5,
        0,
        [
            op(1, 90, [35, 30, 30, 45], [99, 95, 92, 0]).det(3),
            op(1, 62, [35, 30, 30, 45], [99, 90, 85, 0]),
            op(3, 80, [38, 30, 30, 45], [99, 92, 88, 0]).det(-3),
            op(1, 58, [35, 30, 30, 45], [99, 90, 85, 0]),
            op(1, 86, [35, 30, 30, 45], [99, 95, 92, 0]).det(-6),
            op(2, 55, [35, 30, 30, 45], [99, 90, 85, 0]),
        ],
        vibrato(33, 40, 8),
    ),
    patch(
        "Organ Bars",
        32,
        0,
        [
            op(0, 86, ORGAN_RATES, ORGAN_LEVELS),
            op(1, 88, ORGAN_RATES, ORGAN_LEVELS),
            op(2, 84, ORGAN_RATES, ORGAN_LEVELS),
            op(3, 80, ORGAN_RATES, ORGAN_LEVELS),
            op(4, 76, ORGAN_RATES, ORGAN_LEVELS),
            op(8, 72, ORGAN_RATES, ORGAN_LEVELS),
        ],
        Lfo {
            pitch_sens: 4,
            ..vibrato(50, 0, 2)
        },
    ),
    patch(
        "Perc Organ",
        32,
        0,
        [
            op(0, 84, ORGAN_RATES, ORGAN_LEVELS),
            op(1, 88, ORGAN_RATES, ORGAN_LEVELS),
            op(2, 82, ORGAN_RATES, ORGAN_LEVELS),
            op(4, 74, ORGAN_RATES, ORGAN_LEVELS),
            op(8, 70, ORGAN_RATES, ORGAN_LEVELS),
            op(3, 88, [99, 55, 40, 85], [99, 0, 0, 0]).vel(2),
        ],
        LFO_OFF,
    ),
    patch(
        "Flute",
        1,
        7,
        [
            op(1, 95, [55, 40, 30, 60], [99, 95, 90, 0]).vel(2).ams(1),
            op(1, 58, [60, 45, 30, 60], [99, 80, 75, 0]).vel(4),
            op(1, 66, [70, 50, 30, 60], [99, 60, 40, 0]),
            op(7, 85, [70, 50, 30, 60], [99, 90, 85, 0]),
            op(3, 85, [70, 50, 30, 60], [99, 90, 85, 0]),
            op(1, 90, [70, 50, 30, 60], [99, 90, 85, 0]),
        ],
        Lfo {
            amp_depth: 4,
            ..vibrato(33, 50, 6)
        },
    ),
    patch(
        "Clarinet",
        1,
        0,
        [
            op(1, 96, [60, 40, 30, 60], [99, 95, 92, 0]),
            op(2, 74, [60, 40, 30, 60], [99, 92, 88, 0]).vel(4),
            OFF,
            OFF,
            OFF,
            OFF,
        ],
        vibrato(34, 55, 5),
    ),
    patch(
        "Oboe",
        1,
        0,
        [
            op(1, 95, [65, 40, 30, 60], [99, 95, 90, 0]),
            op(1, 80, [65, 40, 30, 60], [99, 90, 85, 0]).vel(4),
            op(3, 72, [65, 40, 30, 60], [99, 90, 85, 0]),
            op(1, 70, [65, 40, 30, 60], [99, 90, 85, 0]),
            OFF,
            OFF,
        ],
        vibrato(36, 50, 6),
    ),
    patch(
        "Solid Bass",
        1,
        0,
        [
            op(1, 97, [99, 45, 30, 70], [99, 75, 60, 0]).vel(2),
            op(1, 85, [99, 60, 35, 70], [99, 50, 40, 0]).vel(6),
            op(1, 88, [99, 50, 30, 70], [99, 70, 60, 0]).det(2),
            op(3, 70, [99, 70, 35, 70], [99, 40, 0, 0]).vel(6),
            OFF,
            OFF,
        ],
        LFO_OFF,
    ),
    patch(
        "Slap Bass",
        3,
        5,
        [
            op(1, 97, [99, 55, 30, 75], [99, 70, 0, 0]).vel(3),
            op(1, 88, [99, 70, 35, 75], [99, 40, 0, 0]).vel(7),
            op(5, 75, [99, 85, 35, 75], [99, 0, 0, 0]).vel(7),
            op(2, 80, [99, 65, 30, 75], [99, 40, 0, 0]).vel(3),
            op(7, 70, [99, 85, 35, 75], [99, 0, 0, 0]).vel(7),
            op(1, 55, [99, 85, 35, 75], [99, 0, 0, 0]),
        ],
        LFO_OFF,
    ),
    patch(
        "Pluck Bass",
        2,
        6,
        [
            op(1, 97, [99, 60, 30, 70], [99, 0, 0, 0]).vel(2),
            op(1, 88, [99, 75, 35, 70], [99, 0, 0, 0]).vel(5),
            OFF,
            OFF,
            OFF,
            OFF,
        ],
        LFO_OFF,
    ),
    patch(
        "Wood Bass",
        5,
        0,
        [
            op(1, 96, [99, 50, 30, 65], [99, 40, 0, 0]).vel(3),
            op(1, 70, [99, 65, 30, 65], [99, 30, 0, 0]).vel(6),
            op(2, 78, [99, 70, 30, 65], [99, 0, 0, 0]).vel(4),
            op(1, 60, [99, 70, 30, 65], [99, 0, 0, 0]),
            OFF,
            OFF,
        ],
        LFO_OFF,
    ),
    patch(
        "Sync Lead",
        2,
        6,
        [
            op(1, 95, [90, 40, 30, 60], [99, 90, 85, 0]).vel(1),
            op(2, 86, [70, 40, 30, 60], [99, 80, 70, 0]).vel(3),
            op(1, 85, [90, 40, 30, 60], [99, 90, 85, 0]).det(5),
            op(1, 80, [70, 40, 30, 60], [99, 85, 80, 0]),
            OFF,
            OFF,
        ],
        Lfo {
            pitch_sens: 4,
            ..vibrato(36, 40, 8)
        },
    ),
    patch(
        "Saw Lead",
        31,
        7,
        [
            op(0, 80, [95, 40, 30, 60], [99, 90, 85, 0]),
            OFF,
            OFF,
            OFF,
            op(1, 93, [95, 40, 30, 60], [99, 90, 85, 0]),
            op(1, 92, [95, 40, 30, 60], [99, 90, 85, 0]),
        ],
        vibrato(36, 45, 6),
    ),
    patch(
        "Pulse Lead",
        1,
        0,
        [
            op(1, 95, [95, 40, 30, 60], [99, 92, 88, 0]).vel(1),
            op(2, 82, [95, 40, 30, 60], [99, 85, 80, 0]).vel(3),
            op(1, 84, [95, 40, 30, 60], [99, 92, 88, 0]).det(6),
            op(2, 76, [95, 40, 30, 60], [99, 85, 80, 0]),
            OFF,
            OFF,
        ],
        vibrato(36, 40, 6),
    ),
    patch(
        "Harp",
        5,
        0,
        [
            op(1, 95, [99, 40, 30, 50], [99, 0, 0, 0]).vel(3).rs(4),
            op(1, 68, [99, 60, 30, 50], [99, 0, 0, 0]).vel(6).rs(4),
            op(2, 82, [99, 45, 30, 50], [99, 0, 0, 0]).vel(3).rs(4),
            op(3, 62, [99, 70, 30, 50], [99, 0, 0, 0]).vel(6),
            OFF,
            OFF,
        ],
        LFO_OFF,
    ),
    patch(
        "Steel Drum",
        5,
        0,
        [
            op(1, 95, [99, 45, 30, 55], [99, 0, 0, 0]).vel(3),
            op(2, 74, [99, 55, 30, 55], [99, 0, 0, 0]).fine(28).vel(5),
            op(4, 76, [99, 50, 30, 55], [99, 0, 0, 0]).vel(3),
            op(1, 64, [99, 60, 30, 55], [99, 0, 0, 0]).fine(50),
            OFF,
            OFF,
        ],
        LFO_OFF,
    ),
    patch(
        "Gong",
        5,
        0,
        [
            op(1, 92, [85, 22, 20, 40], [99, 0, 0, 0]).vel(2),
            op(1, 85, [90, 20, 20, 40], [99, 0, 0, 0]).fine(41),
            op(2, 84, [85, 24, 20, 40], [99, 0, 0, 0]).fine(77),
            op(3, 80, [90, 22, 20, 40], [99, 0, 0, 0]).fine(16),
            op(0, 86, [85, 22, 20, 40], [99, 0, 0, 0]).fine(70),
            op(2, 78, [90, 22, 20, 40], [99, 0, 0, 0]).fine(50).fixed(),
        ],
        LFO_OFF,
    ),
];
