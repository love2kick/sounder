//! The processors that a plugin binary of macOS supports.
//!
//! A program for Apple silicon cannot load a plugin that has only Intel code, and the error
//! text of the system does not say it clearly. The header of the file tells the processors:
//! a Mach-O file has code for one processor, and a universal file has a list.

/// A processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cpu {
    /// Intel, 64 bits.
    Intel,
    /// Apple silicon.
    Apple,
    /// Another processor with its number in the file format, for example Intel with 32 bits.
    Other(u32),
}

/// The most processors in a universal file. A Java class file starts with the same bytes, and
/// has a larger number at this place.
const MAX_PROCESSORS: u32 = 20;

impl Cpu {
    /// The processor of this program.
    #[cfg(target_os = "macos")]
    pub(crate) const OWN: Self = if cfg!(target_arch = "aarch64") {
        Self::Apple
    } else {
        Self::Intel
    };

    fn from_number(number: u32) -> Self {
        match number {
            0x0100_0007 => Self::Intel,
            0x0100_000c => Self::Apple,
            other => Self::Other(other),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Intel => "Intel (x86_64)",
            Self::Apple => "Apple silicon (arm64)",
            Self::Other(_) => "another processor",
        }
    }
}

/// Give the processors of the binary whose first bytes are `header`, or `None` if it is no
/// Mach-O file.
pub(crate) fn processors(header: &[u8]) -> Option<Vec<Cpu>> {
    let bytes = |at: usize| header.get(at..at + 4)?.try_into().ok();
    let big = |at| bytes(at).map(u32::from_be_bytes);
    let little = |at| bytes(at).map(u32::from_le_bytes);
    // The length of one entry in the list of a universal file.
    let entry = match (big(0)?, little(0)?) {
        (_, 0xfeed_face | 0xfeed_facf) => return Some(vec![Cpu::from_number(little(4)?)]),
        (0xcafe_babe, _) => 20,
        (0xcafe_babf, _) => 32,
        _ => return None,
    };
    let count = big(4).filter(|count| *count <= MAX_PROCESSORS)?;
    (0..count as usize)
        .map(|index| big(8 + index * entry).map(Cpu::from_number))
        .collect()
}

/// Give the text for the user if a binary for the processors `found` cannot run in a program
/// for `own`.
pub(crate) fn wrong_processor(found: &[Cpu], own: Cpu) -> Option<String> {
    let first = found.first().filter(|_| !found.contains(&own))?;
    Some(format!(
        "the plugin has only code for {}, and Sounder runs on {}. Install a version of the \
         plugin for {} (or a universal version)",
        first.name(),
        own.name(),
        own.name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTEL: u32 = 0x0100_0007;
    const APPLE: u32 = 0x0100_000c;

    fn thin(magic: u32, cpu: u32) -> Vec<u8> {
        [magic, cpu, 3, 8]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect()
    }

    fn universal(magic: u32, words: usize, cpus: &[u32]) -> Vec<u8> {
        let mut file = vec![magic, cpus.len() as u32];
        for cpu in cpus {
            file.push(*cpu);
            file.extend(std::iter::repeat_n(0x4000, words - 1));
        }
        file.into_iter().flat_map(u32::to_be_bytes).collect()
    }

    #[test]
    fn a_header_tells_the_processors() {
        let cases = [
            (thin(0xfeed_facf, INTEL), vec![Cpu::Intel]),
            (thin(0xfeed_facf, APPLE), vec![Cpu::Apple]),
            (thin(0xfeed_face, 7), vec![Cpu::Other(7)]),
            (
                universal(0xcafe_babe, 5, &[INTEL, APPLE]),
                vec![Cpu::Intel, Cpu::Apple],
            ),
            (
                universal(0xcafe_babf, 8, &[INTEL, APPLE]),
                vec![Cpu::Intel, Cpu::Apple],
            ),
        ];
        for (header, wanted) in cases {
            assert_eq!(processors(&header), Some(wanted));
        }
    }

    #[test]
    fn other_and_short_files_give_nothing() {
        assert_eq!(processors(b""), None);
        assert_eq!(processors(b"\x7fELF\x02\x01\x01\0"), None);
        assert_eq!(processors(&thin(0xfeed_facf, INTEL)[..6]), None);
        assert_eq!(
            processors(&universal(0xcafe_babe, 5, &[INTEL, APPLE])[..20]),
            None
        );
        // A Java class file: version 65.0.
        assert_eq!(processors(&[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 65]), None);
    }

    #[test]
    fn only_a_missing_processor_gives_a_text() {
        let text = wrong_processor(&[Cpu::Intel], Cpu::Apple).unwrap();
        assert!(text.contains("only code for Intel"), "{text}");
        assert!(text.contains("runs on Apple silicon"), "{text}");
        assert!(wrong_processor(&[Cpu::Other(7)], Cpu::Apple).is_some());
        assert!(wrong_processor(&[Cpu::Apple], Cpu::Intel).is_some());
        assert_eq!(wrong_processor(&[Cpu::Intel, Cpu::Apple], Cpu::Apple), None);
        assert_eq!(wrong_processor(&[Cpu::Apple], Cpu::Apple), None);
        assert_eq!(wrong_processor(&[], Cpu::Apple), None);
    }
}
