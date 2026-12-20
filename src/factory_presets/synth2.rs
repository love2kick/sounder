//! The factory presets of the synth version 2, with tags for the browser.
//!
//! The values are the changes from the default values. The matrix slots 1 to 3
//! keep their default (MPE slide, MPE pressure and aftertouch to the cutoff),
//! so the presets use the slots 4 and up.

/// A preset: the name, the tags and the changes (parameter name, value).
pub(super) type TaggedPreset = (
    &'static str,
    &'static [&'static str],
    &'static [(&'static str, f32)],
);

/// The presets, in the order of the categories: bass, lead, pad, keys, pluck, arp, FX, drums.
pub(super) const PRESETS: &[TaggedPreset] = &[
    ("Init", &["init"], &[]),
    // Basses.
    (
        "Sub bass",
        &["bass", "deep", "mono"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 level", 0.0),
            ("Sub level", 0.4),
            ("Filter 1 cutoff", 400.0),
            ("Filter 1 env", 0.0),
            ("Voice mode", 2.0),
            ("Amp release", 0.1),
            ("Volume", -3.0),
        ],
    ),
    (
        "Analog bass",
        &["bass", "warm", "mono"],
        &[
            ("Osc 2 octave", 2.0),
            ("Osc 2 fine", 5.0),
            ("Osc 2 level", 0.7),
            ("Filter 1 type", 7.0),
            ("Filter 1 cutoff", 250.0),
            ("Filter 1 resonance", 0.3),
            ("Filter 1 env", 3.0),
            ("Filter env decay", 0.25),
            ("Filter env sustain", 0.1),
            ("Amp decay", 0.5),
            ("Amp sustain", 0.8),
            ("Amp release", 0.08),
            ("Voice mode", 2.0),
            ("Glide", 2.0),
            ("Glide time", 0.06),
            ("Volume", 0.0),
        ],
    ),
    (
        "Acid line",
        &["bass", "acid", "mono", "resonant"],
        &[
            ("Osc 2 level", 0.0),
            ("Filter 1 type", 7.0),
            ("Filter 1 cutoff", 300.0),
            ("Filter 1 resonance", 0.85),
            ("Filter 1 drive", 0.4),
            ("Filter 1 env", 4.0),
            ("Filter env decay", 0.18),
            ("Filter env sustain", 0.0),
            ("Filter env velocity", 0.8),
            ("Amp sustain", 0.9),
            ("Amp release", 0.05),
            ("Voice mode", 2.0),
            ("Glide", 2.0),
            ("Glide time", 0.08),
            ("Drive", 1.0),
            ("Drive amount", 0.25),
            ("Volume", -3.0),
        ],
    ),
    (
        "Reese",
        &["bass", "dark", "wide", "unison"],
        &[
            ("Osc 2 level", 0.0),
            ("Unison voices", 3.0),
            ("Unison detune", 25.0),
            ("Unison spread", 0.6),
            ("Filter 1 cutoff", 600.0),
            ("Filter 1 env", 0.5),
            ("Amp sustain", 1.0),
            ("Amp release", 0.15),
            ("Voice mode", 2.0),
            ("Mod 4 source", 5.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.08),
            ("LFO 2 rate", 0.3),
            ("Volume", -8.0),
        ],
    ),
    (
        "Pluck bass",
        &["bass", "pluck", "short"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 1 shape", 0.3),
            ("Osc 2 level", 0.3),
            ("Sub level", 0.3),
            ("Filter 1 cutoff", 200.0),
            ("Filter 1 env", 4.0),
            ("Filter env decay", 0.15),
            ("Filter env sustain", 0.0),
            ("Amp decay", 0.3),
            ("Amp sustain", 0.0),
            ("Amp release", 0.1),
        ],
    ),
    (
        "FM bass",
        &["bass", "fm", "punchy"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 fine", 0.0),
            ("Osc 2 level", 0.8),
            ("FM", 0.5),
            ("Filter 1 cutoff", 2_000.0),
            ("Filter 1 env", 1.0),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 16.0),
            ("Mod 4 amount", 0.4),
            ("Mod env decay", 0.2),
            ("Amp decay", 0.4),
            ("Amp sustain", 0.6),
            ("Amp release", 0.1),
            ("Voice mode", 1.0),
        ],
    ),
    (
        "Wobble bass",
        &["bass", "wobble", "synced"],
        &[
            ("Osc 2 level", 0.6),
            ("Osc 2 octave", 2.0),
            ("Filter 1 type", 7.0),
            ("Filter 1 cutoff", 200.0),
            ("Filter 1 resonance", 0.6),
            ("Filter 1 env", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.35),
            ("LFO 1 shape", 0.0),
            ("LFO 1 sync", 6.0),
            ("Amp sustain", 1.0),
            ("Voice mode", 2.0),
            ("Volume", -2.0),
        ],
    ),
    (
        "Deep sine bass",
        &["bass", "sine", "clean"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 2.0),
            ("Osc 2 octave", 4.0),
            ("Osc 2 level", 0.15),
            ("Filter 1 cutoff", 3_000.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.003),
            ("Amp sustain", 0.9),
            ("Amp release", 0.12),
            ("Voice mode", 2.0),
        ],
    ),
    (
        "Growl bass",
        &["bass", "dirty", "formant"],
        &[
            ("Osc 2 level", 0.8),
            ("Osc 2 semi", 7.0),
            ("Filter 1 type", 8.0),
            ("Filter 1 cutoff", 200.0),
            ("Filter 1 resonance", 0.6),
            ("Filter 1 env", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.4),
            ("LFO 1 sync", 5.0),
            ("LFO 1 shape", 1.0),
            ("Amp sustain", 1.0),
            ("Drive", 1.0),
            ("Drive amount", 0.5),
            ("Voice mode", 2.0),
            ("Volume", -10.0),
        ],
    ),
    // Leads.
    (
        "Saw lead",
        &["lead", "bright", "mono"],
        &[
            ("Osc 2 fine", 10.0),
            ("Osc 2 level", 0.8),
            ("Filter 1 cutoff", 3_000.0),
            ("Filter 1 resonance", 0.25),
            ("Filter 1 env", 1.0),
            ("Amp sustain", 0.9),
            ("Voice mode", 2.0),
            ("Glide", 2.0),
            ("Glide time", 0.05),
            ("Delay", 1.0),
            ("Delay sync", 3.0),
            ("Delay mix", 0.2),
            ("Volume", -8.0),
        ],
    ),
    (
        "Square lead",
        &["lead", "hollow", "retro"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 2 wave", 1.0),
            ("Osc 2 octave", 4.0),
            ("Osc 2 level", 0.3),
            ("Filter 1 cutoff", 2_500.0),
            ("Filter 1 env", 0.5),
            ("Amp sustain", 0.9),
            ("Voice mode", 2.0),
            ("Volume", -8.0),
        ],
    ),
    (
        "Sync lead",
        &["lead", "sync", "aggressive"],
        &[
            ("Hard sync", 1.0),
            ("Osc 1 level", 0.0),
            ("Osc 2 level", 1.0),
            ("Osc 2 semi", 7.0),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 7.0),
            ("Mod 4 amount", 0.5),
            ("Mod env decay", 0.6),
            ("Filter 1 cutoff", 5_000.0),
            ("Filter 1 env", 0.0),
            ("Amp sustain", 0.9),
            ("Voice mode", 2.0),
            ("Volume", -3.0),
        ],
    ),
    (
        "Supersaw lead",
        &["lead", "trance", "wide", "unison"],
        &[
            ("Osc 2 level", 0.0),
            ("Unison voices", 6.0),
            ("Unison detune", 30.0),
            ("Unison spread", 0.8),
            ("Unison blend", 0.6),
            ("Filter 1 type", 0.0),
            ("Filter 1 cutoff", 6_000.0),
            ("Filter 1 env", 0.0),
            ("Amp sustain", 0.9),
            ("Amp release", 0.4),
            ("Reverb", 1.0),
            ("Reverb mix", 0.2),
            ("Volume", -10.0),
        ],
    ),
    (
        "Soft sine lead",
        &["lead", "soft", "vibrato"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 2.0),
            ("Osc 2 level", 0.2),
            ("Filter 1 cutoff", 4_000.0),
            ("Filter 1 env", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 3.0),
            ("Mod 4 amount", 0.1),
            ("LFO 1 rate", 5.5),
            ("LFO 1 delay", 0.3),
            ("LFO 1 fade", 0.5),
            ("Amp attack", 0.03),
            ("Amp sustain", 1.0),
            ("Voice mode", 2.0),
            ("Glide", 2.0),
            ("Delay", 1.0),
            ("Delay mix", 0.2),
        ],
    ),
    (
        "Screamer",
        &["lead", "dirty", "resonant"],
        &[
            ("Osc 2 semi", 12.0),
            ("Osc 2 level", 0.5),
            ("Filter 1 type", 7.0),
            ("Filter 1 cutoff", 1_500.0),
            ("Filter 1 resonance", 0.7),
            ("Filter 1 drive", 0.6),
            ("Filter 1 env", 1.5),
            ("Amp sustain", 1.0),
            ("Drive", 1.0),
            ("Drive amount", 0.6),
            ("Voice mode", 2.0),
            ("Volume", -8.0),
        ],
    ),
    (
        "Vocal lead",
        &["lead", "vocal", "formant", "table"],
        &[
            ("Osc 1 wave", 4.0),
            ("Osc 1 table", 2.0),
            ("Osc 2 level", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 1.0),
            ("Mod 4 amount", 0.5),
            ("LFO 1 rate", 0.4),
            ("Filter 1 cutoff", 6_000.0),
            ("Filter 1 env", 0.0),
            ("Amp sustain", 1.0),
            ("Voice mode", 2.0),
            ("Glide", 2.0),
            ("Volume", -4.0),
        ],
    ),
    (
        "Pulse lead",
        &["lead", "pwm"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 2 level", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 1.0),
            ("Mod 4 amount", 0.4),
            ("LFO 1 rate", 3.0),
            ("Filter 1 cutoff", 3_500.0),
            ("Filter 1 env", 0.5),
            ("Amp sustain", 0.9),
            ("Voice mode", 2.0),
            ("Chorus", 1.0),
            ("Volume", -8.0),
        ],
    ),
    (
        "MPE lead",
        &["lead", "mpe", "expressive"],
        &[
            ("Osc 2 fine", 6.0),
            ("Filter 1 cutoff", 500.0),
            ("Filter 1 env", 0.5),
            ("Mod 1 amount", 0.6),
            ("Mod 4 source", 11.0),
            ("Mod 4 target", 36.0),
            ("Mod 4 amount", 0.5),
            ("Amp level", 0.5),
            ("Amp sustain", 1.0),
            ("Amp release", 0.5),
            ("Reverb", 1.0),
            ("Reverb mix", 0.2),
        ],
    ),
    // Pads.
    (
        "Warm pad",
        &["pad", "warm", "slow"],
        &[
            ("Osc 2 fine", 12.0),
            ("Osc 2 level", 0.7),
            ("Filter 1 cutoff", 900.0),
            ("Filter 1 env", 1.0),
            ("Filter env attack", 1.0),
            ("Filter env decay", 2.0),
            ("Filter env sustain", 0.5),
            ("Amp attack", 0.8),
            ("Amp sustain", 0.9),
            ("Amp release", 1.5),
            ("Chorus", 1.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.3),
            ("Volume", -10.0),
        ],
    ),
    (
        "Strings",
        &["pad", "strings", "wide", "unison"],
        &[
            ("Osc 2 level", 0.0),
            ("Unison voices", 4.0),
            ("Unison detune", 18.0),
            ("Unison spread", 0.9),
            ("Filter 1 type", 0.0),
            ("Filter 1 cutoff", 2_500.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.4),
            ("Amp sustain", 1.0),
            ("Amp release", 1.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 3.0),
            ("Mod 4 amount", 0.03),
            ("LFO 1 rate", 5.0),
            ("LFO 1 delay", 0.5),
            ("LFO 1 fade", 1.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.3),
            ("Volume", -12.0),
        ],
    ),
    (
        "Glass pad",
        &["pad", "bright", "table"],
        &[
            ("Osc 1 wave", 4.0),
            ("Osc 1 table", 1.0),
            ("Osc 1 shape", 0.6),
            ("Osc 2 wave", 3.0),
            ("Osc 2 octave", 4.0),
            ("Osc 2 level", 0.3),
            ("Filter 1 type", 0.0),
            ("Filter 1 cutoff", 8_000.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.5),
            ("Amp sustain", 1.0),
            ("Amp release", 2.0),
            ("Mod 4 source", 5.0),
            ("Mod 4 target", 1.0),
            ("Mod 4 amount", 0.3),
            ("LFO 2 rate", 0.2),
            ("Reverb", 1.0),
            ("Reverb size", 0.9),
            ("Reverb mix", 0.4),
            ("Volume", -8.0),
        ],
    ),
    (
        "Dark drone",
        &["pad", "dark", "drone"],
        &[
            ("Osc 2 semi", 7.0),
            ("Osc 2 level", 0.6),
            ("Osc 3 level", 0.5),
            ("Noise level", 0.05),
            ("Noise type", 1.0),
            ("Filter 1 cutoff", 300.0),
            ("Filter 1 resonance", 0.5),
            ("Filter 1 env", 0.0),
            ("Mod 4 source", 5.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.15),
            ("LFO 2 rate", 0.07),
            ("LFO 2 mode", 2.0),
            ("Amp attack", 2.0),
            ("Amp sustain", 1.0),
            ("Amp release", 3.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.4),
            ("Volume", -6.0),
        ],
    ),
    (
        "Vowel pad",
        &["pad", "vocal", "formant"],
        &[
            ("Osc 2 fine", 9.0),
            ("Filter 1 type", 8.0),
            ("Filter 1 cutoff", 100.0),
            ("Filter 1 resonance", 0.4),
            ("Filter 1 env", 0.0),
            ("Mod 4 source", 5.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.35),
            ("LFO 2 rate", 0.15),
            ("Amp attack", 0.6),
            ("Amp sustain", 1.0),
            ("Amp release", 1.5),
            ("Chorus", 1.0),
            ("Reverb", 1.0),
            ("Volume", -2.0),
        ],
    ),
    (
        "Sweep pad",
        &["pad", "sweep", "slow"],
        &[
            ("Osc 2 fine", 14.0),
            ("Osc 2 level", 0.8),
            ("Filter 1 resonance", 0.4),
            ("Filter 1 cutoff", 300.0),
            ("Filter 1 env", 4.0),
            ("Filter env attack", 3.0),
            ("Filter env decay", 3.0),
            ("Filter env sustain", 0.3),
            ("Filter env release", 2.0),
            ("Amp attack", 1.0),
            ("Amp sustain", 1.0),
            ("Amp release", 2.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.3),
            ("Volume", -10.0),
        ],
    ),
    (
        "Choir",
        &["pad", "vocal", "table", "wide"],
        &[
            ("Osc 1 wave", 4.0),
            ("Osc 1 table", 2.0),
            ("Osc 1 shape", 0.1),
            ("Osc 2 level", 0.0),
            ("Unison voices", 3.0),
            ("Unison detune", 15.0),
            ("Unison spread", 0.8),
            ("Filter 1 type", 0.0),
            ("Filter 1 cutoff", 5_000.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.5),
            ("Amp sustain", 1.0),
            ("Amp release", 1.2),
            ("Chorus", 1.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.35),
            ("Volume", -4.0),
        ],
    ),
    (
        "Evolving pad",
        &["pad", "evolving", "table", "macro"],
        &[
            ("Osc 1 wave", 4.0),
            ("Osc 1 table", 1.0),
            ("Osc 2 wave", 4.0),
            ("Osc 2 table", 0.0),
            ("Osc 2 shape", 0.5),
            ("Osc 2 level", 0.6),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 1.0),
            ("Mod 4 amount", 0.5),
            ("Mod 5 source", 5.0),
            ("Mod 5 target", 6.0),
            ("Mod 5 amount", 0.4),
            ("Mod 6 source", 14.0),
            ("Mod 6 target", 23.0),
            ("Mod 6 amount", 0.4),
            ("LFO 1 rate", 0.11),
            ("LFO 1 mode", 2.0),
            ("LFO 2 rate", 0.07),
            ("LFO 2 mode", 2.0),
            ("Filter 1 cutoff", 1_200.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 1.5),
            ("Amp sustain", 1.0),
            ("Amp release", 2.5),
            ("Reverb", 1.0),
            ("Reverb mix", 0.35),
            ("Volume", -4.0),
        ],
    ),
    (
        "Air pad",
        &["pad", "noise", "airy"],
        &[
            ("Osc 1 wave", 2.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 octave", 4.0),
            ("Osc 2 level", 0.4),
            ("Noise level", 0.15),
            ("Filter 1 type", 4.0),
            ("Filter 1 cutoff", 2_000.0),
            ("Filter 1 key track", 1.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 1.2),
            ("Amp sustain", 1.0),
            ("Amp release", 2.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.5),
            ("Volume", 0.0),
        ],
    ),
    // Keys.
    (
        "Electric piano",
        &["keys", "fm", "soft"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 octave", 5.0),
            ("Osc 2 fine", 0.0),
            ("Osc 2 level", 0.0),
            ("FM", 0.25),
            ("Mod 4 source", 6.0),
            ("Mod 4 target", 16.0),
            ("Mod 4 amount", 0.2),
            ("Filter 1 cutoff", 6_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 1.5),
            ("Amp sustain", 0.3),
            ("Amp release", 0.4),
            ("Amp velocity", 1.0),
            ("Chorus", 1.0),
            ("Chorus mix", 0.3),
            ("Volume", -3.0),
        ],
    ),
    (
        "Organ",
        &["keys", "organ", "table"],
        &[
            ("Osc 1 wave", 4.0),
            ("Osc 1 table", 4.0),
            ("Osc 1 shape", 0.6),
            ("Osc 2 level", 0.0),
            ("Filter 1 type", 0.0),
            ("Filter 1 cutoff", 10_000.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.004),
            ("Amp sustain", 1.0),
            ("Amp release", 0.05),
            ("Amp velocity", 0.0),
            ("Chorus", 1.0),
            ("Chorus rate", 6.0),
            ("Chorus depth", 0.3),
            ("Volume", -10.0),
        ],
    ),
    (
        "Clav",
        &["keys", "funky", "short"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 1 shape", 0.8),
            ("Osc 2 level", 0.0),
            ("Filter 1 type", 4.0),
            ("Filter 1 cutoff", 1_500.0),
            ("Filter 1 resonance", 0.3),
            ("Filter 1 env", 1.5),
            ("Filter env decay", 0.2),
            ("Filter env sustain", 0.2),
            ("Amp decay", 0.6),
            ("Amp sustain", 0.2),
            ("Amp release", 0.08),
            ("Amp velocity", 1.0),
        ],
    ),
    (
        "Bell keys",
        &["keys", "bell", "fm"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 octave", 5.0),
            ("Osc 2 semi", 7.0),
            ("Osc 2 level", 0.0),
            ("FM", 0.6),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 16.0),
            ("Mod 4 amount", 0.3),
            ("Mod env decay", 1.0),
            ("Filter 1 cutoff", 8_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 2.5),
            ("Amp sustain", 0.0),
            ("Amp release", 1.5),
            ("Reverb", 1.0),
            ("Reverb mix", 0.25),
            ("Volume", -4.0),
        ],
    ),
    (
        "Soft keys",
        &["keys", "soft", "warm"],
        &[
            ("Osc 1 wave", 2.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 octave", 4.0),
            ("Osc 2 level", 0.3),
            ("Filter 1 cutoff", 1_500.0),
            ("Filter 1 env", 1.0),
            ("Filter env velocity", 1.0),
            ("Amp decay", 1.2),
            ("Amp sustain", 0.4),
            ("Amp release", 0.5),
            ("Amp velocity", 1.0),
            ("Volume", -3.0),
        ],
    ),
    (
        "Mallet",
        &["keys", "mallet", "short"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 2.0),
            ("Osc 2 octave", 5.0),
            ("Osc 2 level", 0.3),
            ("Noise level", 0.2),
            ("Filter 1 cutoff", 3_000.0),
            ("Filter 1 env", 2.0),
            ("Filter env decay", 0.05),
            ("Filter env sustain", 0.0),
            ("Amp decay", 0.5),
            ("Amp sustain", 0.0),
            ("Amp release", 0.4),
            ("Reverb", 1.0),
            ("Reverb mix", 0.2),
            ("Volume", -3.0),
        ],
    ),
    (
        "Chord stab",
        &["keys", "stab", "house"],
        &[
            ("Osc 2 fine", 10.0),
            ("Osc 2 level", 0.8),
            ("Filter 1 cutoff", 700.0),
            ("Filter 1 env", 3.0),
            ("Filter env decay", 0.2),
            ("Filter env sustain", 0.0),
            ("Amp decay", 0.3),
            ("Amp sustain", 0.0),
            ("Amp release", 0.2),
            ("Delay", 1.0),
            ("Delay sync", 3.0),
            ("Delay mix", 0.25),
            ("Reverb", 1.0),
            ("Reverb mix", 0.2),
            ("Volume", -6.0),
        ],
    ),
    // Plucks.
    (
        "Pluck",
        &["pluck", "short"],
        &[
            ("Filter 1 cutoff", 400.0),
            ("Filter 1 env", 4.0),
            ("Filter env decay", 0.15),
            ("Filter env sustain", 0.0),
            ("Amp decay", 0.25),
            ("Amp sustain", 0.0),
            ("Amp release", 0.2),
        ],
    ),
    (
        "Bright pluck",
        &["pluck", "bright", "wide"],
        &[
            ("Osc 2 level", 0.0),
            ("Unison voices", 2.0),
            ("Unison detune", 15.0),
            ("Unison spread", 0.7),
            ("Filter 1 cutoff", 800.0),
            ("Filter 1 env", 4.0),
            ("Filter env decay", 0.25),
            ("Filter env sustain", 0.0),
            ("Amp decay", 0.4),
            ("Amp sustain", 0.0),
            ("Amp release", 0.3),
            ("Delay", 1.0),
            ("Delay mix", 0.2),
            ("Volume", -8.0),
        ],
    ),
    (
        "Harp",
        &["pluck", "soft", "acoustic"],
        &[
            ("Osc 1 wave", 2.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 octave", 4.0),
            ("Osc 2 level", 0.2),
            ("Filter 1 cutoff", 1_200.0),
            ("Filter 1 key track", 1.0),
            ("Filter 1 env", 2.0),
            ("Filter env decay", 0.4),
            ("Filter env sustain", 0.0),
            ("Amp decay", 1.5),
            ("Amp sustain", 0.0),
            ("Amp release", 1.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.25),
            ("Volume", -3.0),
        ],
    ),
    (
        "Kalimba",
        &["pluck", "bell", "short"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 octave", 5.0),
            ("Osc 2 semi", 4.0),
            ("Osc 2 level", 0.0),
            ("FM", 0.3),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 16.0),
            ("Mod 4 amount", 0.3),
            ("Mod env decay", 0.08),
            ("Filter 1 cutoff", 5_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 0.6),
            ("Amp sustain", 0.0),
            ("Amp release", 0.5),
            ("Volume", -3.0),
        ],
    ),
    (
        "Synth guitar",
        &["pluck", "guitar", "dirty"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 1 shape", 0.5),
            ("Osc 2 level", 0.6),
            ("Filter 1 cutoff", 1_200.0),
            ("Filter 1 env", 2.0),
            ("Filter env decay", 0.6),
            ("Filter env sustain", 0.2),
            ("Amp decay", 1.0),
            ("Amp sustain", 0.3),
            ("Amp release", 0.2),
            ("Drive", 1.0),
            ("Drive amount", 0.5),
            ("Volume", -12.0),
        ],
    ),
    (
        "Velocity pluck",
        &["pluck", "expressive"],
        &[
            ("Osc 1 wave", 1.0),
            ("Filter 1 cutoff", 300.0),
            ("Filter 1 env", 5.0),
            ("Filter env decay", 0.2),
            ("Filter env sustain", 0.0),
            ("Filter env velocity", 1.0),
            ("Amp decay", 0.4),
            ("Amp sustain", 0.0),
            ("Amp velocity", 1.0),
        ],
    ),
    // Arpeggios.
    (
        "Arp saw",
        &["arp", "short", "bright"],
        &[
            ("Osc 2 fine", 7.0),
            ("Filter 1 cutoff", 1_500.0),
            ("Filter 1 env", 2.0),
            ("Filter env decay", 0.1),
            ("Filter env sustain", 0.0),
            ("Amp decay", 0.15),
            ("Amp sustain", 0.0),
            ("Amp release", 0.1),
            ("Delay", 1.0),
            ("Delay sync", 3.0),
            ("Delay mix", 0.3),
            ("Volume", -8.0),
        ],
    ),
    (
        "Arp blip",
        &["arp", "blip", "retro"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 2 level", 0.0),
            ("Filter 1 cutoff", 4_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 0.08),
            ("Amp sustain", 0.0),
            ("Amp release", 0.05),
            ("Delay", 1.0),
            ("Delay sync", 2.0),
            ("Delay mix", 0.3),
            ("Volume", -10.0),
        ],
    ),
    (
        "Arp glass",
        &["arp", "bell", "table"],
        &[
            ("Osc 1 wave", 4.0),
            ("Osc 1 table", 1.0),
            ("Osc 1 shape", 0.8),
            ("Osc 2 level", 0.0),
            ("Filter 1 type", 0.0),
            ("Filter 1 cutoff", 7_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 0.3),
            ("Amp sustain", 0.0),
            ("Amp release", 0.3),
            ("Reverb", 1.0),
            ("Reverb mix", 0.3),
            ("Volume", -4.0),
        ],
    ),
    (
        "Arp acid",
        &["arp", "acid", "resonant"],
        &[
            ("Osc 2 level", 0.0),
            ("Filter 1 type", 7.0),
            ("Filter 1 cutoff", 500.0),
            ("Filter 1 resonance", 0.8),
            ("Filter 1 env", 3.0),
            ("Filter env decay", 0.12),
            ("Filter env sustain", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.2),
            ("LFO 1 sync", 3.0),
            ("Amp decay", 0.2),
            ("Amp sustain", 0.0),
            ("Volume", -4.0),
        ],
    ),
    (
        "Arp random",
        &["arp", "random", "sample and hold"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 2 level", 0.3),
            ("Filter 1 cutoff", 1_000.0),
            ("Filter 1 resonance", 0.5),
            ("Filter 1 env", 0.0),
            ("Mod 4 source", 13.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.25),
            ("Amp decay", 0.2),
            ("Amp sustain", 0.0),
            ("Delay", 1.0),
            ("Delay mix", 0.25),
            ("Volume", -6.0),
        ],
    ),
    (
        "Arp pulse",
        &["arp", "pwm", "short"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 1 shape", 0.5),
            ("Osc 2 wave", 1.0),
            ("Osc 2 octave", 4.0),
            ("Osc 2 level", 0.3),
            ("Filter 1 cutoff", 2_000.0),
            ("Filter 1 env", 1.5),
            ("Filter env decay", 0.1),
            ("Filter env sustain", 0.0),
            ("Amp decay", 0.12),
            ("Amp sustain", 0.0),
            ("Volume", -8.0),
        ],
    ),
    // Effects.
    (
        "Riser",
        &["fx", "riser", "noise"],
        &[
            ("Osc 1 level", 0.3),
            ("Osc 2 level", 0.0),
            ("Noise level", 0.6),
            ("Filter 1 type", 4.0),
            ("Filter 1 cutoff", 200.0),
            ("Filter 1 resonance", 0.5),
            ("Filter 1 env", 6.0),
            ("Filter env attack", 4.0),
            ("Filter env sustain", 1.0),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.25),
            ("Mod env attack", 4.0),
            ("Mod env sustain", 1.0),
            ("Amp attack", 2.0),
            ("Amp sustain", 1.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.3),
            ("Volume", -6.0),
        ],
    ),
    (
        "Laser",
        &["fx", "zap", "short"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 level", 0.0),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.5),
            ("Mod env attack", 0.001),
            ("Mod env decay", 0.15),
            ("Filter 1 cutoff", 8_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 0.25),
            ("Amp sustain", 0.0),
            ("Volume", -4.0),
        ],
    ),
    (
        "Wind",
        &["fx", "noise", "ambient"],
        &[
            ("Osc 1 level", 0.0),
            ("Osc 2 level", 0.0),
            ("Noise level", 0.8),
            ("Noise type", 1.0),
            ("Filter 1 type", 5.0),
            ("Filter 1 cutoff", 800.0),
            ("Filter 1 resonance", 0.6),
            ("Filter 1 env", 0.0),
            ("Mod 4 source", 5.0),
            ("Mod 4 target", 23.0),
            ("Mod 4 amount", 0.25),
            ("LFO 2 shape", 6.0),
            ("LFO 2 rate", 0.3),
            ("Amp attack", 1.0),
            ("Amp sustain", 1.0),
            ("Amp release", 2.0),
            ("Reverb", 1.0),
            ("Reverb mix", 0.4),
            ("Volume", 0.0),
        ],
    ),
    (
        "Metallic hit",
        &["fx", "ring", "metal"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 3.0),
            ("Osc 2 semi", 6.0),
            ("Osc 2 fine", 37.0),
            ("Osc 1 level", 0.2),
            ("Osc 2 level", 0.0),
            ("Ring mod", 1.0),
            ("Filter 1 cutoff", 6_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 0.8),
            ("Amp sustain", 0.0),
            ("Amp release", 0.6),
            ("Reverb", 1.0),
            ("Reverb mix", 0.3),
            ("Volume", -6.0),
        ],
    ),
    (
        "Sci-fi bubbles",
        &["fx", "random", "bubbles"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 level", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.2),
            ("LFO 1 shape", 5.0),
            ("LFO 1 rate", 8.0),
            ("Filter 1 type", 4.0),
            ("Filter 1 cutoff", 1_500.0),
            ("Filter 1 resonance", 0.6),
            ("Filter 1 key track", 1.0),
            ("Filter 1 env", 0.0),
            ("Amp sustain", 1.0),
            ("Delay", 1.0),
            ("Delay mix", 0.3),
            ("Volume", -2.0),
        ],
    ),
    (
        "Siren",
        &["fx", "siren", "lfo"],
        &[
            ("Osc 1 wave", 2.0),
            ("Osc 2 level", 0.0),
            ("Mod 4 source", 4.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.15),
            ("LFO 1 shape", 1.0),
            ("LFO 1 rate", 0.8),
            ("Filter 1 cutoff", 6_000.0),
            ("Filter 1 env", 0.0),
            ("Amp sustain", 1.0),
            ("Volume", -6.0),
        ],
    ),
    (
        "Downer",
        &["fx", "drop", "pitch"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 2.0),
            ("Osc 2 level", 0.5),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.5),
            ("Mod env attack", 0.001),
            ("Mod env decay", 1.5),
            ("Filter 1 cutoff", 3_000.0),
            ("Filter 1 env", 0.0),
            ("Amp decay", 1.5),
            ("Amp sustain", 0.0),
            ("Amp release", 0.3),
            ("Volume", -3.0),
        ],
    ),
    // Drums.
    (
        "Kick",
        &["drums", "kick"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 level", 0.0),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.6),
            ("Mod env attack", 0.001),
            ("Mod env decay", 0.04),
            ("Filter 1 cutoff", 5_000.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.001),
            ("Amp decay", 0.35),
            ("Amp sustain", 0.0),
            ("Amp release", 0.1),
            ("Amp velocity", 0.5),
            ("Polyphony", 0.0),
            ("Volume", 0.0),
        ],
    ),
    (
        "Snare",
        &["drums", "snare", "noise"],
        &[
            ("Osc 1 wave", 2.0),
            ("Osc 2 level", 0.0),
            ("Osc 1 level", 0.5),
            ("Noise level", 0.8),
            ("Filter 1 type", 2.0),
            ("Filter 1 cutoff", 300.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.001),
            ("Amp decay", 0.18),
            ("Amp sustain", 0.0),
            ("Amp release", 0.1),
            ("Volume", -3.0),
        ],
    ),
    (
        "Hi-hat",
        &["drums", "hat", "noise"],
        &[
            ("Osc 1 level", 0.0),
            ("Osc 2 level", 0.0),
            ("Noise level", 1.0),
            ("Filter 1 type", 3.0),
            ("Filter 1 cutoff", 7_000.0),
            ("Filter 1 key track", 0.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.001),
            ("Amp decay", 0.05),
            ("Amp sustain", 0.0),
            ("Amp release", 0.04),
            ("Volume", 0.0),
        ],
    ),
    (
        "Tom",
        &["drums", "tom"],
        &[
            ("Osc 1 wave", 3.0),
            ("Osc 2 wave", 2.0),
            ("Osc 2 level", 0.3),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.2),
            ("Mod env attack", 0.001),
            ("Mod env decay", 0.15),
            ("Filter 1 cutoff", 3_000.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.001),
            ("Amp decay", 0.4),
            ("Amp sustain", 0.0),
            ("Amp release", 0.2),
            ("Volume", -2.0),
        ],
    ),
    (
        "Clap",
        &["drums", "clap", "noise"],
        &[
            ("Osc 1 level", 0.0),
            ("Osc 2 level", 0.0),
            ("Noise level", 1.0),
            ("Filter 1 type", 4.0),
            ("Filter 1 cutoff", 1_200.0),
            ("Filter 1 resonance", 0.3),
            ("Filter 1 key track", 0.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.001),
            ("Amp decay", 0.2),
            ("Amp sustain", 0.0),
            ("Amp release", 0.1),
            ("Reverb", 1.0),
            ("Reverb size", 0.3),
            ("Reverb mix", 0.3),
            ("Volume", 3.0),
        ],
    ),
    (
        "Zap perc",
        &["drums", "perc", "zap"],
        &[
            ("Osc 1 wave", 1.0),
            ("Osc 2 level", 0.0),
            ("Mod 4 source", 3.0),
            ("Mod 4 target", 47.0),
            ("Mod 4 amount", 0.4),
            ("Mod env attack", 0.001),
            ("Mod env decay", 0.03),
            ("Filter 1 cutoff", 4_000.0),
            ("Filter 1 env", 0.0),
            ("Amp attack", 0.001),
            ("Amp decay", 0.12),
            ("Amp sustain", 0.0),
            ("Volume", -6.0),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use sounder_dsp::analysis::peak;
    use sounder_dsp::{Instrument, Synth2};
    use sounder_engine::{InstrumentKind, instrument_params};

    use super::*;

    const RATE: f32 = 48_000.0;

    /// Render a chord (0.8 s held, 0.4 s release), then a low and a high note
    /// (0.5 s held, 0.3 s release each).
    fn render(values: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut synth = Synth2::new(RATE, values);
        let mut out = (Vec::new(), Vec::new());
        for (notes, hold, release) in [
            (&[48, 55, 64][..], 0.8, 0.4),
            (&[33], 0.5, 0.3),
            (&[84], 0.5, 0.3),
        ] {
            for note in notes {
                synth.note_on(*note, 100);
            }
            let hold = (hold * RATE) as usize;
            for frame in 0..hold + (release * RATE) as usize {
                if frame == hold {
                    for note in notes {
                        synth.note_off(*note);
                    }
                }
                let (l, r) = synth.next_frame();
                out.0.push(l);
                out.1.push(r);
            }
        }
        out
    }

    #[test]
    fn presets_play_clean() {
        let params = instrument_params(InstrumentKind::Synth2);
        for (name, _, changes) in PRESETS {
            let values = super::super::values(params, changes);
            let (left, right) = render(&values);
            for side in [&left, &right] {
                assert!(side.iter().all(|s| s.is_finite()), "{name}: not finite");
                let p = peak(side);
                assert!(p < 1.0, "{name}: clips at {p}");
                assert!(p > 0.03, "{name}: too quiet at {p}");
                let mean = side.iter().sum::<f32>() / side.len() as f32;
                assert!(mean.abs() < 0.01, "{name}: DC {mean}");
            }
        }
    }

    /// Render each preset with the mod wheel, pressure, slide, bend and a
    /// playing transport, so the matrix sources and the synced LFOs run.
    fn render_with_expression(values: &[f32]) -> Vec<f32> {
        use sounder_core::midi::ControlKind;
        use sounder_dsp::{Device, TransportInfo};
        let mut synth = Synth2::new(RATE, values);
        synth.set_transport(&TransportInfo {
            playing: true,
            tempo: 128.0,
            beats_per_frame: 128.0 / 60.0 / f64::from(RATE),
            ..TransportInfo::default()
        });
        synth.control(ControlKind::Cc(1), 70);
        synth.control(ControlKind::ChannelPressure, 50);
        let mut out = Vec::new();
        for (notes, hold, release) in [
            (&[48, 55, 64][..], 0.6, 0.3),
            (&[33], 0.4, 0.2),
            (&[84], 0.4, 0.2),
        ] {
            for note in notes {
                synth.note_on(*note, 100);
                synth.control(ControlKind::PolyPressure(*note), 90);
                synth.control(ControlKind::NoteSlide(*note), 30);
                synth.control(ControlKind::NoteBend(*note), 8_600);
            }
            let hold = (hold * RATE) as usize;
            for frame in 0..hold + (release * RATE) as usize {
                if frame == hold {
                    for note in notes {
                        synth.note_off(*note);
                    }
                }
                let (l, r) = synth.next_frame();
                out.push(l);
                out.push(r);
            }
        }
        out
    }

    /// The null test of the presets against reference renders of an older build.
    ///
    /// Set `SOUNDER_PRESET_REF` to a folder. A preset with no file there gets
    /// its render written. A preset with a file gets compared: the peak of the
    /// difference must stay under -80 dBFS.
    #[test]
    #[ignore = "needs the reference folder in SOUNDER_PRESET_REF"]
    fn presets_null_against_reference() {
        let Ok(folder) = std::env::var("SOUNDER_PRESET_REF") else {
            return;
        };
        let folder = std::path::PathBuf::from(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let params = instrument_params(InstrumentKind::Synth2);
        let mut worst = f32::NEG_INFINITY;
        for (name, _, changes) in PRESETS {
            let values = super::super::values(params, changes);
            let render = render_with_expression(&values);
            let path = folder.join(format!("{}.f32", name.replace(' ', "_")));
            let Ok(bytes) = std::fs::read(&path) else {
                let bytes: Vec<u8> = render.iter().flat_map(|s| s.to_le_bytes()).collect();
                std::fs::write(&path, bytes).unwrap();
                continue;
            };
            let reference: Vec<f32> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            assert_eq!(reference.len(), render.len(), "{name}");
            let diff = reference
                .iter()
                .zip(&render)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0_f32, f32::max);
            let db = 20.0 * diff.max(1e-12).log10();
            println!("{name}: difference peak {db:.1} dBFS");
            worst = worst.max(db);
            assert!(db < -80.0, "{name}: difference peak {db:.1} dBFS");
        }
        println!("worst difference peak {worst:.1} dBFS");
    }

    #[test]
    fn categories_have_presets_with_tags() {
        assert!(PRESETS.len() >= 60, "{}", PRESETS.len());
        for category in ["bass", "lead", "pad", "keys", "pluck", "arp", "fx", "drums"] {
            let count = PRESETS
                .iter()
                .filter(|(_, tags, _)| tags.first() == Some(&category))
                .count();
            assert!(count >= 5, "{category}: {count}");
        }
        let mut names: Vec<&str> = PRESETS.iter().map(|(name, _, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PRESETS.len());
    }
}
