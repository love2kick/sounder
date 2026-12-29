//! A player that writes registers, and the WAV files.

use std::path::Path;

use hound::{SampleFormat, WavSpec, WavWriter};
use sounder_mdrc::{ChipBank, Clock, OutputRegisters, Version, VoiceRegisters, Waves};

use crate::Result;

const RATE: u32 = 48_000;

/// A chip that plays into a list of samples.
pub struct Player {
    /// One chip.
    pub bank: ChipBank,
    /// The present registers of the voices.
    pub voices: [VoiceRegisters; 3],
    output: OutputRegisters,
    samples: Vec<f32>,
}

impl Player {
    /// Make a silent player.
    pub fn new(version: Version) -> Self {
        Self {
            bank: ChipBank::new(1, version, f64::from(RATE)),
            voices: [VoiceRegisters::default(); 3],
            output: OutputRegisters::default(),
            samples: Vec::new(),
        }
    }

    /// Change the registers of the filter and the output.
    pub fn output(&mut self, change: impl FnOnce(&mut OutputRegisters)) {
        change(&mut self.output);
        if let Some(chip) = self.bank.chip_mut(0) {
            chip.set_output(self.output);
        }
    }

    /// Set the registers of a voice.
    pub fn set(&mut self, voice: usize, registers: VoiceRegisters) {
        self.voices[voice] = registers;
        if let Some(chip) = self.bank.chip_mut(0) {
            chip.set_voice(voice, registers);
        }
    }

    /// Start a note: the gate closes for no time, and the noise starts again.
    pub fn note(&mut self, voice: usize, registers: VoiceRegisters) {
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
    pub fn release(&mut self, voice: usize) {
        let closed = VoiceRegisters {
            gate: false,
            ..self.voices[voice]
        };
        self.set(voice, closed);
    }

    /// Play for a time.
    pub fn wait(&mut self, seconds: f64) {
        let frames = (seconds * f64::from(RATE)).round() as usize;
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
        self.bank.render(&mut left, &mut right);
        self.samples.append(&mut left);
    }

    /// Play a note for a time, with its release in the last part.
    pub fn play(&mut self, voice: usize, registers: VoiceRegisters, seconds: f64) {
        self.note(voice, registers);
        self.wait(seconds * 0.7);
        self.release(voice);
        self.wait(seconds * 0.3);
    }
}

/// Give the frequency register of a MIDI note.
pub fn key(note: f64) -> u16 {
    Clock::Pal.register(440.0 * 2.0_f64.powf((note - 69.0) / 12.0))
}

/// Give a voice with a usual envelope: 8 ms, 750 ms, 11, 114 ms.
pub fn voice(waves: Waves, note: f64) -> VoiceRegisters {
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

/// Write the file and print its numbers.
pub fn write(folder: &Path, name: &str, level: f32, player: Player) -> Result<()> {
    let samples: Vec<f32> = player.samples.iter().map(|x| x * level).collect();
    let peak = samples.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
    if peak >= 1.0 {
        return Err(format!("{name} clips: {peak}").into());
    }
    let spec = WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 24,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(folder.join(format!("{name}.wav")), spec)?;
    for sample in &samples {
        writer.write_sample((sample * 8_388_607.0) as i32)?;
    }
    writer.finalize()?;
    let sum: f64 = samples.iter().copied().map(f64::from).sum();
    let count = samples.len() as f64;
    println!(
        "{name}: {:.1} s, peak {:.1} dB, constant part {:.5}",
        count / f64::from(RATE),
        20.0 * peak.log10(),
        sum / count
    );
    Ok(())
}
