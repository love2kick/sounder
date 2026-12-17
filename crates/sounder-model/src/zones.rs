//! Map a folder of samples to sampler zones by the names of the files.
//!
//! A file name gives the root key as a note name (`C3`, `F#2`, `Bb4`, middle C
//! is `C3`) or as a MIDI number from 0 to 127 in its own part of the name
//! (`piano_60.wav`). An optional part `v` and a number (`v100`) gives the
//! highest velocity of the sample. Files with the same root and the same
//! velocity take turns (round robin). A file without a root is not used.
//!
//! The keys of each root reach halfway to the next root. The velocities of
//! each root reach from the velocity of the next lower layer to their own.

use crate::midi::SampleZone;

/// The root key and the velocity of one file name, or `None` without a root.
pub fn parse_name(name: &str) -> Option<(u8, Option<u8>)> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let parts: Vec<&str> = stem
        .split(['_', '-', ' ', '.'])
        .filter(|p| !p.is_empty())
        .collect();
    let velocity = parts.iter().find_map(|p| {
        let rest = p.strip_prefix('v').or_else(|| p.strip_prefix('V'))?;
        let value: u8 = rest.parse().ok()?;
        (1..=127).contains(&value).then_some(value)
    });
    let root = parts.iter().rev().find_map(|p| note_name(p)).or_else(|| {
        parts
            .iter()
            .rev()
            .find_map(|p| p.parse::<u8>().ok().filter(|n| *n <= 127))
    })?;
    Some((root, velocity))
}

/// Read a note name like `C3`, `c#2`, `Eb-1` (middle C is `C3`).
fn note_name(text: &str) -> Option<u8> {
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let base: i32 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (shift, octave) = match rest.chars().next()? {
        '#' => (1, &rest[1..]),
        'b' if rest.len() > 1 => (-1, &rest[1..]),
        _ => (0, rest),
    };
    let octave: i32 = octave.parse().ok()?;
    let key = (octave + 2) * 12 + base + shift;
    u8::try_from(key).ok().filter(|k| *k <= 127)
}

/// Make the zones of the files `names`. Zone `sample` is the index in `names`.
///
/// Gives no zones if no name has a root.
pub fn zones_from_names(names: &[&str]) -> Vec<SampleZone> {
    let parsed: Vec<(usize, u8, Option<u8>)> = names
        .iter()
        .enumerate()
        .filter_map(|(index, name)| parse_name(name).map(|(root, v)| (index, root, v)))
        .collect();
    let mut roots: Vec<u8> = parsed.iter().map(|p| p.1).collect();
    roots.sort_unstable();
    roots.dedup();
    let keys_of = |root: u8| {
        let at = roots.iter().position(|r| *r == root).unwrap_or(0);
        let low = if at == 0 {
            0
        } else {
            (roots[at - 1] + root) / 2 + 1
        };
        let high = roots.get(at + 1).map_or(127, |next| (root + next) / 2);
        (low, high)
    };
    let mut zones = Vec::new();
    for &root in &roots {
        let mut layers: Vec<u8> = parsed
            .iter()
            .filter(|p| p.1 == root)
            .map(|p| p.2.unwrap_or(127))
            .collect();
        layers.sort_unstable();
        layers.dedup();
        for (layer, &top) in layers.iter().enumerate() {
            let low = if layer == 0 { 1 } else { layers[layer - 1] + 1 };
            let top_of_range = if layer + 1 == layers.len() { 127 } else { top };
            let files: Vec<usize> = parsed
                .iter()
                .filter(|p| p.1 == root && p.2.unwrap_or(127) == top)
                .map(|p| p.0)
                .collect();
            let group = if files.len() > 1 { 1 } else { 0 };
            for sample in files {
                zones.push(SampleZone {
                    sample,
                    keys: keys_of(root),
                    root,
                    velocities: (low, top_of_range),
                    group,
                });
            }
        }
    }
    zones
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_give_the_root_and_the_velocity() {
        assert_eq!(parse_name("Piano C3.wav"), Some((60, None)));
        assert_eq!(parse_name("piano_F#2_v40.wav"), Some((54, Some(40))));
        assert_eq!(parse_name("bass-Bb1.flac"), Some((46, None)));
        assert_eq!(parse_name("harp_69.wav"), Some((69, None)));
        assert_eq!(parse_name("kick.wav"), None);
        // `v100` is the velocity, not the root.
        assert_eq!(parse_name("str_v100_A2.wav"), Some((57, Some(100))));
    }

    #[test]
    fn a_folder_maps_keys_velocities_and_turns() {
        let names = [
            "p_C3_v60.wav",
            "p_C3_v127.wav",
            "p_E3.wav",
            "p_G3_1.wav",
            "p_G3_2.wav",
            "readme.txt",
        ];
        let zones = zones_from_names(&names);
        let find = |sample: usize| zones.iter().find(|z| z.sample == sample).unwrap();
        // C3 reaches to the middle of C3 and E3: keys 0 to 62.
        assert_eq!(find(0).keys, (0, 62));
        assert_eq!(find(0).velocities, (1, 60));
        assert_eq!(find(1).velocities, (61, 127));
        assert_eq!(find(2).keys, (63, 65));
        assert_eq!((find(3).keys, find(3).group), ((66, 127), 1));
        assert_eq!(find(4).group, 1);
        assert_eq!(zones.len(), 5);
        // Each key and velocity has a zone.
        for key in 0..=127 {
            for velocity in [1, 60, 61, 127] {
                assert!(
                    zones.iter().any(|z| z.plays(key, velocity)),
                    "{key} {velocity}"
                );
            }
        }
    }
}
