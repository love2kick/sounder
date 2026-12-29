//! The mark of a parameter for the button "Mutate" of an instrument.

/// How far "Mutate" moves a parameter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mutation {
    /// The full step.
    #[default]
    Free,
    /// A small step: a full one can make the sound silent or much louder, for example an attack, a
    /// cutoff or the level of an oscillator.
    Gentle,
    /// No step: the output level, the pitch, the voice count and the key zones keep the part
    /// playable.
    Kept,
}

impl Mutation {
    /// The part of the full step.
    pub const fn part(self) -> f32 {
        match self {
            Self::Free => 1.0,
            Self::Gentle => 0.25,
            Self::Kept => 0.0,
        }
    }
}
