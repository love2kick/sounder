//! Text for values in the interface.

use sounder_core::level::{MIN_DB, gain_to_db};

/// Give a linear gain as decibels, for example `-6.0 dB`. Silence gives `-inf dB`.
pub fn db_text(gain: f32) -> String {
    let db = gain_to_db(gain);
    if db <= MIN_DB {
        "-inf dB".to_owned()
    } else {
        format!("{db:.1} dB")
    }
}

/// Give a pan position as text: `C` for the center, `L50` or `R25` for the sides.
///
/// The number is the distance from the center in percent.
pub fn pan_text(pan: f32) -> String {
    let percent = (pan.clamp(-1.0, 1.0) * 100.0).round() as i32;
    match percent {
        0 => "C".to_owned(),
        p if p < 0 => format!("L{}", -p),
        p => format!("R{p}"),
    }
}

/// The most characters of [`signed_percent`]: `-100 %`.
pub const SIGNED_PERCENT_CHARS: usize = 6;

/// Give an amount from -1 to 1 as a percent with its sign, for example
/// `+50 %` or `-5 %`.
pub fn signed_percent(amount: f32) -> String {
    format!("{:+.0} %", amount * 100.0)
}

/// Give a gain reduction as text, for example `-3.5 dB`. No reduction gives `0.0 dB`.
pub fn reduction_text(limiter_gain: f32) -> String {
    let db = gain_to_db(limiter_gain.clamp(0.0, 1.0));
    if db > -0.05 {
        "0.0 dB".to_owned()
    } else {
        format!("{db:.1} dB")
    }
}

/// Give a length in seconds as text, for example `1:05.2` or `12.5 s`.
pub fn duration_text(seconds: f64) -> String {
    if seconds < 60.0 {
        return format!("{seconds:.1} s");
    }
    let minutes = (seconds / 60.0).floor();
    format!("{minutes:.0}:{:04.1}", seconds - minutes * 60.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_text_values() {
        assert_eq!(db_text(1.0), "0.0 dB");
        assert_eq!(db_text(0.5), "-6.0 dB");
        assert_eq!(db_text(0.0), "-inf dB");
    }

    #[test]
    fn pan_text_values() {
        assert_eq!(pan_text(0.0), "C");
        assert_eq!(pan_text(0.004), "C");
        assert_eq!(pan_text(-0.5), "L50");
        assert_eq!(pan_text(0.25), "R25");
        assert_eq!(pan_text(3.0), "R100");
    }

    #[test]
    fn signed_percent_values() {
        assert_eq!(signed_percent(0.5), "+50 %");
        assert_eq!(signed_percent(-1.0), "-100 %");
        assert_eq!(signed_percent(-1.0).chars().count(), SIGNED_PERCENT_CHARS);
    }

    #[test]
    fn reduction_text_values() {
        assert_eq!(reduction_text(1.0), "0.0 dB");
        assert_eq!(reduction_text(0.5), "-6.0 dB");
    }

    #[test]
    fn duration_text_values() {
        assert_eq!(duration_text(12.46), "12.5 s");
        assert_eq!(duration_text(65.2), "1:05.2");
        assert_eq!(duration_text(600.0), "10:00.0");
    }
}
