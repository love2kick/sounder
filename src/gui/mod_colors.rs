//! The colors of the modulation sources: the sources of the Mod kit of a synth
//! and the modulators in the device chain.
//!
//! The rail, the rings, the modulation card, the tooltip tags and the modulator
//! boxes take their colors from here, so a source has one color everywhere. The
//! colors are the tokens [`Palette::modulation`] of the theme.

use eframe::egui::{Color32, Visuals};
use sounder_engine::DeviceId;
use sounder_modkit::Source;

use super::theme::Palette;
use crate::controller::Controller;

/// The place of the first chain modulator in the palette: the first modulators
/// of a chain and the first LFOs of a kit have different colors on one knob.
const CHAIN_FIRST: usize = 4;

/// Give the color of a source of the Mod kit.
///
/// The LFOs 1 to 4 and the envelopes 1 to 4 have eight different colors. Two
/// sources of one kind never share a color (the kit has 8 LFOs at most).
/// Sources of different kinds can: the rail shows an icon for each kind.
pub fn kit(visuals: &Visuals, source: Source) -> Color32 {
    let place = match source {
        Source::Lfo(n) => usize::from(n),
        Source::Env(n) => 4 + usize::from(n),
        Source::Macro(n) => 3 + usize::from(n),
        Source::Lane(n) => 6 + usize::from(n),
        Source::Velocity => 5,
        Source::ReleaseVelocity => 2,
        Source::Key => 6,
        Source::ModWheel => 1,
        Source::PitchBend => 7,
        Source::Aftertouch => 0,
        Source::NotePressure => 3,
        Source::NoteSlide => 4,
        Source::NoteBend => 2,
        Source::Random => 7,
        Source::Voice => 1,
        Source::NoteOn => 0,
        Source::NoteOff => 4,
        Source::Follower | Source::Off => 3,
    };
    at(visuals, place)
}

/// Give the color of a modulator in a device chain, by its position among the
/// modulators of its channel: the first eight have different colors.
pub fn chain(visuals: &Visuals, controller: &Controller, device: DeviceId) -> Color32 {
    let position = controller.modulator_position(device).unwrap_or(0);
    at(visuals, CHAIN_FIRST + position)
}

/// Give the color at `place` of the palette, from the start again after its end.
fn at(visuals: &Visuals, place: usize) -> Color32 {
    let colors = Palette::of(visuals).modulation;
    colors[place % colors.len()]
}

#[cfg(test)]
mod tests {
    use sounder_engine::{ChannelTarget, DeviceKind};
    use sounder_modkit::source::{MACROS, MAX_ENVELOPES, MAX_LANES, MAX_LFOS};

    use super::*;
    use crate::controller::{DeviceChoice, NewTrack, offline_controller};
    use crate::settings::Theme;

    /// Assert that no two of `colors` are the same.
    fn assert_different(colors: &[Color32], what: &str) {
        for (n, color) in colors.iter().enumerate() {
            assert!(!colors[n + 1..].contains(color), "{what}: {colors:?}");
        }
    }

    #[test]
    fn the_numbered_sources_of_a_kind_have_different_colors() {
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let visuals = super::super::theme::visuals(theme, Default::default());
            let colors = |count: usize, source: fn(u8) -> Source| -> Vec<Color32> {
                (0..count as u8).map(|n| kit(&visuals, source(n))).collect()
            };
            assert_different(&colors(MAX_LFOS, Source::Lfo), "LFOs");
            assert_different(&colors(MAX_ENVELOPES, Source::Env), "envelopes");
            assert_different(&colors(MACROS, Source::Macro), "macros");
            assert_different(&colors(MAX_LANES, Source::Lane), "lanes");
            let mut first = colors(4, Source::Lfo);
            first.extend(colors(4, Source::Env));
            assert_different(&first, "LFOs and envelopes 1 to 4");
        }
    }

    /// M-7: the colors follow the position among the modulators, not the device
    /// ID. Other devices between them do not count.
    #[test]
    fn the_modulators_of_a_track_have_different_colors() {
        let mut c = offline_controller();
        c.new_project();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let target = ChannelTarget::Track(track);
        let mut lfos = Vec::new();
        for _ in 0..8 {
            for kind in [DeviceKind::Utility, DeviceKind::Lfo] {
                let id = c
                    .insert_device(target, None, &DeviceChoice::Builtin(kind))
                    .unwrap();
                if kind == DeviceKind::Lfo {
                    lfos.push(id);
                }
            }
        }
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let visuals = super::super::theme::visuals(theme, Default::default());
            let colors: Vec<Color32> = lfos.iter().map(|id| chain(&visuals, &c, *id)).collect();
            assert_different(&colors, "chain modulators");
            assert_ne!(colors[0], kit(&visuals, Source::Lfo(0)));
        }
    }
}
