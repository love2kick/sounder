//! The second set: the filter, the volume and the output of the computer.

use std::path::Path;

use sounder_mdrc::{OutputRegisters, Version, Waves};

use crate::phrase::phrase;
use crate::player::{Player, voice, write};
use crate::{FULL, Result, SOLO};

/// The time of a control block in seconds.
const BLOCK: f64 = 0.005;

/// The level of the sweeps: the resonance of the 8580 is high.
const SWEEP: f32 = 0.22;

/// An output of the filter: low, band or high.
type Select = fn(&mut OutputRegisters);

/// Make a player with the output of the computer and all voices through the filter.
fn filtered(version: Version) -> Player {
    let mut player = Player::new(version);
    player.output(|output| {
        output.routes = [true; 3];
        output.computer_output = true;
    });
    player
}

/// Give the register whose cutoff is nearest to `hz` for the character 0.
fn register(version: Version, hz: f64) -> u16 {
    let distance = |register: &u16| (version.cutoff_hz(*register, 0.0) / hz).ln().abs();
    (0..2_048)
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(0)
}

/// Two low saws and a pulse, with one sweep up and down for each output and resonance.
fn sweeps(version: Version, outputs: &[Select]) -> Player {
    const STEPS: usize = 700;
    let mut player = filtered(version);
    for (select, resonance) in outputs
        .iter()
        .flat_map(|select| [(select, 0), (select, 15)])
    {
        player.output(|output| {
            (output.low, output.band, output.high) = (false, false, false);
            select(output);
            output.resonance = resonance;
        });
        for (index, (waves, note)) in [
            (Waves::SAW, 45.0),
            (Waves::SAW, 45.08),
            (Waves::PULSE, 33.0),
        ]
        .into_iter()
        .enumerate()
        {
            player.note(index, voice(waves, note));
        }
        for step in 0..STEPS {
            let place = (std::f64::consts::PI * step as f64 / STEPS as f64).sin();
            // From 210 Hz to 12 kHz in equal musical steps.
            let cutoff = register(version, 210.0 * (12_000.0_f64 / 210.0).powf(place));
            player.output(|output| output.cutoff = cutoff);
            player.wait(BLOCK);
        }
        (0..3).for_each(|voice| player.release(voice));
        player.wait(0.4);
    }
    player
}

/// The same short riff for the dark, the middle and the bright 6581.
fn characters() -> Player {
    let mut player = filtered(Version::Mos6581);
    player.output(|output| {
        output.low = true;
        output.resonance = 12;
    });
    for character in [-1.0, 0.0, 1.0] {
        player.output(|output| output.character = character);
        for (step, note) in [33.0, 45.0, 36.0, 48.0, 40.0, 52.0, 43.0, 45.0]
            .into_iter()
            .enumerate()
        {
            player.note(0, voice(Waves::SAW, note));
            player.note(1, voice(Waves::PULSE, note + 12.0));
            for block in 0..50_u16 {
                // The cutoff falls in each note, and the start rises during the riff.
                let cutoff = 750 + 120 * step as u16 + 6 * (50 - block);
                player.output(|output| output.cutoff = cutoff);
                player.wait(BLOCK);
            }
        }
        (0..3).for_each(|voice| player.release(voice));
        player.wait(0.5);
    }
    player
}

/// For the 6581, the 6581 without clicks and the 8580: a rhythm of volume steps without a note,
/// then a held note with the same steps.
fn volume_steps() -> Player {
    let mut player = Player::new(Version::Mos6581);
    player.output(|output| output.computer_output = true);
    for (version, clicks) in [
        (Version::Mos6581, true),
        (Version::Mos6581, false),
        (Version::Mos8580, true),
    ] {
        if let Some(chip) = player.bank.chip_mut(0) {
            chip.set_version(version);
        }
        player.output(|output| output.volume_clicks = clicks);
        for note in [false, true] {
            if note {
                player.note(0, voice(Waves::TRIANGLE, 57.0));
            }
            for volume in [15, 0, 15, 4, 15, 8, 15, 12, 10, 8, 6, 4, 2, 0, 7, 15] {
                player.output(|output| output.volume = volume);
                player.wait(0.14);
            }
            player.release(0);
            player.wait(0.4);
        }
    }
    player
}

/// The phrase: bass, drums and arpeggio through the low-pass, the lead goes past it.
fn filtered_phrase(version: Version) -> Player {
    phrase(version, |player, frame| {
        // The cutoff falls in each quarter note, and the start of the fall moves slowly.
        let slow = (std::f64::consts::TAU * frame as f64 / 352.0).sin();
        let fall = (frame % 22) as f64 / 22.0;
        let octaves = 3.4 + 1.2 * slow - 2.2 * fall;
        let cutoff = register(version, 350.0 * octaves.exp2());
        player.output(|output| {
            output.cutoff = cutoff;
            output.resonance = 11;
            output.low = true;
            output.routes = [true, true, false];
            output.computer_output = true;
        });
    })
}

/// Write all files of the set.
pub fn write_all(folder: &Path) -> Result<()> {
    let (old, new) = (Version::Mos6581, Version::Mos8580);
    let low: [Select; 1] = [|output| output.low = true];
    let others: [Select; 2] = [|output| output.band = true, |output| output.high = true];
    write(folder, "01_low_pass_sweep_6581", SWEEP, sweeps(old, &low))?;
    write(folder, "02_low_pass_sweep_8580", SWEEP, sweeps(new, &low))?;
    write(
        folder,
        "03_band_and_high_pass_6581",
        SWEEP,
        sweeps(old, &others),
    )?;
    write(
        folder,
        "04_band_and_high_pass_8580",
        SWEEP,
        sweeps(new, &others),
    )?;
    write(folder, "05_three_characters_6581", FULL, characters())?;
    write(folder, "06_volume_steps", SOLO, volume_steps())?;
    write(
        folder,
        "07_phrase_with_filter_6581",
        FULL,
        filtered_phrase(old),
    )?;
    write(
        folder,
        "08_phrase_with_filter_8580",
        FULL,
        filtered_phrase(new),
    )
}
