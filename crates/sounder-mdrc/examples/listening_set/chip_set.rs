//! The first set: the voices without the filter.

use std::path::Path;

use sounder_mdrc::{Version, VoiceRegisters, Waves};

use crate::phrase::phrase;
use crate::player::{Player, key, voice, write};
use crate::{FULL, Result, SOLO};

/// A short own melody: MIDI notes, one for each step.
const MELODY: [f64; 8] = [57.0, 64.0, 62.0, 65.0, 69.0, 67.0, 60.0, 64.0];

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

/// Write all files of the set.
pub fn write_all(folder: &Path) -> Result<()> {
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
    write(
        folder,
        "11_phrase_three_voices_6581",
        FULL,
        phrase(old, |_, _| {}),
    )?;
    write(
        folder,
        "12_phrase_three_voices_8580",
        FULL,
        phrase(new, |_, _| {}),
    )
}
