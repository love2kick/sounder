//! The user multisample of Workstation: sample zones as the plugin state,
//! the presets and the projects keep them.
//!
//! A [`ZoneMap`] is one state line `zones <version> <RON>` ([`encode_zones`],
//! [`decode_zones`]). A zone plays a WAV file (its path) or a small sample
//! in the line ([`EmbeddedSample`], from a project clip). The paths follow
//! the rules of the audio clips (D96): the running plugin and the model have
//! absolute paths, a project or preset file has paths relative to its folder
//! ([`map_state_paths`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The first word of the state line of the zones.
pub const ZONES_WORD: &str = "zones";

/// The version of the state line of the zones. A load ignores a line of another version.
pub const ZONES_VERSION: u32 = 1;

/// The most zones of a map.
pub const MAX_ZONES: usize = 128;

/// The most round robin groups: a zone has a group from 0 to `MAX_GROUPS - 1`.
pub const MAX_GROUPS: u8 = 16;

/// The longest embedded sample in seconds.
pub const MAX_EMBED_SECONDS: f32 = 20.0;

/// The zones of a user multisample.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneMap {
    /// The zones in their order: the first zone that fits a note plays.
    pub zones: Vec<ZoneDef>,
}

/// One zone: a sample and the keys and velocities that play it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneDef {
    /// The name for people, for example the file name.
    pub name: String,
    /// The path of the WAV file, `None` for an embedded sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The embedded sample, `None` for a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<EmbeddedSample>,
    /// The key at which the sample plays at its own pitch.
    pub root: u8,
    /// The lowest and the highest key.
    pub keys: (u8, u8),
    /// The lowest and the highest velocity (1 to 127).
    pub velocities: (u8, u8),
    /// The tune in cents.
    pub tune: f32,
    /// The gain in dB.
    pub gain: f32,
    /// The loop start and end in frames of the sample, `None` for a one-shot sample.
    pub looped: Option<(u32, u32)>,
    /// The round robin group: the notes play the groups one after the other.
    pub group: u8,
}

impl Default for ZoneDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            file: None,
            data: None,
            root: 60,
            keys: (0, 127),
            velocities: (1, 127),
            tune: 0.0,
            gain: 0.0,
            looped: None,
            group: 0,
        }
    }
}

impl ZoneDef {
    /// Give the zone with its values in their ranges: the low end of a range
    /// is not above the high end, the velocities go from 1 to 127.
    pub fn normalized(mut self) -> Self {
        let order = |(a, b): (u8, u8), low: u8| {
            let (a, b) = (a.clamp(low, 127), b.clamp(low, 127));
            (a.min(b), a.max(b))
        };
        self.keys = order(self.keys, 0);
        self.velocities = order(self.velocities, 1);
        self.root = self.root.min(127);
        self.tune = finite(self.tune).clamp(-1_200.0, 1_200.0);
        self.gain = finite(self.gain).clamp(-48.0, 12.0);
        self.group = self.group.min(MAX_GROUPS - 1);
        self.looped = self.looped.filter(|(start, end)| end > start);
        self
    }

    /// Tell if the zone plays `key` with `velocity` (1 to 127).
    pub fn fits(&self, key: u8, velocity: u8) -> bool {
        (self.keys.0..=self.keys.1).contains(&key)
            && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }
}

/// Give 0 for a value that is not finite.
fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

impl ZoneMap {
    /// Give the map with each zone in its ranges and at most [`MAX_ZONES`] zones.
    pub fn normalized(mut self) -> Self {
        self.zones.truncate(MAX_ZONES);
        self.zones = self.zones.into_iter().map(ZoneDef::normalized).collect();
        self
    }

    /// Tell if the map has no zones.
    pub fn is_empty(&self) -> bool {
        self.zones.is_empty()
    }
}

/// A small sample in the state line: one channel of 16-bit frames.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddedSample {
    /// The sample rate in Hz.
    pub rate: f32,
    /// The frames, full scale at `i16::MAX`.
    #[serde(with = "base64_frames")]
    pub frames: Vec<i16>,
}

/// The frames of an embedded sample are Base64 text of little-endian `i16` values.
mod base64_frames {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    pub fn serialize<S: Serializer>(frames: &[i16], serializer: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = frames.iter().flat_map(|s| s.to_le_bytes()).collect();
        STANDARD.encode(bytes).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<i16>, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = STANDARD.decode(text).map_err(serde::de::Error::custom)?;
        let (chunks, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return Err(serde::de::Error::custom("the sample has half a frame"));
        }
        Ok(chunks.iter().map(|b| i16::from_le_bytes(*b)).collect())
    }
}

/// Give the state line of `map` with its line end, or an empty text for an empty map.
pub fn encode_zones(map: &ZoneMap) -> String {
    if map.is_empty() {
        return String::new();
    }
    // A map has only names, numbers and Base64 text: the RON text does not fail.
    let text = ron::to_string(map).unwrap_or_default();
    format!("{ZONES_WORD} {ZONES_VERSION} {text}\n")
}

/// Give the text of the zones line of a state (without the first word and
/// the version), or `None` if the state has no line of this version.
pub fn zones_line(state: &str) -> Option<&str> {
    state.lines().find_map(|line| {
        let rest = line.strip_prefix(ZONES_WORD)?.strip_prefix(' ')?;
        let (version, text) = rest.split_once(' ')?;
        (version.parse() == Ok(ZONES_VERSION)).then_some(text)
    })
}

/// Read the zones of a state text. A state without a line, with a line of
/// another version or with a bad line gives an empty map.
pub fn decode_zones(state: &str) -> ZoneMap {
    zones_line(state)
        .and_then(|text| ron::from_str::<ZoneMap>(text).ok())
        .map(ZoneMap::normalized)
        .unwrap_or_default()
}

/// Give `state` with the zones line of `map` in place of its old line.
pub fn replace_zones(state: &str, map: &ZoneMap) -> String {
    let mut text: String = state
        .lines()
        .filter(|line| !line.starts_with(ZONES_WORD))
        .flat_map(|line| [line, "\n"])
        .collect();
    text.push_str(&encode_zones(map));
    text
}

/// Give the state `state` (bytes of a plugin state) with each zone file
/// path changed by `change`, or `None` if the state has no zones line with
/// a file (nothing to change).
pub fn map_state_paths(state: &[u8], change: impl Fn(&Path) -> PathBuf) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(state).ok()?;
    zones_line(text)?;
    let mut map = decode_zones(text);
    let mut changed = false;
    for file in map.zones.iter_mut().filter_map(|z| z.file.as_mut()) {
        let new = change(Path::new(file.as_str()))
            .to_string_lossy()
            .into_owned();
        changed |= new != *file;
        *file = new;
    }
    changed.then(|| replace_zones(text, &map).into_bytes())
}

/// Give the key of a note name in a file name, for example `Piano C4.wav`
/// or `pad_f#3.wav` (C4 = 60), or `None`.
pub fn key_from_name(name: &str) -> Option<u8> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let chars: Vec<char> = stem.chars().collect();
    // The last note name in the name counts: "Take 2 C3" is C3.
    (0..chars.len()).rev().find_map(|start| {
        let before = start.checked_sub(1).map(|i| chars[i]);
        if before.is_some_and(char::is_alphanumeric) {
            return None;
        }
        let step = match chars[start].to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let mut at = start + 1;
        let accidental = match chars.get(at) {
            Some('#') => 1,
            Some('b') => -1,
            _ => 0,
        };
        if accidental != 0 {
            at += 1;
        }
        let negative = chars.get(at) == Some(&'-');
        if negative {
            at += 1;
        }
        let digit = chars.get(at)?.to_digit(10)? as i32;
        if chars.get(at + 1).is_some_and(|c| c.is_alphanumeric()) {
            return None;
        }
        let octave = if negative { -digit } else { digit };
        let key = (octave + 1) * 12 + step + accidental;
        u8::try_from(key).ok().filter(|k| *k <= 127)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> ZoneMap {
        ZoneMap {
            zones: vec![
                ZoneDef {
                    name: "Kick".into(),
                    file: Some("/music/drums/kick.wav".into()),
                    root: 36,
                    keys: (36, 36),
                    ..ZoneDef::default()
                },
                ZoneDef {
                    name: "Clip".into(),
                    data: Some(EmbeddedSample {
                        rate: 48_000.0,
                        frames: vec![0, 1_000, -32_768, 32_767],
                    }),
                    keys: (40, 30),
                    velocities: (0, 200),
                    group: 99,
                    ..ZoneDef::default()
                },
            ],
        }
    }

    #[test]
    fn the_zones_line_reads_back_and_replaces_the_old_line() {
        let map = map();
        let line = encode_zones(&map);
        assert!(
            line.starts_with("zones 1 (") && line.ends_with('\n'),
            "{line}"
        );
        let state = format!("sounder-synth 1\n1 2\n{line}");
        let read = decode_zones(&state);
        assert_eq!(read.zones[0], map.zones[0]);
        // The load puts the values in their ranges.
        assert_eq!(read.zones[1].keys, (30, 40));
        assert_eq!(read.zones[1].velocities, (1, 127));
        assert_eq!(read.zones[1].group, MAX_GROUPS - 1);
        assert_eq!(read.zones[1].data, map.zones[1].data);
        let empty = replace_zones(&state, &ZoneMap::default());
        assert_eq!(empty, "sounder-synth 1\n1 2\n");
        assert!(decode_zones("zones 2 ()\n").is_empty());
        assert!(decode_zones("zones 1 (zones: [\n").is_empty());
    }

    #[test]
    fn paths_change_and_a_state_without_files_stays() {
        let state = replace_zones("sounder-synth 1\n", &map());
        let moved = map_state_paths(state.as_bytes(), |p| {
            p.strip_prefix("/music")
                .map_or(p.to_path_buf(), Path::to_path_buf)
        })
        .expect("a changed state");
        let moved = decode_zones(std::str::from_utf8(&moved).unwrap());
        assert_eq!(moved.zones[0].file.as_deref(), Some("drums/kick.wav"));
        assert!(map_state_paths(b"sounder-synth 1\n", Path::to_path_buf).is_none());
        assert!(map_state_paths(state.as_bytes(), Path::to_path_buf).is_none());
    }

    #[test]
    fn note_names_in_file_names_give_keys() {
        assert_eq!(key_from_name("Piano C4.wav"), Some(60));
        assert_eq!(key_from_name("pad_f#3.wav"), Some(54));
        assert_eq!(key_from_name("Bass-Eb1.flac"), Some(27));
        assert_eq!(key_from_name("take 2 a-1.wav"), Some(9));
        assert_eq!(key_from_name("kick.wav"), None);
        assert_eq!(key_from_name("Abc.wav"), None);
    }
}
