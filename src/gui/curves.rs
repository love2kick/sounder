//! Which device panels have a curve with a spectrum behind it, and the text of a loudness.
//!
//! The spectrum follows one device of the channel ([`has_curve`]). The devices with
//! a curve have panels of their own (for example [`super::filter_panel`]).

use sounder_engine::DeviceKind;

/// Tell if a device kind shows the spectrum of its output behind its curve. The spectrum
/// analyzer and the tuner are not here: they ask for the samples (see [`super::scope_choice`]).
pub fn has_curve(kind: DeviceKind) -> bool {
    matches!(
        kind,
        DeviceKind::Eq
            | DeviceKind::Distortion
            | DeviceKind::Multiband
            | DeviceKind::Redux
            | DeviceKind::Filter
            | DeviceKind::AutoFilter
            | DeviceKind::FilterDelay
            | DeviceKind::Phaser
            | DeviceKind::BeatRepeat
    )
}

/// Give a loudness value as text: one decimal, or a dash without a value.
pub fn lufs_text(value: f32) -> String {
    if value.is_finite() {
        format!("{value:.1}")
    } else {
        "—".to_owned()
    }
}
