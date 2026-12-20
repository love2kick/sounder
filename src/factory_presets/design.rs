//! The sound design presets of the synth version 2 (phase 108): presets that
//! use the factory wavetables, the warps, the voice route, the per-voice
//! inserts, the effect chain and the Mod kit.
//!
//! A preset is made with [`Design`]: the changed values (numbers, or the
//! step names of a stepped parameter), the factory tables, the links of the
//! voice route and the Mod kit. Its state has the lines of all of them.

use std::sync::Arc;

use sounder_core::route::{Link, Node, RoutePatch};
use sounder_core::wave::WavePatch;
use sounder_core::wavefactory;
use sounder_dsp::param::ParamInfo;
use sounder_dsp::synth2::{self as s2, FIRST_KIT_ENVELOPE, FIRST_KIT_LFO};
use sounder_modkit::{EnvDef, LfoDef, LfoMode, LfoSettings, ModPatch, Route, Source};

use crate::presets;

/// A sound design preset of the synth version 2 under construction.
pub(super) struct Design {
    /// The preset name.
    pub name: &'static str,
    /// The tags: the category first.
    pub tags: &'static [&'static str],
    params: &'static [ParamInfo],
    changes: Vec<(String, f32)>,
    waves: WavePatch,
    route: RoutePatch,
    mods: ModPatch,
}

impl Design {
    /// Start a preset with the default values.
    fn new(name: &'static str, tags: &'static [&'static str]) -> Self {
        Self {
            name,
            tags,
            params: &s2::PARAMS,
            changes: Vec::new(),
            waves: WavePatch::default(),
            route: RoutePatch::default(),
            mods: ModPatch::default(),
        }
    }

    /// Give the index of the parameter `name`.
    ///
    /// # Panics
    ///
    /// Panics if the synth has no such parameter: a factory table error.
    fn index(&self, name: &str) -> usize {
        self.params
            .iter()
            .position(|info| info.name == name)
            .unwrap_or_else(|| panic!("no parameter {name}"))
    }

    /// Set parameter `name` to `value`.
    fn v(mut self, name: &str, value: f32) -> Self {
        let info = &self.params[self.index(name)];
        assert_eq!(
            info.clamp(value),
            value,
            "{}: {name} out of range",
            self.name
        );
        self.changes.retain(|(n, _)| n != name);
        self.changes.push((name.to_owned(), value));
        self
    }

    /// Set the stepped parameter `name` to its step `step`.
    fn s(self, name: &str, step: &str) -> Self {
        let info = &self.params[self.index(name)];
        let value = info
            .steps
            .iter()
            .position(|s| *s == step)
            .unwrap_or_else(|| panic!("{name} has no step {step}"));
        self.v(name, value as f32)
    }

    /// Play the factory wavetable `table` on oscillator `osc` (1 to 3).
    fn table(mut self, osc: usize, table: &str) -> Self {
        let data = wavefactory::table(table).unwrap_or_else(|| panic!("no factory table {table}"));
        self.waves.tables[osc - 1] = Some(Arc::new(data));
        self.s(&format!("Osc {osc} wave"), "Table")
            .s(&format!("Osc {osc} table"), "User")
    }

    /// Set the links of the voice route.
    fn links(mut self, links: Vec<Link>) -> Self {
        self.route.links = links;
        self
    }

    /// Add a Mod kit LFO with `points`, the free rate `rate` in Hz or the
    /// sync `sync` in quarter notes (0: free), and the mode.
    fn lfo(
        mut self,
        points: Vec<sounder_modkit::Point>,
        rate: f32,
        sync: f32,
        mode: LfoMode,
    ) -> Self {
        self.mods.lfos.push(LfoDef {
            settings: LfoSettings {
                rate,
                sync,
                mode,
                ..LfoSettings::default()
            },
            points,
        });
        self
    }

    /// Add a Mod kit envelope.
    fn env(mut self, env: EnvDef) -> Self {
        self.mods.envelopes.push(env);
        self
    }

    /// Add a route from `source` to parameter `target` with `amount`.
    fn route(mut self, source: Source, target: &str, amount: f32) -> Self {
        let index = self.index(target);
        assert!(s2::is_mod_target(index), "{target} is not a Mod kit target");
        self.mods
            .routes
            .push(Route::new(source, index as u16, amount));
        self
    }

    /// Give the preset state: the values, the kit, the tables and the route.
    pub fn state(&self) -> Vec<u8> {
        let mut state = super::state(self.params, &self.changes);
        state.extend(sounder_synths::kit::encode_kit(&self.mods).into_bytes());
        state.extend(presets::encode_waves(&self.waves).into_bytes());
        state.extend(presets::encode_route(&self.route).into_bytes());
        state
    }
}

/// Give Mod kit LFO `n` (from 1) of the synth version 2 as a source.
fn kit_lfo(n: usize) -> Source {
    Source::Lfo((FIRST_KIT_LFO + n - 1) as u8)
}

/// Give Mod kit envelope `n` (from 1) of the synth version 2 as a source.
fn kit_env(n: usize) -> Source {
    Source::Env((FIRST_KIT_ENVELOPE + n - 1) as u8)
}

/// Give a DAHDSR envelope with the attack, decay, sustain and release.
fn adsr(attack: f32, decay: f32, sustain: f32, release: f32) -> EnvDef {
    EnvDef {
        attack,
        decay,
        sustain,
        release,
        ..EnvDef::default()
    }
}

/// Give the points of a square LFO from 1 to -1.
fn square() -> Vec<sounder_modkit::Point> {
    let mut high = sounder_modkit::Point::new(0.0, 1.0);
    high.step = true;
    let mut low = sounder_modkit::Point::new(0.5, -1.0);
    low.step = true;
    vec![high, low]
}

/// Give the links of a serial route with insert 1 after the filters.
fn filters_into_insert() -> Vec<Link> {
    let mut links = RoutePatch::classic_links(false);
    links.pop();
    links.extend([
        Link::new(Node::Filter(1), Node::Insert(0)),
        Link::new(Node::Insert(0), Node::Out),
    ]);
    links
}

/// The sound design presets, in the order of the categories.
pub(super) fn presets() -> Vec<Design> {
    vec![
        // Basses.
        Design::new("Table growl bass", &["bass", "wavetable", "growl", "mono"])
            .table(1, "FM Sweep")
            .v("Osc 1 shape", 0.3)
            .v("Osc 2 level", 0.0)
            .v("Sub level", 0.35)
            .s("Filter 1 type", "Low 24")
            .v("Filter 1 cutoff", 900.0)
            .v("Filter 1 env", 1.0)
            .s("FX 1 type", "Soft drive")
            .v("FX 1 amount", 0.4)
            .s("Voice mode", "Mono")
            .v("Amp release", 0.1)
            .lfo(LfoDef::sine(), 2.0, 1.0, LfoMode::Retrigger)
            .route(kit_lfo(1), "Osc 1 shape", 0.35)
            .v("Volume", 2.0),
        Design::new("Fold sub bass", &["bass", "deep", "fold"])
            .s("Osc 1 wave", "Sine")
            .s("Osc 1 warp 1", "Mirror")
            .v("Osc 1 depth 1", 0.3)
            .v("Osc 2 level", 0.0)
            .s("Filter 1 type", "Low 12")
            .v("Filter 1 cutoff", 2_000.0)
            .v("Filter 1 env", 0.0)
            .s("Voice mode", "Mono")
            .v("Amp release", 0.08)
            .env(adsr(0.002, 0.25, 0.2, 0.1))
            .route(kit_env(1), "Osc 1 depth 1", 0.5)
            .v("Volume", 2.0),
        Design::new("Morph reese", &["bass", "wide", "unison", "morph"])
            .v("Osc 2 level", 0.0)
            .s("Unison voices", "3")
            .v("Unison detune", 25.0)
            .v("Unison spread", 0.6)
            .s("Filter 1 type", "SVF morph")
            .v("Filter 1 cutoff", 600.0)
            .v("Filter 1 env", 0.5)
            .s("Voice mode", "Mono")
            .lfo(LfoDef::sine(), 0.25, 0.0, LfoMode::Free)
            .route(kit_lfo(1), "Filter 1 morph", 0.5)
            .v("Volume", 4.0),
        Design::new("Ladder acid bass", &["bass", "acid", "route", "resonant"])
            .v("Osc 2 level", 0.0)
            .s("Filter 1 type", "Ladder")
            .v("Filter 1 cutoff", 350.0)
            .v("Filter 1 resonance", 0.45)
            .v("Filter 1 env", 4.0)
            .v("Filter env decay", 0.2)
            .v("Filter env sustain", 0.0)
            .s("FX 1 type", "Tube drive")
            .v("FX 1 amount", 0.5)
            .links(filters_into_insert())
            .s("Voice mode", "Mono")
            .v("Amp release", 0.06)
            .v("Volume", 0.0),
        // Leads.
        Design::new("Sync scream lead", &["lead", "sync", "bright"])
            .s("Osc 1 warp 1", "Sync")
            .v("Osc 1 depth 1", 0.2)
            .v("Osc 2 level", 0.0)
            .s("Filter 1 type", "Low 24")
            .v("Filter 1 cutoff", 6_000.0)
            .v("Filter 1 env", 0.5)
            .env(adsr(0.01, 0.6, 0.3, 0.3))
            .route(kit_env(1), "Osc 1 depth 1", 0.6)
            .s("Voice mode", "Legato")
            .v("Glide time", 0.05)
            .s("Delay", "On")
            .v("Delay mix", 0.2)
            .v("Volume", 2.0),
        Design::new("Talk box lead", &["lead", "vocal", "wavetable"])
            .table(1, "Talk Yeah")
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 5_000.0)
            .v("Filter 1 env", 0.0)
            .lfo(LfoDef::triangle(), 1.0, 2.0, LfoMode::Retrigger)
            .route(kit_lfo(1), "Osc 1 shape", 0.5)
            .s("Voice mode", "Mono")
            .s("Reverb", "On")
            .v("Reverb mix", 0.15)
            .v("Volume", 4.0),
        Design::new("Hyper saw lead", &["lead", "wide", "supersaw"])
            .s("Unison voices", "7")
            .v("Unison detune", 18.0)
            .v("Unison spread", 0.8)
            .v("Filter 1 cutoff", 4_500.0)
            .v("Filter 1 env", 1.0)
            .s("Hyper", "On")
            .v("Hyper mix", 0.4)
            .s("Reverb", "On")
            .v("Reverb mix", 0.2)
            .v("Volume", 6.0),
        Design::new("PWM glide lead", &["lead", "mono", "pwm"])
            .s("Osc 1 wave", "Pulse")
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 3_000.0)
            .v("Filter 1 env", 1.0)
            .lfo(LfoDef::triangle(), 4.5, 0.0, LfoMode::Free)
            .route(kit_lfo(1), "Osc 1 shape", 0.3)
            .s("Voice mode", "Legato")
            .v("Glide time", 0.12)
            .s("Chorus", "On")
            .v("Volume", 0.0),
        // Pads.
        Design::new("Choir table pad", &["pad", "vocal", "wavetable", "wide"])
            .table(1, "Choir Ooh Aah")
            .table(2, "Vowels AEIOU")
            .v("Osc 2 fine", 8.0)
            .v("Osc 2 level", 0.6)
            .v("Filter 1 cutoff", 4_000.0)
            .v("Filter 1 env", 0.0)
            .v("Amp attack", 0.8)
            .v("Amp release", 2.0)
            .lfo(LfoDef::sine(), 0.15, 0.0, LfoMode::Free)
            .route(kit_lfo(1), "Osc 1 shape", 0.4)
            .route(kit_lfo(1), "Osc 2 shape", -0.4)
            .s("Chorus", "On")
            .s("Reverb", "On")
            .v("Reverb mix", 0.35)
            .v("Volume", 6.0),
        Design::new("Harmonic drift pad", &["pad", "evolving", "wavetable"])
            .table(1, "Harmonic Sweep")
            .v("Osc 2 level", 0.0)
            .s("Unison voices", "3")
            .v("Unison detune", 12.0)
            .v("Filter 1 cutoff", 3_000.0)
            .v("Filter 1 env", 0.0)
            .v("Amp attack", 1.2)
            .v("Amp release", 2.5)
            .env(adsr(3.0, 2.0, 0.6, 2.0))
            .route(kit_env(1), "Osc 1 shape", 0.7)
            .s("Phaser", "On")
            .s("Reverb", "On")
            .v("Reverb mix", 0.3)
            .v("Volume", 6.0),
        Design::new("Glass hyper pad", &["pad", "glass", "bright"])
            .table(1, "Bell Bright")
            .v("Osc 1 shape", 0.4)
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 7_000.0)
            .v("Filter 1 env", 0.0)
            .v("Amp attack", 0.5)
            .v("Amp release", 2.0)
            .s("Hyper", "On")
            .v("Hyper mix", 0.5)
            .s("Reverb", "On")
            .v("Reverb size", 0.85)
            .v("Reverb mix", 0.4)
            .v("Volume", 6.0),
        Design::new("Stepped motion pad", &["pad", "dark", "rhythmic"])
            .v("Osc 2 fine", 10.0)
            .s("Filter 1 type", "Low 24")
            .v("Filter 1 cutoff", 500.0)
            .v("Filter 1 resonance", 0.4)
            .v("Filter 1 env", 0.0)
            .v("Amp attack", 0.4)
            .v("Amp release", 1.5)
            .lfo(square(), 2.0, 0.5, LfoMode::Free)
            .route(kit_lfo(1), "Filter 1 cutoff", 0.25)
            .s("Delay", "On")
            .v("Delay mix", 0.25)
            .v("Volume", 3.0),
        // Plucks.
        Design::new("Comb pluck", &["pluck", "comb", "insert"])
            .v("Osc 2 level", 0.0)
            .s("Noise type", "Pink")
            .v("Noise level", 0.3)
            .v("Filter 1 cutoff", 5_000.0)
            .v("Filter 1 env", 1.0)
            .s("FX 1 type", "Comb")
            .v("FX 1 feedback", 0.7)
            .v("FX 1 key track", 1.0)
            .v("Amp decay", 0.4)
            .v("Amp sustain", 0.0)
            .v("Amp release", 0.3)
            .v("Volume", 2.0),
        Design::new("Bell table pluck", &["pluck", "bell", "wavetable"])
            .table(1, "Bell Bright")
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 1_500.0)
            .v("Filter 1 env", 3.0)
            .v("Filter env decay", 0.3)
            .v("Filter env sustain", 0.0)
            .v("Amp decay", 0.8)
            .v("Amp sustain", 0.0)
            .v("Amp release", 0.6)
            .s("Reverb", "On")
            .v("Reverb mix", 0.2)
            .v("Volume", 6.0),
        Design::new("Crush pluck", &["pluck", "digital", "crush"])
            .table(1, "Bit Crush")
            .v("Osc 2 level", 0.0)
            .s("FX 1 type", "Crush")
            .v("FX 1 amount", 0.3)
            .v("Filter 1 cutoff", 2_500.0)
            .v("Filter 1 env", 2.0)
            .v("Filter env decay", 0.2)
            .v("Filter env sustain", 0.0)
            .v("Amp decay", 0.3)
            .v("Amp sustain", 0.0)
            .v("Amp release", 0.2)
            .v("Volume", 5.0),
        // Keys.
        Design::new("Drawbar table organ", &["keys", "organ", "wavetable"])
            .table(1, "Organ Drawbars")
            .v("Osc 1 shape", 0.5)
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 8_000.0)
            .v("Filter 1 env", 0.0)
            .v("Amp attack", 0.005)
            .v("Amp release", 0.08)
            .s("Chorus", "On")
            .v("Volume", 6.0),
        Design::new("FM table keys", &["keys", "fm", "electric"])
            .table(1, "FM 2 to 1")
            .v("Osc 1 shape", 0.1)
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 6_000.0)
            .v("Filter 1 env", 0.0)
            .v("Amp decay", 1.5)
            .v("Amp sustain", 0.3)
            .v("Amp release", 0.4)
            .route(Source::Velocity, "Osc 1 shape", 0.25)
            .s("Chorus", "On")
            .v("Volume", 6.0),
        Design::new("Phase dist keys", &["keys", "warm", "compressed"])
            .table(1, "Phase Distortion")
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 4_000.0)
            .v("Filter 1 env", 1.0)
            .v("Amp decay", 1.0)
            .v("Amp sustain", 0.5)
            .v("Amp release", 0.3)
            .env(adsr(0.005, 0.8, 0.2, 0.3))
            .route(kit_env(1), "Osc 1 shape", 0.6)
            .s("Compressor", "On")
            .v("Volume", 2.0),
        // Arps.
        Design::new("Step table arp", &["arp", "digital", "short"])
            .table(1, "Sample Steps")
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 5_000.0)
            .v("Filter 1 env", 0.0)
            .v("Amp decay", 0.15)
            .v("Amp sustain", 0.0)
            .v("Amp release", 0.1)
            .route(Source::Random, "Osc 1 shape", 0.6)
            .s("Delay", "On")
            .v("Delay mix", 0.3)
            .v("Volume", 4.0),
        Design::new("Gated vowel arp", &["arp", "gate", "vocal"])
            .table(1, "Formant Sweep")
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 6_000.0)
            .v("Filter 1 env", 0.0)
            .lfo(square(), 2.0, 0.25, LfoMode::Free)
            .route(kit_lfo(1), "Osc 1 level", -0.5)
            .lfo(LfoDef::saw(), 0.5, 4.0, LfoMode::Free)
            .route(kit_lfo(2), "Osc 1 shape", 0.5)
            .v("Volume", 6.0),
        // Effects.
        Design::new("Noise riser", &["fx", "riser", "noise"])
            .v("Osc 1 level", 0.0)
            .v("Osc 2 level", 0.0)
            .v("Noise level", 1.0)
            .s("Filter 1 type", "Band 12")
            .v("Filter 1 cutoff", 300.0)
            .v("Filter 1 resonance", 0.5)
            .v("Filter 1 env", 0.0)
            .env(adsr(2.0, 0.1, 1.0, 1.0))
            .route(kit_env(1), "Filter 1 cutoff", 0.8)
            .s("Reverb", "On")
            .v("Reverb mix", 0.3)
            .v("Volume", -6.0),
        Design::new("Glitch drop", &["fx", "digital", "glitch"])
            .table(1, "Digital Glitch")
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 8_000.0)
            .v("Filter 1 env", 0.0)
            .env(adsr(0.001, 1.0, 0.0, 0.5))
            .route(kit_env(1), "Osc 1 semi", -0.5)
            .lfo(square(), 8.0, 0.0, LfoMode::Retrigger)
            .route(kit_lfo(1), "Osc 1 shape", 0.5)
            .v("Amp decay", 1.0)
            .v("Amp sustain", 0.0)
            .v("Volume", 4.0),
        // Drums.
        Design::new("Fold kick", &["drums", "kick", "fold"])
            .s("Osc 1 wave", "Sine")
            .s("Osc 1 warp 1", "Mirror")
            .v("Osc 1 depth 1", 0.2)
            .v("Osc 2 level", 0.0)
            .v("Filter 1 cutoff", 3_000.0)
            .v("Filter 1 env", 0.0)
            .env(adsr(0.001, 0.08, 0.0, 0.05))
            .route(kit_env(1), "Osc 1 semi", 0.7)
            .v("Amp decay", 0.35)
            .v("Amp sustain", 0.0)
            .v("Amp release", 0.05)
            .v("Volume", 6.0),
        Design::new("Metal hat", &["drums", "hat", "metal"])
            .v("Osc 1 level", 0.0)
            .v("Osc 2 level", 0.0)
            .s("Noise type", "Metal")
            .v("Noise level", 1.0)
            .s("Filter 1 type", "High 24")
            .v("Filter 1 cutoff", 7_000.0)
            .v("Filter 1 env", 0.0)
            .v("Amp decay", 0.08)
            .v("Amp sustain", 0.0)
            .v("Amp release", 0.05)
            .v("Volume", 6.0),
    ]
}
