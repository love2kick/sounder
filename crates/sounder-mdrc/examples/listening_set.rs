//! Write the listening set of the chip: short WAV files at 48 kHz.
//!
//! `cargo run --release -p sounder-mdrc --example listening_set -- <folder>`
//!
//! The chip has no filter yet. A high-pass at 5 Hz takes away the constant part of the waves, as
//! the output stage will do.

use std::path::Path;

use hound::{SampleFormat, WavSpec, WavWriter};
use sounder_mdrc::{ChipBank, Clock, Version, VoiceRegisters, Waves};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const RATE: u32 = 48_000;

/// The level for one voice alone.
const SOLO: f32 = 1.2;

/// The level for three voices together.
const FULL: f32 = 0.55;

/// A short own melody: MIDI notes, one for each step.
const MELODY: [f64; 8] = [57.0, 64.0, 62.0, 65.0, 69.0, 67.0, 60.0, 64.0];

/// A chip that plays into a list of samples.
struct Player {
    bank: ChipBank,
    voices: [VoiceRegisters; 3],
    samples: Vec<f32>,
}

impl Player {
    fn new(version: Version) -> Self {
        Self {
            bank: ChipBank::new(1, version, f64::from(RATE)),
            voices: [VoiceRegisters::default(); 3],
            samples: Vec::new(),
        }
    }

    /// Set the registers of a voice.
    fn set(&mut self, voice: usize, registers: VoiceRegisters) {
        self.voices[voice] = registers;
        if let Some(chip) = self.bank.chip_mut(0) {
            chip.set_voice(voice, registers);
        }
    }

    /// Start a note: the gate closes for no time, and the noise starts again.
    fn note(&mut self, voice: usize, registers: VoiceRegisters) {
        let closed = VoiceRegisters {
            gate: false,
            test: true,
            ..registers
        };
        self.set(voice, closed);
        self.set(
            voice,
            VoiceRegisters {
                gate: true,
                ..registers
            },
        );
    }

    /// Close the gate of a voice.
    fn release(&mut self, voice: usize) {
        let closed = VoiceRegisters {
            gate: false,
            ..self.voices[voice]
        };
        self.set(voice, closed);
    }

    /// Play for a time.
    fn wait(&mut self, seconds: f64) {
        let frames = (seconds * f64::from(RATE)).round() as usize;
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
        self.bank.render(&mut left, &mut right);
        self.samples.append(&mut left);
    }

    /// Play a note for a time, with its release in the last part.
    fn play(&mut self, voice: usize, registers: VoiceRegisters, seconds: f64) {
        self.note(voice, registers);
        self.wait(seconds * 0.7);
        self.release(voice);
        self.wait(seconds * 0.3);
    }
}

/// Give the frequency register of a MIDI note.
fn key(note: f64) -> u16 {
    Clock::Pal.register(440.0 * 2.0_f64.powf((note - 69.0) / 12.0))
}

/// Give a voice with a usual envelope: 8 ms, 750 ms, 11, 114 ms.
fn voice(waves: Waves, note: f64) -> VoiceRegisters {
    VoiceRegisters {
        frequency: key(note),
        pulse_width: 2_048,
        waves,
        attack: 1,
        decay: 9,
        sustain: 11,
        release: 3,
        ..VoiceRegisters::default()
    }
}

/// Triangle, saw and pulse, each with the melody.
fn plain_waves(version: Version) -> Player {
    let mut player = Player::new(version);
    for waves in [Waves::TRIANGLE, Waves::SAW, Waves::PULSE] {
        for note in MELODY {
            player.play(0, voice(waves, note), 0.27);
        }
        player.wait(0.2);
    }
    player
}

/// The pulse width from a needle to a constant line and back.
fn pulse_width_sweep() -> Player {
    const STEPS: u16 = 800;
    let mut player = Player::new(Version::Mos6581);
    let mut held = voice(Waves::PULSE, 45.0);
    held.gate = true;
    for step in 0..STEPS {
        let place = f64::from(step) / f64::from(STEPS) * std::f64::consts::TAU;
        held.pulse_width = (2_048.0 - 1_950.0 * place.cos()) as u16;
        player.set(0, held);
        player.wait(0.0075);
    }
    player.release(0);
    player.wait(0.2);
    player
}

/// Noise at eight pitches. `divider` 2 sounds as a step on phase bit 20 would sound.
fn noise_pitches(divider: u16) -> Player {
    let mut player = Player::new(Version::Mos6581);
    for note in [36.0, 48.0, 60.0, 72.0, 84.0, 92.0, 100.0, 106.0] {
        let mut noise = voice(Waves::NOISE, note);
        noise.frequency /= divider;
        player.play(0, noise, 0.6);
    }
    player
}

/// The four combined waves, each with three notes.
fn combined_waves(version: Version) -> Player {
    let mut player = Player::new(version);
    let (triangle, saw, pulse) = (Waves::TRIANGLE, Waves::SAW, Waves::PULSE);
    for waves in [
        triangle | saw,
        triangle | pulse,
        saw | pulse,
        triangle | saw | pulse,
    ] {
        for note in [45.0, 57.0, 64.0] {
            player.play(0, voice(waves, note), 0.5);
        }
        player.wait(0.3);
    }
    player
}

/// Ring modulation: voice 3 is silent and gives the second pitch.
fn ring() -> Player {
    let mut player = Player::new(Version::Mos6581);
    for (note, source) in [(57.0, 64.2), (60.0, 70.4), (64.0, 45.3), (52.0, 81.5)] {
        let mut bell = voice(Waves::TRIANGLE, note);
        bell.ring = true;
        bell.decay = 10;
        bell.sustain = 0;
        bell.release = 9;
        player.set(2, voice(Waves::OFF, source));
        player.play(0, bell, 1.3);
    }
    player
}

/// Hard sync: the pitch of the voice moves up, the pitch of its source stays.
fn sync() -> Player {
    const STEPS: u16 = 150;
    let mut player = Player::new(Version::Mos6581);
    for waves in [Waves::SAW, Waves::PULSE] {
        player.set(2, voice(Waves::OFF, 45.0));
        let mut synced = voice(waves, 45.0);
        synced.sync = true;
        player.note(0, synced);
        for step in 0..STEPS {
            synced.gate = true;
            synced.frequency = key(45.0 + 30.0 * f64::from(step) / f64::from(STEPS));
            player.set(0, synced);
            player.wait(0.015);
        }
        player.release(0);
        player.wait(0.3);
    }
    player
}

/// Four envelopes, then ten fast notes with a slow release: without and with the fault.
fn envelopes() -> Player {
    let mut player = Player::new(Version::Mos6581);
    for (attack, decay, sustain, release) in
        [(0, 6, 0, 6), (0, 9, 8, 9), (8, 8, 15, 8), (4, 4, 4, 9)]
    {
        let shaped = VoiceRegisters {
            attack,
            decay,
            sustain,
            release,
            ..voice(Waves::SAW, 57.0)
        };
        player.play(0, shaped, 0.8);
    }
    for fault in [false, true] {
        if let Some(chip) = player.bank.chip_mut(0) {
            chip.set_envelope_fault(fault);
        }
        player.wait(0.2);
        for step in 0..10 {
            let fast = VoiceRegisters {
                attack: 0,
                decay: 5,
                sustain: 0,
                release: 13,
                ..voice(Waves::PULSE, 69.0)
            };
            player.play(0, fast, 0.11 + 0.003 * f64::from(step % 3));
        }
    }
    player
}

/// An own phrase with bass, chords as fast arpeggios, a lead, and drums between the bass notes.
fn phrase(version: Version) -> Player {
    /// The bass note and the three notes of the chord for each bar.
    const BARS: [(f64, [f64; 3]); 4] = [
        (38.0, [62.0, 65.0, 69.0]),
        (34.0, [62.0, 65.0, 70.0]),
        (41.0, [60.0, 65.0, 69.0]),
        (36.0, [60.0, 64.0, 70.0]),
    ];
    /// The lead in eighths, 0 is a rest.
    const LEAD: [f64; 32] = [
        74.0, 0.0, 77.0, 76.0, 0.0, 69.0, 72.0, 0.0, 70.0, 0.0, 74.0, 72.0, 70.0, 0.0, 65.0, 67.0,
        69.0, 0.0, 72.0, 0.0, 77.0, 76.0, 72.0, 0.0, 70.0, 72.0, 70.0, 67.0, 64.0, 0.0, 61.0, 64.0,
    ];
    /// The frames of 20 ms in an eighth.
    const FRAMES: usize = 11;
    let mut player = Player::new(version);
    for (step, lead) in LEAD.into_iter().enumerate() {
        let (bass, chord) = BARS[step / 8];
        let drum = step % 4 == 2;
        let mut low = voice(Waves::PULSE, bass + if step % 2 == 1 { 12.0 } else { 0.0 });
        low.decay = 7;
        low.sustain = 6;
        player.note(0, low);
        if lead > 0.0 {
            player.note(2, voice(Waves::TRIANGLE | Waves::PULSE, lead));
        } else {
            player.release(2);
        }
        if step % 8 == 0 {
            let mut arpeggio = voice(Waves::PULSE, chord[0]);
            arpeggio.sustain = 6;
            player.note(1, arpeggio);
        }
        for frame in 0..FRAMES {
            let mut arpeggio = player.voices[1];
            arpeggio.frequency = key(chord[frame % 3]);
            arpeggio.pulse_width = 700 + ((step * FRAMES + frame) * 8) as u16;
            player.set(1, arpeggio);
            let mut bass = player.voices[0];
            // The drum: three frames of noise at the start of the bass note.
            let noise = drum && frame < 3;
            bass.waves = if noise { Waves::NOISE } else { Waves::PULSE };
            bass.frequency = if noise { key(96.0) } else { low.frequency };
            bass.pulse_width = 1_400;
            player.set(0, bass);
            player.wait(0.02);
        }
    }
    (0..3).for_each(|voice| player.release(voice));
    player.wait(0.4);
    player
}

/// Take away the constant part, write the file and print its numbers.
fn write(folder: &Path, name: &str, level: f32, player: Player) -> Result<()> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 24,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(folder.join(format!("{name}.wav")), spec)?;
    // One pole at 5 Hz.
    let pole = 1.0 - std::f32::consts::TAU * 5.0 / RATE as f32;
    let (mut last, mut out, mut peak) = (0.0, 0.0_f32, 0.0_f32);
    for sample in &player.samples {
        let sample = sample * level;
        out = pole * out + sample - last;
        last = sample;
        peak = peak.max(out.abs());
        writer.write_sample((out * 8_388_607.0) as i32)?;
    }
    writer.finalize()?;
    if peak >= 1.0 {
        return Err(format!("{name} clips: {peak}").into());
    }
    let seconds = player.samples.len() as f64 / f64::from(RATE);
    println!("{name}: {seconds:.1} s, peak {peak:.2}");
    Ok(())
}

fn main() -> Result<()> {
    let folder = std::env::args_os().nth(1).ok_or("give the folder")?;
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder)?;
    let (old, new) = (Version::Mos6581, Version::Mos8580);
    write(folder, "01_plain_waves_6581", SOLO, plain_waves(old))?;
    write(folder, "02_plain_waves_8580", SOLO, plain_waves(new))?;
    write(folder, "03_pulse_width_sweep", SOLO, pulse_width_sweep())?;
    write(folder, "04_noise_step_at_bit_19", SOLO, noise_pitches(1))?;
    write(folder, "05_noise_step_at_bit_20", SOLO, noise_pitches(2))?;
    write(folder, "06_combined_waves_6581", SOLO, combined_waves(old))?;
    write(folder, "07_combined_waves_8580", SOLO, combined_waves(new))?;
    write(folder, "08_ring_modulation", SOLO, ring())?;
    write(folder, "09_hard_sync", SOLO, sync())?;
    write(folder, "10_envelopes_and_fault", SOLO, envelopes())?;
    write(folder, "11_phrase_three_voices_6581", FULL, phrase(old))?;
    write(folder, "12_phrase_three_voices_8580", FULL, phrase(new))
}
