//! The Mod kit ([`sounder_modkit`]) in the synth plugins.
//!
//! - The routes and the modulators of a synth are one state line `kit <version> <patch>`
//!   ([`encode_kit`], [`decode_kit`]). The patch is RON text on one line. A
//!   state without the line has no routes, so an old state sounds as before.
//! - [`KitMailbox`] gives a new [`Kit`] from the main thread (a state load)
//!   to the audio thread without a lock and without an allocation in the
//!   audio thread.
//! - [`KitVoices`] runs the kit for the voices of an engine: the modulators
//!   of each voice, the matrix, and the modulated parameter values.
//!
//! The amount of a route is a part of the range of the target (see
//! [`sounder_modkit::Route`]). A parameter in Hz with a range above 0 (a
//! cutoff) moves in octaves: amount 1 is all the octaves of its range.

use std::sync::atomic::{AtomicPtr, Ordering};

use sounder_dsp::TransportInfo;
use sounder_modkit::{Kit, Matrix, ModPatch, SOURCE_COUNT, SourceValues, VoiceContext, VoiceMods};

use crate::params::ParamSpec;

/// The first word of the state line of the kit.
pub const KIT_WORD: &str = "kit";

/// The version of the state line of the kit. A load ignores a line of another version.
pub const KIT_VERSION: u32 = 1;

/// Give the state line of `patch` with its line end, or an empty text for an empty patch.
pub fn encode_kit(patch: &ModPatch) -> String {
    if patch.is_empty() {
        return String::new();
    }
    // A patch has only numbers, names and lists: the RON text does not fail.
    let text = ron::to_string(patch).unwrap_or_default();
    format!("{KIT_WORD} {KIT_VERSION} {text}\n")
}

/// Read the kit line of a state text. A state without a line, with a line of
/// another version or with a bad line gives an empty patch.
pub fn decode_kit(state: &str) -> ModPatch {
    state
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix(KIT_WORD)?.strip_prefix(' ')?;
            let (version, text) = rest.split_once(' ')?;
            (version.parse() == Ok(KIT_VERSION)).then_some(text)
        })
        .and_then(|text| ron::from_str::<ModPatch>(text).ok())
        .map(ModPatch::normalized)
        .unwrap_or_default()
}

/// Give `state` with the kit line of `patch` in place of its old kit line.
pub fn replace_kit(state: &str, patch: &ModPatch) -> String {
    let mut text: String = state
        .lines()
        .filter(|line| !line.starts_with(KIT_WORD))
        .flat_map(|line| [line, "\n"])
        .collect();
    text.push_str(&encode_kit(patch));
    text
}

/// A factory preset of a synth plugin with Mod kit routes.
#[derive(Debug, Clone, PartialEq)]
pub struct KitPreset {
    /// The preset name.
    pub name: &'static str,
    /// The tags: the category first.
    pub tags: &'static [&'static str],
    /// The values that differ from the defaults: (parameter ID, value).
    pub changes: Vec<(u32, f64)>,
    /// The routes and the modulators.
    pub kit: ModPatch,
}

/// The hand-over of a [`Kit`] from the main thread to the audio thread.
///
/// The main thread posts a new kit ([`KitMailbox::post`]). The audio thread
/// swaps it with its kit ([`KitMailbox::take`]) and keeps the old one in the
/// mailbox. The next post frees the old kit in the main thread.
#[derive(Debug, Default)]
pub struct KitMailbox {
    /// The new kit for the audio thread, or null.
    pending: AtomicPtr<Kit>,
    /// The old kit from the audio thread, or null. Only the audio thread sets it.
    retired: AtomicPtr<Kit>,
}

impl KitMailbox {
    /// Give `kit` to the audio thread. Main thread only: it frees the kits
    /// that the audio thread is done with.
    pub fn post(&self, kit: Box<Kit>) {
        free(self.retired.swap(std::ptr::null_mut(), Ordering::AcqRel));
        free(self.pending.swap(Box::into_raw(kit), Ordering::AcqRel));
    }

    /// Give a posted kit to `swap` (audio thread). `swap` exchanges it with
    /// the kit of the engine. Nothing happens while the old kit of the last
    /// swap waits for the main thread.
    pub fn take(&self, swap: impl FnOnce(&mut Kit)) {
        // Only this thread makes `retired` not null: the check stays true until the store.
        if !self.retired.load(Ordering::Acquire).is_null() {
            return;
        }
        let pointer = self.pending.swap(std::ptr::null_mut(), Ordering::AcqRel);
        if pointer.is_null() {
            return;
        }
        // SAFETY: `post` made the pointer with `Box::into_raw`, and the swap
        // to null gave it to this thread alone.
        swap(unsafe { &mut *pointer });
        self.retired.store(pointer, Ordering::Release);
    }
}

impl Drop for KitMailbox {
    fn drop(&mut self) {
        free(*self.pending.get_mut());
        free(*self.retired.get_mut());
    }
}

/// Free a kit of [`KitMailbox`], if the pointer is not null.
fn free(pointer: *mut Kit) {
    if !pointer.is_null() {
        // SAFETY: the mailbox pointers come from `Box::into_raw`, and the
        // caller took the pointer out of the mailbox: nobody else has it.
        drop(unsafe { Box::from_raw(pointer) });
    }
}

/// Give `base` moved by the modulation `offset` (a part of the range of `spec`).
#[inline]
pub fn modulated(spec: &ParamSpec, base: f32, offset: f32) -> f32 {
    if offset == 0.0 {
        return base;
    }
    let (min, max) = (spec.min as f32, spec.max as f32);
    let value = if spec.unit == "Hz" && min > 0.0 {
        base * (offset * (max / min).log2()).exp2()
    } else {
        base + offset * (max - min)
    };
    value.clamp(min, max)
}

/// The Mod kit of the `V` voices of an engine with `P` parameters.
pub struct KitVoices<const V: usize, const P: usize> {
    kit: Box<Kit>,
    matrix: Box<Matrix>,
    voices: [VoiceMods; V],
    /// The modulation of each parameter of each voice, a part of the parameter range.
    mods: Box<[[f32; P]; V]>,
    /// The values of the sources of the voice that runs.
    sources: SourceValues,
    /// The number of the first LFO and envelope of the kit (see [`VoiceContext`]).
    first: (usize, usize),
}

impl<const V: usize, const P: usize> KitVoices<V, P> {
    /// Make the kit without routes. `first_lfo` and `first_envelope` are the
    /// numbers (from 0) of the first LFO and envelope of the kit: the synth
    /// has the ones before them.
    pub fn new(first_lfo: usize, first_envelope: usize) -> Self {
        Self {
            kit: Box::default(),
            matrix: Box::default(),
            voices: [VoiceMods::default(); V],
            mods: Box::new([[0.0; P]; V]),
            sources: [0.0; SOURCE_COUNT],
            first: (first_lfo, first_envelope),
        }
    }

    /// Exchange the kit with `kit` and compile its routes (audio thread, no allocation).
    pub fn swap(&mut self, kit: &mut Kit) {
        std::mem::swap(&mut *self.kit, kit);
        self.matrix.build([], self.kit.routes(), P, |_| false);
        for row in self.mods.iter_mut() {
            row.fill(0.0);
        }
    }

    /// Tell if a route plays. Without routes the engine skips the kit.
    #[inline]
    pub fn is_on(&self) -> bool {
        !self.matrix.is_empty()
    }

    /// Tell if a route modulates parameter `index`.
    #[inline]
    pub fn modulates(&self, index: usize) -> bool {
        self.matrix.modulates(index)
    }

    /// Start a note on `voice`: the kit LFOs, envelopes and lanes start again.
    pub fn start(&mut self, voice: usize) {
        if let Some(mods) = self.voices.get_mut(voice) {
            mods.start(&self.kit);
        }
    }

    /// End the note of `voice`: the kit envelopes release.
    pub fn release(&mut self, voice: usize) {
        if let Some(mods) = self.voices.get_mut(voice) {
            mods.release();
        }
    }

    /// Run the kit for `voice` for one control block of `seconds`.
    ///
    /// `fill` writes the sources of the synth into the source values: its
    /// LFOs and envelopes, the velocity, the key and the controllers.
    /// `params` are the parameter values (the base of the modulation).
    pub fn run(
        &mut self,
        voice: usize,
        transport: &TransportInfo,
        seconds: f32,
        fill: impl FnOnce(&mut SourceValues),
    ) {
        let (Some(mods), Some(row)) = (self.voices.get_mut(voice), self.mods.get_mut(voice)) else {
            return;
        };
        fill(&mut self.sources);
        let context = VoiceContext {
            transport,
            seconds,
            first_lfo: self.first.0,
            first_envelope: self.first.1,
        };
        mods.next_values(&self.kit, &self.matrix, &context, &mut self.sources);
        let mut audio = [0.0; P];
        self.matrix.clear(row, &mut audio);
        self.matrix.run(&self.sources, &[], row, &mut audio);
    }

    /// Write the values of `base` with the modulation of `voice` into `out`.
    /// `specs` give the ranges.
    pub fn values(&self, voice: usize, specs: &[ParamSpec], base: &[f32; P], out: &mut [f32; P]) {
        *out = *base;
        let Some(row) = self.mods.get(voice) else {
            return;
        };
        for (index, (value, spec)) in out.iter_mut().zip(specs).enumerate() {
            if self.matrix.modulates(index) {
                *value = modulated(spec, *value, row[index]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_modkit::{LfoDef, Route, Source};

    use super::*;

    fn patch() -> ModPatch {
        ModPatch {
            routes: vec![Route::new(Source::Lfo(2), 1, 0.5)],
            lfos: vec![LfoDef::default()],
            ..ModPatch::default()
        }
    }

    #[test]
    fn the_kit_line_reads_back_and_replaces_the_old_line() {
        let patch = patch();
        let line = encode_kit(&patch);
        assert!(
            line.starts_with("kit 1 (") && line.ends_with('\n'),
            "{line}"
        );
        assert_eq!(line.lines().count(), 1);
        let state = format!("sounder-synth 1\n1 2000\n{line}x 3 0.5\n");
        assert_eq!(decode_kit(&state), patch);
        // An old state, another version and a bad line give no routes.
        assert!(decode_kit("sounder-synth 1\n1 2000\n").is_empty());
        assert!(decode_kit("kit 2 ()\n").is_empty());
        assert!(decode_kit("kit 1 (routes: [\n").is_empty());
        let empty = replace_kit(&state, &ModPatch::default());
        assert_eq!(empty, "sounder-synth 1\n1 2000\nx 3 0.5\n");
        assert_eq!(decode_kit(&replace_kit(&empty, &patch)), patch);
        assert_eq!(encode_kit(&ModPatch::default()), "");
    }

    #[test]
    fn the_mailbox_swaps_the_kit_and_frees_the_old_one() {
        let mailbox = KitMailbox::default();
        let mut engine = Kit::default();
        mailbox.post(Box::new(Kit::new(&patch())));
        mailbox.take(|kit| std::mem::swap(&mut engine, kit));
        assert_eq!(engine.routes().len(), 1);
        // The old kit waits: a second post frees it and the next take works.
        mailbox.post(Box::new(Kit::default()));
        mailbox.take(|kit| std::mem::swap(&mut engine, kit));
        assert!(engine.routes().is_empty());
        mailbox.take(|_| panic!("no new kit"));
    }

    #[test]
    fn cutoff_moves_in_octaves_and_others_in_their_range() {
        let cutoff = ParamSpec::new(1, "Cutoff", 20.0, 20_480.0, 1_000.0, "Hz");
        assert_eq!(modulated(&cutoff, 1_000.0, 0.0), 1_000.0);
        assert!((modulated(&cutoff, 1_000.0, 0.1) - 2_000.0).abs() < 0.5);
        assert_eq!(modulated(&cutoff, 1_000.0, 1.0), 20_480.0);
        let level = ParamSpec::new(2, "Level", 0.0, 1.0, 0.5, "");
        assert_eq!(modulated(&level, 0.5, 0.25), 0.75);
        assert_eq!(modulated(&level, 0.5, -1.0), 0.0);
    }

    #[test]
    fn voices_get_the_modulation_of_their_routes() {
        let specs = [
            ParamSpec::new(1, "A", 0.0, 1.0, 0.5, ""),
            ParamSpec::new(2, "B", 0.0, 1.0, 0.5, ""),
        ];
        let mut voices = KitVoices::<2, 2>::new(2, 3);
        assert!(!voices.is_on());
        let mut kit = Kit::new(&ModPatch {
            routes: vec![Route::new(Source::Velocity, 1, 0.5)],
            ..ModPatch::default()
        });
        voices.swap(&mut kit);
        assert!(voices.is_on() && voices.modulates(1) && !voices.modulates(0));
        voices.start(1);
        let transport = TransportInfo::default();
        voices.run(1, &transport, 0.001, |s| s[Source::Velocity.index()] = 0.8);
        let mut out = [0.0; 2];
        voices.values(1, &specs, &[0.5, 0.5], &mut out);
        assert_eq!(out, [0.5, 0.9]);
        voices.values(0, &specs, &[0.5, 0.5], &mut out);
        assert_eq!(out, [0.5, 0.5]);
    }
}
