//! The follow action of a scene or a slot clip.

use sounder_core::time::TimeSignature;
use sounder_model::{FollowAction, FollowKind};

use super::args::{parse_number, parse_percent};

/// A follow action from the console. The time is in bars, so the console
/// needs the time signature to make the ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FollowSpec {
    /// The first action.
    pub a: FollowKind,
    /// The second action.
    pub b: FollowKind,
    /// The chance of A from 0 to 1.
    pub chance_a: f32,
    /// The time in bars, or `None` for the clip length (linked).
    pub bars: Option<f64>,
}

impl FollowSpec {
    /// Give the follow action with the time in ticks for `signature`.
    pub fn action(self, signature: TimeSignature) -> FollowAction {
        FollowAction {
            a: self.a,
            b: self.b,
            chance_a: self.chance_a,
            time: self.bars.unwrap_or(0.0) * f64::from(signature.ticks_per_bar()),
            linked: self.bars.is_none(),
        }
    }
}

/// Read a follow action: `off`, or `A [B] [CHANCE] [TIME]`.
pub(super) fn parse_follow(words: &[&str]) -> Result<Option<FollowSpec>, String> {
    let kind = |word: &str| {
        FollowKind::parse(word).ok_or_else(|| {
            format!(
                "`{word}` is not a follow action. Type none, stop, again, previous, next, first, last, any or other."
            )
        })
    };
    let (a, rest) = match words {
        ["off"] => return Ok(None),
        [a, rest @ ..] => (kind(a)?, rest),
        [] => return Err("Type the follow action A.".into()),
    };
    let mut spec = FollowSpec {
        a,
        b: FollowKind::None,
        chance_a: 1.0,
        bars: Some(1.0),
    };
    let mut rest = rest;
    if let [b, more @ ..] = rest
        && let Some(b) = FollowKind::parse(b)
    {
        spec.b = b;
        rest = more;
    }
    if let [chance, more @ ..] = rest
        && chance.ends_with('%')
    {
        spec.chance_a = parse_percent(chance)?;
        rest = more;
    }
    match rest {
        [] => {}
        ["linked"] => spec.bars = None,
        [bars] => {
            let bars: f64 = parse_number(bars)?;
            if bars.is_nan() || bars <= 0.0 {
                return Err("The follow time must be more than 0 bars.".into());
            }
            spec.bars = Some(bars);
        }
        _ => return Err("Too many values. Type `help` to see `scenefollow`.".into()),
    }
    Ok(Some(spec))
}
