//! Genre profiles from the reference tracks of the user: `profile_build` and
//! `profile_compare`.
//!
//! "Make it sound more like the references" needs numbers. `profile_build`
//! measures 3 to 10 audio files of the user section by section and keeps
//! the ranges of the values in a small JSON file in the agent folder of
//! Sounder. The audio is not copied and does not leave the computer.
//! `profile_compare` renders the song, measures it in the same way and gives
//! the values outside the ranges of the references, the biggest first.
//!
//! The sections come from the loudness of the bars, in the same way for the
//! references and for the song: the loud parts are the drops, the quiet part
//! before the first drop is the intro, the quiet part after the last drop is
//! the outro, and a quiet part between two drops is a break.

mod compare;
mod measure;
mod picture;
mod store;

pub use compare::profile_compare;
pub use store::{audio_files, profile_build};

use serde::{Deserialize, Serialize};

use super::pictures::Rgb;

/// The kind of a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The quiet part before the first loud part.
    Intro,
    /// A loud part (a drop or a chorus).
    Drop,
    /// A quiet part between two loud parts.
    Break,
    /// The quiet part after the last loud part.
    Outro,
}

impl Kind {
    /// All kinds in the order of the answers.
    const ALL: [Self; 4] = [Self::Intro, Self::Drop, Self::Break, Self::Outro];

    /// The name with a capital letter, for the texts.
    fn title(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Drop => "Drop",
            Self::Break => "Break",
            Self::Outro => "Outro",
        }
    }

    /// The color of the boxes of the section in the picture.
    fn color(self) -> Rgb {
        match self {
            Self::Intro => [40, 60, 95],
            Self::Drop => [95, 45, 45],
            Self::Break => [40, 85, 60],
            Self::Outro => [75, 60, 95],
        }
    }

    /// What a song without this section can do.
    fn add_hint(self) -> &'static str {
        match self {
            Self::Intro => "start with a quieter part before the first loud part",
            Self::Drop => "make one part clearly louder than the rest (drums and bass in)",
            Self::Break => "add a quieter part between two loud parts",
            Self::Outro => "end with a quieter part after the last loud part",
        }
    }
}

/// Give a value rounded to one decimal place, without a negative zero.
fn r1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0 + 0.0
}

#[cfg(test)]
mod tests;
