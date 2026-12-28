//! The user wavetables of Synth v2 as the project and the presets keep them.
//!
//! A table ([`TableData`]) is a list of frames: single-cycle waves of
//! [`FRAME_SIZE`] samples each. The import (`sounder_dsp::wavebank`) brings
//! each frame to this size. A [`WavePatch`] has the table and the remap
//! curve of each oscillator. The tables are behind an [`Arc`]: a copy of a
//! project (undo, the graph build) does not copy the samples.
//!
//! The samples are Base64 text of little-endian `f32` values in the files.
//! An unedited factory table ([`crate::wavefactory`]) has its name and the
//! maker version in the files instead: the load makes the samples again. A
//! table of a formula or of harmonic levels ([`Recipe`]) has its recipe and
//! the recipe version in the files, and the load makes the samples again too.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The number of samples of one frame.
pub const FRAME_SIZE: usize = 2048;

/// The largest number of frames of a table.
pub const MAX_FRAMES: usize = 256;

/// The number of oscillators with a table and a remap curve.
pub const OSCILLATORS: usize = 3;

/// The version of the table makers of [`Recipe`] ([`crate::wavedit::make`]).
/// A change of the makers that changes the samples of a recipe needs a new version.
pub const RECIPE_VERSION: u32 = 1;

/// The largest number of points of a remap curve.
pub const MAX_REMAP_POINTS: usize = 64;

/// A user wavetable: frames of [`FRAME_SIZE`] samples from -1 to 1.
#[derive(Clone, PartialEq)]
pub struct TableData {
    /// The name for people, for example the name of the imported file.
    pub name: String,
    /// The samples of all frames, one frame after the other.
    samples: Vec<f32>,
    /// The maker version of an unedited factory table (its name is the
    /// factory name), or `None` for a table with its own samples.
    factory: Option<u32>,
    /// How the samples were made, or `None` for a table with its own samples.
    recipe: Option<Recipe>,
    samples_key: SamplesKey,
}

/// The hash of the samples of a table, made at its first use: each new render graph asks for
/// it, and 32 frames take 0.5 ms. The samples of a table never change.
#[derive(Clone, Default)]
struct SamplesKey(OnceLock<u64>);

impl PartialEq for SamplesKey {
    /// The key follows from the samples: it makes no difference between two tables.
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// How a table was made from numbers (a formula or harmonic levels): the
/// files keep the recipe instead of the samples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Recipe {
    /// A formula of `x` and `y` (see [`crate::wavedit::expr`]) for each frame.
    Formula {
        /// The formula text.
        text: String,
        /// The number of frames (1 to [`MAX_FRAMES`]).
        frames: usize,
    },
    /// Harmonic levels: one list for each key frame, the level of harmonic
    /// 1, 2, 3 and so on. The loudest key frame gets a peak of 1.
    Harmonics {
        /// The levels of each key frame.
        levels: Vec<Vec<f32>>,
        /// The number of frames of the table.
        frames: usize,
        /// The morph that makes the frames between the key frames, or `None`
        /// for a table of the key frames only (`frames` is their number).
        morph: Option<crate::wavedit::MorphMode>,
    },
}

/// A recipe in a file: the recipe version and the recipe.
#[derive(Serialize, Deserialize)]
struct RecipeFile {
    version: u32,
    make: Recipe,
}

/// A table in a file: the samples, or the name and the maker version of a
/// factory table (version 19 of the project format and later).
#[derive(Serialize, Deserialize)]
struct TableFile {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    factory: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recipe: Option<RecipeFile>,
    #[serde(
        default,
        with = "base64_samples",
        skip_serializing_if = "Vec::is_empty"
    )]
    samples: Vec<f32>,
}

impl Serialize for TableData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        /// The file form without a copy of the samples.
        #[derive(Serialize)]
        struct Out<'a> {
            name: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            factory: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            recipe: Option<RecipeFile>,
            #[serde(
                serialize_with = "base64_samples::serialize",
                skip_serializing_if = "<[f32]>::is_empty"
            )]
            samples: &'a [f32],
        }
        let samples: &[f32] = if self.factory.is_some() || self.recipe.is_some() {
            &[]
        } else {
            &self.samples
        };
        Out {
            name: &self.name,
            factory: self.factory,
            recipe: self.recipe.clone().map(|make| RecipeFile {
                version: RECIPE_VERSION,
                make,
            }),
            samples,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for TableData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = TableFile::deserialize(deserializer)?;
        if let Some(recipe) = file.recipe {
            if recipe.version != RECIPE_VERSION {
                return Err(serde::de::Error::custom(format!(
                    "the wavetable '{}' has the recipe version {}: this Sounder has {RECIPE_VERSION}",
                    file.name, recipe.version
                )));
            }
            return Self::from_recipe(file.name, recipe.make).map_err(serde::de::Error::custom);
        }
        let Some(version) = file.factory else {
            if file.samples.is_empty() {
                return Err(serde::de::Error::custom("the wavetable has no samples"));
            }
            return Ok(Self {
                name: file.name,
                samples: file.samples,
                factory: None,
                recipe: None,
                samples_key: SamplesKey::default(),
            });
        };
        if version != crate::wavefactory::VERSION {
            return Err(serde::de::Error::custom(format!(
                "the factory wavetable '{}' has the maker version {version}: this Sounder has {}",
                file.name,
                crate::wavefactory::VERSION
            )));
        }
        let (name, samples) = crate::wavefactory::samples(&file.name).ok_or_else(|| {
            serde::de::Error::custom(format!("no factory wavetable '{}'", file.name))
        })?;
        Ok(Self::factory(name, samples))
    }
}

impl std::fmt::Debug for TableData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableData")
            .field("name", &self.name)
            .field("frames", &self.frame_count())
            .field("factory", &self.factory)
            .field("recipe", &self.recipe.is_some())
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
            factory: None,
            recipe: None,
            samples_key: SamplesKey::default(),
        })
    }

    /// Make the table `name` from `recipe`. The files keep the recipe, not the samples.
    ///
    /// # Errors
    ///
    /// Gives a message for a recipe that gives no table (see [`crate::wavedit::make`]).
    pub fn from_recipe(name: impl Into<String>, recipe: Recipe) -> Result<Self, String> {
        let samples = crate::wavedit::make(&recipe)?;
        let table = Self::new(name, samples).ok_or("The recipe gives no frame.")?;
        Ok(table.with_recipe(recipe))
    }

    /// Give the table with `recipe`, the recipe of its samples.
    pub(crate) fn with_recipe(mut self, recipe: Recipe) -> Self {
        self.recipe = Some(recipe);
        self
    }

    /// Make the unedited factory table `name` of the current maker version
    /// from its full frames `samples`.
    pub(crate) fn factory(name: &str, samples: Vec<f32>) -> Self {
        Self {
            name: name.to_owned(),
            samples,
            factory: Some(crate::wavefactory::VERSION),
            recipe: None,
            samples_key: SamplesKey::default(),
        }
    }

    /// Tell if the table is an unedited factory table: the files keep only its name.
    pub fn is_factory(&self) -> bool {
        self.factory.is_some()
    }

    /// The recipe of a table made from numbers: the files keep it instead of the samples.
    pub fn recipe(&self) -> Option<&Recipe> {
        self.recipe.as_ref()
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
        self.samples_key().hash(hasher);
    }

    /// Give the hash of the samples.
    fn samples_key(&self) -> u64 {
        *self.samples_key.0.get_or_init(|| {
            let mut hasher = std::hash::DefaultHasher::new();
            for sample in &self.samples {
                sample.to_bits().hash(&mut hasher);
            }
            hasher.finish()
        })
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

/// Give equal tables of `patches` one shared copy. A load makes each table
/// of a file on its own.
pub fn share_tables<'a>(patches: impl IntoIterator<Item = &'a mut WavePatch>) {
    let mut seen: HashMap<u64, Arc<TableData>> = HashMap::new();
    for table in patches
        .into_iter()
        .flat_map(|patch| patch.tables.iter_mut().flatten())
    {
        match seen.entry(table.key()) {
            Entry::Occupied(entry) if **entry.get() == **table => {
                *table = Arc::clone(entry.get());
            }
            // Another table with the same key: it keeps its own copy.
            Entry::Occupied(_) => {}
            Entry::Vacant(entry) => {
                entry.insert(Arc::clone(table));
            }
        }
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
        // A factory table has no samples in the file: `default` handles it.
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
        // The samples and the name count, also after the first use of the key.
        let first = table(2);
        let key = first.key();
        let mut renamed = first.clone();
        assert_eq!(renamed.key(), key);
        renamed.name = "Other".into();
        assert_ne!(renamed.key(), key);
        assert_ne!(table(3).key(), key);
        assert!(table(2) == first, "a key that is there makes no difference");
    }

    #[test]
    fn a_factory_table_is_saved_by_its_name() {
        let table = crate::wavefactory::table("Vowels AEIOU").unwrap();
        assert!(table.is_factory());
        let patch = WavePatch {
            tables: [Some(Arc::new(table.clone())), None, None],
            ..WavePatch::default()
        };
        let text = ron::to_string(&patch).unwrap();
        assert!(text.len() < 200, "{} bytes: {text}", text.len());
        assert!(text.contains("factory:Some(1)"), "{text}");
        let back: WavePatch = ron::from_str(&text).unwrap();
        assert_eq!(back, patch);
        assert_eq!(back.tables[0].as_ref().unwrap().samples(), table.samples());
        // A table with its own samples (an old file) still loads.
        let own = TableData::new("Own", table.samples().to_vec()).unwrap();
        assert!(!own.is_factory());
        let text = ron::to_string(&own).unwrap();
        assert!(text.len() > 100_000);
        assert_eq!(ron::from_str::<TableData>(&text).unwrap(), own);
        // Unknown names and newer makers give an error, not a silent table.
        assert!(ron::from_str::<TableData>("(name:\"None\",factory:Some(1))").is_err());
        assert!(ron::from_str::<TableData>("(name:\"PWM\",factory:Some(99))").is_err());
        assert!(ron::from_str::<TableData>("(name:\"PWM\")").is_err());
    }

    #[test]
    fn a_recipe_table_is_saved_by_its_recipe_and_loads_the_same_samples() {
        let recipes = [
            Recipe::Formula {
                text: "sin(2*pi*x + (1 + 5*y)*sin(4*pi*x)*0.8) * (1 - 0.3*y) + 0.1*rand".into(),
                frames: 64,
            },
            Recipe::Harmonics {
                levels: vec![vec![1.0, 0.5, 0.33], vec![0.3, 1.0, 0.0, 0.8]],
                frames: 32,
                morph: Some(crate::wavedit::MorphMode::Spectral),
            },
            Recipe::Harmonics {
                levels: vec![vec![1.0, 0.1], vec![0.2, 0.7]],
                frames: 2,
                morph: None,
            },
        ];
        for recipe in recipes {
            let table = TableData::from_recipe("Made", recipe.clone()).unwrap();
            assert_eq!(table.recipe(), Some(&recipe));
            let text = ron::to_string(&table).unwrap();
            assert!(text.len() < 400, "{} bytes: {text}", text.len());
            assert!(text.contains("recipe:Some((version:1,"), "{text}");
            let back: TableData = ron::from_str(&text).unwrap();
            assert_eq!(back, table);
            let bits = |t: &TableData| t.samples().iter().map(|s| s.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&back), bits(&table));
        }
        // An edit gives a table with its own samples: the files keep them.
        let edited = crate::wavedit::apply(
            Some(
                &TableData::from_recipe(
                    "Made",
                    Recipe::Formula {
                        text: "x".into(),
                        frames: 2,
                    },
                )
                .unwrap(),
            ),
            &crate::wavedit::WaveEdit::Normalize,
        )
        .unwrap();
        assert!(edited.recipe().is_none());
        assert!(ron::to_string(&edited).unwrap().contains("samples:"));
        // A newer recipe version and a bad recipe give an error, not a silent table.
        let newer = "(name:\"A\",recipe:Some((version:99,make:Formula(text:\"x\",frames:1))))";
        assert!(ron::from_str::<TableData>(newer).is_err());
        let bad = "(name:\"A\",recipe:Some((version:1,make:Formula(text:\"x+\",frames:1))))";
        assert!(ron::from_str::<TableData>(bad).is_err());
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
