//! The user wavetables of Synth v2 as the project and the presets keep them.
//!
//! A table ([`TableData`]) is a list of frames: single-cycle waves of
//! [`FRAME_SIZE`] samples each. The import (`sounder_dsp::wavebank`) brings
//! each frame to this size. A [`WavePatch`] has the table and the remap
//! curve of each oscillator. The tables are behind an [`Arc`]: a copy of a
//! project (undo, the graph build) does not copy the samples.
//!
//! The samples are Base64 text of little-endian `f32` values in the files.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The number of samples of one frame.
pub const FRAME_SIZE: usize = 2048;

/// The largest number of frames of a table.
pub const MAX_FRAMES: usize = 256;

/// The number of oscillators with a table and a remap curve.
pub const OSCILLATORS: usize = 3;

/// The largest number of points of a remap curve.
pub const MAX_REMAP_POINTS: usize = 64;

/// A user wavetable: frames of [`FRAME_SIZE`] samples from -1 to 1.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TableData {
    /// The name for people, for example the name of the imported file.
    pub name: String,
    /// The samples of all frames, one frame after the other.
    #[serde(with = "base64_samples")]
    samples: Vec<f32>,
}

impl std::fmt::Debug for TableData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableData")
            .field("name", &self.name)
            .field("frames", &self.frame_count())
            .finish()
    }
}

impl TableData {
    /// Make a table from `samples`, one frame of [`FRAME_SIZE`] after the other.
    ///
    /// A part frame at the end is dropped, and frames after [`MAX_FRAMES`]
    /// too. Values that are not finite become 0. Gives `None` if no full
    /// frame is left.
    pub fn new(name: impl Into<String>, mut samples: Vec<f32>) -> Option<Self> {
        let frames = (samples.len() / FRAME_SIZE).min(MAX_FRAMES);
        if frames == 0 {
            return None;
        }
        samples.truncate(frames * FRAME_SIZE);
        for sample in &mut samples {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        Some(Self {
            name: name.into(),
            samples,
        })
    }

    /// The number of frames (1 to [`MAX_FRAMES`]).
    pub fn frame_count(&self) -> usize {
        self.samples.len() / FRAME_SIZE
    }

    /// Give frame `index` (clamped to the last frame).
    pub fn frame(&self, index: usize) -> &[f32] {
        let index = index.min(self.frame_count().saturating_sub(1));
        &self.samples[index * FRAME_SIZE..(index + 1) * FRAME_SIZE]
    }

    /// The samples of all frames.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Give a key of the content: two tables with the same name and samples
    /// have the same key in one run of the program.
    pub fn key(&self) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        self.hash_into(&mut hasher);
        hasher.finish()
    }

    fn hash_into(&self, hasher: &mut impl Hasher) {
        self.name.hash(hasher);
        for sample in &self.samples {
            sample.to_bits().hash(hasher);
        }
    }
}

/// The wavetables and the remap curves of the oscillators of a synth.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WavePatch {
    /// The user table of each oscillator, or `None`.
    pub tables: [Option<Arc<TableData>>; OSCILLATORS],
    /// The curve of the "Remap" warp of each oscillator: points `[x, y]`
    /// from 0 to 1 with a straight line between them, `x` in order. Empty:
    /// no change of the phase.
    pub remaps: [Vec<[f32; 2]>; OSCILLATORS],
}

impl WavePatch {
    /// Tell if the patch has no table and no remap curve.
    pub fn is_empty(&self) -> bool {
        self.tables.iter().all(Option::is_none) && self.remaps.iter().all(Vec::is_empty)
    }

    /// Give the patch with the remap points in their range, in order of `x`
    /// and at most [`MAX_REMAP_POINTS`] for each curve.
    pub fn normalized(mut self) -> Self {
        for points in &mut self.remaps {
            points.retain(|p| p[0].is_finite() && p[1].is_finite());
            for point in points.iter_mut() {
                *point = [point[0].clamp(0.0, 1.0), point[1].clamp(0.0, 1.0)];
            }
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            points.truncate(MAX_REMAP_POINTS);
        }
        self
    }

    /// Give a key of the content, 0 for an empty patch: a synth with
    /// another key needs a new instance.
    pub fn key(&self) -> u64 {
        if self.is_empty() {
            return 0;
        }
        let mut hasher = std::hash::DefaultHasher::new();
        for table in &self.tables {
            match table {
                Some(table) => table.hash_into(&mut hasher),
                None => 0_u8.hash(&mut hasher),
            }
        }
        for points in &self.remaps {
            points.len().hash(&mut hasher);
            for point in points {
                point.map(f32::to_bits).hash(&mut hasher);
            }
        }
        // 0 is the key of the empty patch.
        hasher.finish().max(1)
    }
}

/// The samples of a table are Base64 text of little-endian `f32` values.
mod base64_samples {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    pub fn serialize<S: Serializer>(samples: &[f32], serializer: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        STANDARD.encode(bytes).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<f32>, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = STANDARD.decode(text).map_err(serde::de::Error::custom)?;
        let (chunks, rest) = bytes.as_chunks::<4>();
        if !rest.is_empty() || chunks.len() % FRAME_SIZE != 0 || chunks.is_empty() {
            return Err(serde::de::Error::custom(
                "the wavetable samples are not full frames",
            ));
        }
        Ok(chunks
            .iter()
            .take(MAX_FRAMES * FRAME_SIZE)
            .map(|b| f32::from_le_bytes(*b))
            .map(|s| if s.is_finite() { s } else { 0.0 })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(frames: usize) -> TableData {
        let samples = (0..frames * FRAME_SIZE)
            .map(|i| (i as f32 * 0.01).sin())
            .collect();
        TableData::new("Test", samples).unwrap()
    }

    #[test]
    fn new_keeps_full_frames_and_cleans_values() {
        let mut samples = vec![0.5; FRAME_SIZE * 2 + 10];
        samples[3] = f32::NAN;
        let table = TableData::new("A", samples).unwrap();
        assert_eq!(table.frame_count(), 2);
        assert_eq!(table.frame(0)[3], 0.0);
        assert_eq!(table.frame(9)[0], 0.5);
        assert!(TableData::new("B", vec![0.0; FRAME_SIZE - 1]).is_none());
        let many = TableData::new("C", vec![0.0; FRAME_SIZE * (MAX_FRAMES + 2)]).unwrap();
        assert_eq!(many.frame_count(), MAX_FRAMES);
    }

    #[test]
    fn patch_round_trips_through_ron() {
        let patch = WavePatch {
            tables: [Some(Arc::new(table(3))), None, None],
            remaps: [
                Vec::new(),
                vec![[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]],
                Vec::new(),
            ],
        };
        let text = ron::to_string(&patch).unwrap();
        let back: WavePatch = ron::from_str(&text).unwrap();
        assert_eq!(back, patch);
        assert_eq!(back.key(), patch.key());
        let empty: WavePatch = ron::from_str("()").unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.key(), 0);
    }

    #[test]
    fn keys_tell_tables_apart() {
        let a = WavePatch {
            tables: [Some(Arc::new(table(2))), None, None],
            ..WavePatch::default()
        };
        let mut b = a.clone();
        b.remaps[0] = vec![[0.0, 0.0], [1.0, 1.0]];
        assert_ne!(a.key(), b.key());
        assert_ne!(a.key(), 0);
    }

    #[test]
    fn normalized_orders_and_clamps_points() {
        let patch = WavePatch {
            remaps: [
                vec![[0.9, 2.0], [0.1, -1.0], [f32::NAN, 0.0]],
                Vec::new(),
                Vec::new(),
            ],
            ..WavePatch::default()
        }
        .normalized();
        assert_eq!(patch.remaps[0], vec![[0.1, 0.0], [0.9, 1.0]]);
    }
}
