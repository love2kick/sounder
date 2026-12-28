//! The wavetables of a synth: the state line and the band-limited banks.
//!
//! - The tables and the remap curves ([`WavePatch`]) are one state line
//!   `waves <version> <patch>` ([`encode_waves`], [`decode_waves`]). Synth v2
//!   presets and the plugin states with [`crate::SynthDef::WAVES`] use the
//!   same line. A state without the line has no tables.
//! - [`WaveBanks`] are the band-limited copies of the tables of a patch. The
//!   main thread makes them at a state load and gives them to the audio
//!   thread through a [`crate::mailbox::Mailbox`]: the audio thread never
//!   makes or frees a table.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sounder_core::wave::OSCILLATORS;
pub use sounder_core::wave::WavePatch;
use sounder_dsp::wavebank::{self, WaveBank};

use crate::kit::KIT_WORD;

/// The first word of the state line of the wavetables.
pub const WAVES_WORD: &str = "waves";

/// The version of the wavetable line with a factory table by its name
/// (version 1 lines have only samples). A load ignores a line of another
/// version.
const WAVES_VERSION: u32 = 2;

/// The version of a wavetable line without factory tables: older builds read it.
const WAVES_SAMPLES_VERSION: u32 = 1;

/// The version of the wavetable line with a table by its recipe (a formula
/// or harmonic levels). Older builds ignore the line.
const WAVES_RECIPE_VERSION: u32 = 3;

/// Give the state line of the wavetables and the remap curves `waves` with
/// its line end, or an empty text for an empty patch. The samples are Base64
/// text in the RON line.
pub fn encode_waves(waves: &WavePatch) -> String {
    if waves.is_empty() {
        return String::new();
    }
    // A patch has only names, Base64 text and numbers: the RON text does not fail.
    let text = ron::to_string(waves).unwrap_or_default();
    let tables = || waves.tables.iter().flatten();
    let version = if tables().any(|t| t.recipe().is_some()) {
        WAVES_RECIPE_VERSION
    } else if tables().any(|t| t.is_factory()) {
        WAVES_VERSION
    } else {
        WAVES_SAMPLES_VERSION
    };
    let line = format!("{WAVES_WORD} {version} {text}\n");
    // A decode puts the curves in order: only then it gives the patch of this line.
    if waves.clone().normalized().remaps == waves.remaps {
        debug_assert!(ron::from_str::<WavePatch>(&text).is_ok_and(|read| read == *waves));
        *newest_line() = Some(NewestLine {
            line: line.clone(),
            patch: waves.clone(),
            is_encoded: true,
        });
    }
    line
}

/// The newest wavetable line of this process. An edit of a table reads and writes the line of
/// some hundred kB in the project and in the plugin: with it, one write is enough.
struct NewestLine {
    /// The line with its line end.
    line: String,
    /// The patch that a read of the line gives.
    patch: WavePatch,
    /// Tells if [`encode_waves`] wrote the line.
    is_encoded: bool,
}

impl NewestLine {
    /// Tell if `line` (with or without its line end) is this line.
    fn is(&self, line: &str) -> bool {
        self.line.trim_end_matches('\n') == line.trim_end_matches('\n')
    }
}

/// See [`NewestLine`].
static NEWEST: Mutex<Option<NewestLine>> = Mutex::new(None);

fn newest_line() -> MutexGuard<'static, Option<NewestLine>> {
    // The value changes in one step: it is correct also after a panic.
    NEWEST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Give the patch text of a wavetable line, or `None` for another line or another version.
fn patch_text(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(WAVES_WORD)?.strip_prefix(' ')?;
    let (version, text) = rest.split_once(' ')?;
    matches!(
        version.parse(),
        Ok(WAVES_SAMPLES_VERSION | WAVES_VERSION | WAVES_RECIPE_VERSION)
    )
    .then_some(text)
}

/// Give the wavetable line of a state text with its line end, if [`encode_waves`] of this process
/// wrote it a short time ago: it is the line that a new encode of its patch gives.
pub(crate) fn encoded_line(state: &str) -> Option<String> {
    let line = (state.lines()).find(|line| patch_text(line).is_some())?;
    let newest = newest_line();
    let newest = newest.as_ref()?;
    (newest.is_encoded && newest.is(line)).then(|| newest.line.clone())
}

/// Read the wavetable line of a state text. A state without a line, with a
/// line of another version or with a bad line gives an empty patch.
pub fn decode_waves(state: &str) -> WavePatch {
    let known = |line| Some((line, patch_text(line)?));
    let Some((line, text)) = state.lines().find_map(known) else {
        return WavePatch::default();
    };
    if let Some(newest) = &*newest_line()
        && newest.is(line)
    {
        return newest.patch.clone();
    }
    let patch = ron::from_str::<WavePatch>(text)
        .ok()
        .map(WavePatch::normalized)
        .unwrap_or_default();
    *newest_line() = Some(NewestLine {
        line: format!("{line}\n"),
        patch: patch.clone(),
        is_encoded: false,
    });
    patch
}

/// Give `state` with the wavetable line of `waves` in place of its old line.
pub fn replace_waves(state: &str, waves: &WavePatch) -> String {
    let mut text: String = state
        .lines()
        .filter(|line| !line.starts_with(WAVES_WORD))
        .flat_map(|line| [line, "\n"])
        .collect();
    text.push_str(&encode_waves(waves));
    text
}

/// Tell if two state texts have the same lines of the Mod kit and the wavetables: then
/// [`decode_kit`](crate::kit::decode_kit) and [`decode_waves`] give the same for both. A
/// comparison of the texts takes much less time than reading large tables.
///
/// `false` does not tell that the kits and the tables are different: one state can have two texts.
pub fn has_same_kit_text(a: &str, b: &str) -> bool {
    // Each word on its own: an edit puts its line at the end, so the order differs.
    [KIT_WORD, WAVES_WORD].into_iter().all(|word| {
        let lines = |state| str::lines(state).filter(|line| line.starts_with(word));
        lines(a).eq(lines(b))
    })
}

/// The band-limited tables of the oscillators of a synth, `None` for an
/// oscillator without a user table.
#[derive(Debug, Default, Clone)]
pub struct WaveBanks {
    /// The bank of each oscillator.
    pub banks: [Option<Arc<WaveBank>>; OSCILLATORS],
}

impl WaveBanks {
    /// Make the banks of the tables of `waves` (main thread: it can take
    /// 0.1 s for a large table). Equal tables share one bank.
    pub fn new(waves: &WavePatch) -> Self {
        Self {
            banks: waves
                .tables
                .each_ref()
                .map(|table| table.as_deref().map(wavebank::bank)),
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::wavefactory;

    use super::*;

    #[test]
    fn the_wave_line_reads_back_and_replaces_the_old_line() {
        let mut waves = WavePatch::default();
        waves.tables[0] = wavefactory::table("PWM").map(Arc::new);
        let line = encode_waves(&waves);
        assert!(
            line.starts_with("waves 2 (") && line.ends_with('\n'),
            "{line}"
        );
        // A factory table keeps only its name: the line is short.
        assert!(line.len() < 200, "{}", line.len());
        let state = format!("sounder-synth 1\n1 2\n{line}");
        assert_eq!(decode_waves(&state), waves);
        let empty = replace_waves(&state, &WavePatch::default());
        assert_eq!(empty, "sounder-synth 1\n1 2\n");
        assert!(decode_waves(&empty).is_empty());
        assert!(
            decode_waves("waves 4 (tables: (Some((name: \"PWM\", factory: 1)), None, None))\n")
                .is_empty()
        );
        assert_eq!(decode_waves(&replace_waves(&empty, &waves)), waves);
        let banks = WaveBanks::new(&waves);
        assert_eq!(banks.banks[0].as_ref().map(|b| b.frame_count()), Some(32));
        assert!(banks.banks[1].is_none());
    }

    #[test]
    fn states_have_the_same_kit_text_only_with_the_same_kit_and_waves() {
        let state = |values: &str, kit: &str, waves: &str| {
            format!("sounder-synth 1\n{values}\n{kit}\n{waves}\n")
        };
        let first = state("1 2", "kit 1 (a)", "waves 2 (b)");
        assert!(has_same_kit_text(
            &first,
            &state("1 3", "kit 1 (a)", "waves 2 (b)")
        ));
        // An edit of the routes puts the kit after the tables.
        let other_order = state("1 2", "waves 2 (b)", "kit 1 (a)");
        assert!(has_same_kit_text(&first, &other_order));
        for other in [
            state("1 2", "kit 1 (c)", "waves 2 (b)"),
            state("1 2", "kit 1 (a)", "waves 2 (c)"),
            state("1 2", "kit 1 (a)", ""),
            state("1 2", "", "waves 2 (b)"),
            String::new(),
        ] {
            assert!(!has_same_kit_text(&first, &other), "{other}");
            assert!(!has_same_kit_text(&other, &first), "{other}");
        }
    }

    #[test]
    fn a_recipe_table_keeps_its_recipe_in_a_short_line() {
        let recipe = sounder_core::wave::Recipe::Formula {
            text: "sin(2*pi*x) * (1 - y) + (2*x - 1) * y".into(),
            frames: 64,
        };
        let table = sounder_core::wave::TableData::from_recipe("Morph", recipe).unwrap();
        let mut waves = WavePatch::default();
        waves.tables[1] = Some(Arc::new(table));
        let line = encode_waves(&waves);
        assert!(line.starts_with("waves 3 ("), "{line}");
        assert!(line.len() < 300, "{}", line.len());
        assert_eq!(decode_waves(&line), waves);
    }

    /// The kept line changes no answer: a line of the encode gives itself again, any other line
    /// is not taken for one.
    #[test]
    fn a_kept_line_gives_the_same_patch_and_the_same_text() {
        let samples = |step: f32| (0..4_096).map(|n| (n as f32 * step).sin()).collect();
        let table = |step| sounder_core::wave::TableData::new("Drawn", samples(step));
        let mut waves = WavePatch::default();
        waves.remaps[1] = vec![[0.0, -0.0], [0.4, 0.9], [1.0, 1.0]];
        for step in [0.01, 0.02, 0.01] {
            waves.tables[0] = table(step).map(Arc::new);
            let line = encode_waves(&waves);
            let state = format!("sounder-synth 1\n1 2\n{line}");
            for forgets in [false, true] {
                if forgets {
                    *newest_line() = None;
                }
                let read = decode_waves(&state);
                assert_eq!(read, waves);
                assert_eq!(encode_waves(&read), line);
            }
        }
        // Curves out of order: the text of the read patch is another one.
        waves.remaps[1].reverse();
        let line = encode_waves(&waves);
        assert_ne!(encode_waves(&decode_waves(&line)), line);
        assert_eq!(encoded_line(&line), None);
    }
}
