//! The clock ticks of the macOS kernel, as a function that each system can test.

/// Give nanoseconds in ticks of the kernel clock. One tick has `numer / denom`
/// nanoseconds: 1/1 on Intel, 125/3 on Apple silicon. A wrong base counts as 1/1.
pub(super) fn ticks(nanos: u64, numer: u32, denom: u32) -> u32 {
    let (numer, denom) = if numer == 0 || denom == 0 {
        (1, 1)
    } else {
        (u64::from(numer), u64::from(denom))
    };
    u32::try_from(nanos.saturating_mul(denom) / numer).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::ticks;

    #[test]
    fn nanoseconds_become_ticks_of_each_computer() {
        assert_eq!(ticks(2_666_667, 1, 1), 2_666_667);
        // 24 MHz: 128 frames at 48 kHz are 64 000 ticks.
        assert_eq!(ticks(2_666_667, 125, 3), 64_000);
        assert_eq!(ticks(5, 0, 0), 5);
        assert_eq!(ticks(u64::MAX, 1, 1), u32::MAX);
    }
}
