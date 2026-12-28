//! The table of the device panels: the panel of each device kind.
//!
//! The device box ([`super::devices`]) and the large view ([`super::large_view`]) read this
//! table. A new panel has its row here and its `PANEL` in its own module.

use sounder_engine::DeviceKind;

use super::panel_window::DevicePanel;
use super::{
    analyzer_panel, compressor_panel, convolution_panel, delay_panel, distortion_panel, eq_panel,
    filter_delay_panel, filter_panel, grain_panel, level_panel, lfo_panel, loudness_panel,
    midi_panel, modulator_panel, multiband_panel, redux_panel, repeat_panel, reverb_panel,
    saturator_panel, shaper_panel, tuner_panel, utility_panel, vocoder_panel,
};

/// Give the panel of a device kind, or `None` for a kind that shows its knobs in sections, its
/// chains or its patch.
pub fn panel_of(kind: DeviceKind) -> Option<DevicePanel> {
    use DeviceKind as Kind;
    Some(match kind {
        Kind::Eq => eq_panel::PANEL,
        Kind::Compressor | Kind::Glue => compressor_panel::PANEL,
        Kind::Gate | Kind::Limiter | Kind::Clipper => level_panel::PANEL,
        Kind::Multiband => multiband_panel::PANEL,
        Kind::Saturator => saturator_panel::PANEL,
        Kind::Distortion => distortion_panel::PANEL,
        Kind::Redux => redux_panel::PANEL,
        Kind::Filter => filter_panel::PANEL,
        Kind::AutoFilter => filter_panel::AUTO_PANEL,
        Kind::Chorus | Kind::AutoPan => lfo_panel::PANEL.quiet(),
        Kind::Phaser => lfo_panel::PANEL,
        Kind::Delay => delay_panel::PANEL,
        Kind::FilterDelay => filter_delay_panel::PANEL,
        Kind::GrainDelay => grain_panel::PANEL,
        Kind::BeatRepeat => repeat_panel::PANEL,
        Kind::TimeShaper => shaper_panel::PANEL,
        Kind::Reverb => reverb_panel::PANEL,
        Kind::Convolution => convolution_panel::PANEL,
        Kind::Vocoder => vocoder_panel::PANEL,
        Kind::Utility => utility_panel::PANEL,
        Kind::Spectrum => analyzer_panel::PANEL,
        Kind::Tuner => tuner_panel::PANEL,
        Kind::Loudness => loudness_panel::PANEL,
        Kind::Lfo | Kind::EnvelopeFollower | Kind::StepModulator | Kind::RandomModulator => {
            modulator_panel::PANEL
        }
        Kind::Arpeggiator
        | Kind::Chord
        | Kind::Scale
        | Kind::NoteLength
        | Kind::Velocity
        | Kind::Random => midi_panel::panel(kind),
        Kind::Overdrive | Kind::Plugin | Kind::AudioRack | Kind::MidiRack | Kind::Patch => {
            return None;
        }
    })
}

#[cfg(test)]
mod tests;
