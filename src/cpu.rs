//! The check of the CPU at the program start.
//!
//! The x86-64 builds use the instructions of the level `x86-64-v2` (see
//! `.cargo/config.toml`). An older CPU stops the program at the first such
//! instruction with only "Illegal instruction". The check gives a clear
//! message before that.

/// The bits of `ecx` of the CPUID leaf 1 that `x86-64-v2` needs, with their names.
#[cfg(target_arch = "x86_64")]
const NEEDED: [(u32, &str); 6] = [
    (0, "SSE3"),
    (9, "SSSE3"),
    (13, "CMPXCHG16B"),
    (19, "SSE4.1"),
    (20, "SSE4.2"),
    (23, "POPCNT"),
];

/// Give the name of the first instruction set that `ecx` of the CPUID leaf 1 does not have.
#[cfg(target_arch = "x86_64")]
fn missing(ecx: u32) -> Option<&'static str> {
    NEEDED
        .iter()
        .find(|(bit, _)| ecx & (1 << bit) == 0)
        .map(|(_, name)| *name)
}

/// Stop the program with a message if the CPU is too old for this build.
///
/// It reads CPUID itself: `is_x86_feature_detected!` always gives `true` for
/// the instruction sets of the build.
#[cfg(target_arch = "x86_64")]
pub(crate) fn check() {
    if let Some(name) = missing(std::arch::x86_64::__cpuid(1).ecx) {
        eprintln!(
            "This CPU is too old for this build of Sounder: it has no {name}. \
             Sounder needs an x86-64 CPU with SSE4.2 (about 2009 or later)."
        );
        std::process::exit(1);
    }
}

/// The other targets use their base instruction set: nothing to check.
#[cfg(not(target_arch = "x86_64"))]
pub(crate) fn check() {}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn the_first_missing_instruction_set_has_a_name() {
        assert_eq!(missing(u32::MAX), None);
        // A Core 2 of 2008 has SSE4.1, but no SSE4.2 and no POPCNT.
        assert_eq!(missing(0x0008_E3FD), Some("SSE4.2"));
        assert_eq!(missing(0), Some("SSE3"));
    }

    #[test]
    fn this_cpu_passes() {
        check();
    }
}
