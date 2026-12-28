//! What each control does.

use sounder_dsp::effects::echo;

/// Tell what a control does.
pub(super) fn control_hint(index: usize) -> &'static str {
    match index {
        echo::SYNC => "The time as a note value at the tempo of the song, or Off for a free time",
        echo::TIME => "Time: the time between two repeats while Sync is off",
        echo::FEEDBACK => "Feedback: the level of each next repeat",
        echo::PING_PONG => "Ping-pong: the repeats go from the left side to the right side",
        echo::LOW_CUT => "Low cut: each turn through the loop removes more low sound",
        echo::HIGH_CUT => "High cut: each turn through the loop removes more high sound",
        echo::MIX => "Mix: the dry sound against the repeats",
        echo::TRIPLET => "Triplet: the time is 2/3 of the note value",
        echo::RIGHT_TIME => "Right time: the time of the right side, as a part of the left one",
        echo::WIDTH => "Width: 0 % is a mono echo",
        echo::CHARACTER => {
            "Tape: soft drive, wow and flutter, a time change bends the pitch. Digital: hard \
             drive, a sine, a time change has no pitch bend."
        }
        echo::DRIVE => "Drives the loop. Loud sounds get quieter repeats.",
        echo::MODULATION => "Moves the time a little, so the pitch of the repeats moves",
        echo::MOD_RATE => "Mod rate: the speed of the modulation",
        echo::DIFFUSION => "Diffusion: each repeat gets softer and wider. The beat stays",
        echo::REVERSE => "Reverse: each part of the sound comes back backwards",
        echo::FREEZE => {
            "Hold the loop without an end (Enter). New sound does not go into it. An export \
             ends after its tail time"
        }
        _ => "Ducking: the repeats go down while the input is loud",
    }
}
