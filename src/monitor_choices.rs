//! The choices of the monitor that the settings file keeps: the level of "Dim" and the
//! reference files.

use std::path::PathBuf;

/// The levels of "Dim" in dB.
pub const DIM_LEVELS: [f32; 3] = [-6.0, -12.0, -20.0];

/// The level of "Dim" at the first start in dB.
pub const DEFAULT_DIM: f32 = -12.0;

/// The number of last reference files.
pub const MAX_REFERENCES: usize = 5;

/// The choices of the monitor that the settings file keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorChoices {
    /// The level of "Dim" in dB.
    pub dim_db: f32,
    /// Tells if the reference gets the loudness of the mix.
    pub match_loudness: bool,
    /// The last reference files, the newest first: the first one is the reference.
    pub files: Vec<PathBuf>,
}

impl Default for MonitorChoices {
    fn default() -> Self {
        Self {
            dim_db: DEFAULT_DIM,
            match_loudness: true,
            files: Vec::new(),
        }
    }
}

impl MonitorChoices {
    /// Give choices that a hand edit of the settings cannot make wrong.
    pub fn checked(mut self) -> Self {
        self.dim_db = checked_dim(self.dim_db);
        self.files.truncate(MAX_REFERENCES);
        self
    }
}

/// Give a level of "Dim" that is quieter than the mix and not silent.
pub fn checked_dim(db: f32) -> f32 {
    if db.is_finite() {
        db.clamp(-40.0, -1.0)
    } else {
        DEFAULT_DIM
    }
}
