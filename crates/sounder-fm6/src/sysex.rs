//! The voice data format of the reference: one voice (155 bytes) and a bank of 32 voices.
//!
//! The format is public (the MIDI data format of the reference manual):
//!
//! - A voice has 155 bytes: 21 bytes for each operator from operator 6 down
//!   to operator 1, then the pitch envelope, the algorithm, the feedback, the
//!   LFO, the transpose and a name of 10 characters.
//! - A single voice message is `F0 43 0n 00 01 1B`, the 155 bytes, a checksum and `F7`.
//! - A bank message is `F0 43 0n 09 20 00`, 32 packed voices of 128 bytes, a
//!   checksum and `F7` (4104 bytes). A file of 4096 bytes without the frame is
//!   also read as a bank.
//!
//! The checksum is the two's complement of the sum of the data bytes, 7 bits.

/// The bytes of one voice.
pub const VOICE_SIZE: usize = 155;

/// The bytes of one packed voice in a bank.
pub const PACKED_SIZE: usize = 128;

/// The number of voices in a bank.
pub const BANK_VOICES: usize = 32;

/// The bytes of the data of one operator in a voice.
pub const OPERATOR_SIZE: usize = 21;

/// The first byte of the name in a voice.
pub const NAME_START: usize = 145;

/// The number of characters of a voice name.
pub const NAME_LENGTH: usize = 10;

/// The header of a single voice message (channel 1).
const SINGLE_HEADER: [u8; 6] = [0xf0, 0x43, 0x00, 0x00, 0x01, 0x1b];

/// The header of a bank message (channel 1).
const BANK_HEADER: [u8; 6] = [0xf0, 0x43, 0x00, 0x09, 0x20, 0x00];

/// The largest value of each byte of an operator.
const OPERATOR_MAX: [u8; OPERATOR_SIZE] = [
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 3, 3, 7, 3, 7, 99, 1, 31, 99, 14,
];

/// The largest value of each byte of the voice after the operators (bytes 126 to 144).
const GLOBAL_MAX: [u8; 19] = [
    99, 99, 99, 99, 99, 99, 99, 99, 31, 7, 1, 99, 99, 99, 99, 1, 5, 7, 48,
];

/// One voice: the 155 bytes in the order of the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Voice(pub [u8; VOICE_SIZE]);

impl Voice {
    /// Give the voice with each byte limited to its range.
    pub fn clamped(mut self) -> Self {
        for (index, byte) in self.0.iter_mut().enumerate() {
            *byte = (*byte).min(max_value(index));
        }
        self
    }

    /// Give the 21 bytes of operator `op` (1 to 6).
    pub fn operator(&self, op: usize) -> &[u8] {
        let start = operator_offset(op);
        &self.0[start..start + OPERATOR_SIZE]
    }

    /// The name, with spaces at the end removed.
    pub fn name(&self) -> String {
        self.0[NAME_START..]
            .iter()
            .map(|&b| {
                if (32..127).contains(&b) {
                    b as char
                } else {
                    ' '
                }
            })
            .collect::<String>()
            .trim_end()
            .to_owned()
    }

    /// Set the name: the first 10 ASCII characters, filled with spaces.
    pub fn set_name(&mut self, name: &str) {
        let mut chars = name.chars().filter(char::is_ascii).map(|c| c as u8);
        for byte in &mut self.0[NAME_START..] {
            *byte = chars
                .next()
                .filter(|b| (32..127).contains(b))
                .unwrap_or(b' ');
        }
    }

    /// Give the packed form of a bank (128 bytes).
    pub fn pack(&self) -> [u8; PACKED_SIZE] {
        let v = &self.0;
        let mut out = [0; PACKED_SIZE];
        for op in 0..6 {
            let s = &v[op * OPERATOR_SIZE..(op + 1) * OPERATOR_SIZE];
            let o = &mut out[op * 17..(op + 1) * 17];
            o[..11].copy_from_slice(&s[..11]);
            o[11] = (s[12] & 3) << 2 | (s[11] & 3);
            o[12] = (s[20] & 15) << 3 | (s[13] & 7);
            o[13] = (s[15] & 7) << 2 | (s[14] & 3);
            o[14] = s[16];
            o[15] = (s[18] & 31) << 1 | (s[17] & 1);
            o[16] = s[19];
        }
        out[102..110].copy_from_slice(&v[126..134]);
        out[110] = v[134] & 31;
        out[111] = (v[136] & 1) << 3 | (v[135] & 7);
        out[112..116].copy_from_slice(&v[137..141]);
        out[116] = (v[143] & 7) << 4 | (v[142] & 7) << 1 | (v[141] & 1);
        out[117] = v[144];
        out[118..128].copy_from_slice(&v[NAME_START..]);
        out
    }

    /// Read a packed voice of a bank. The values go to their ranges.
    pub fn unpack(packed: &[u8; PACKED_SIZE]) -> Self {
        let p = packed;
        let mut v = [0; VOICE_SIZE];
        for op in 0..6 {
            let o = &p[op * 17..(op + 1) * 17];
            let s = &mut v[op * OPERATOR_SIZE..(op + 1) * OPERATOR_SIZE];
            s[..11].copy_from_slice(&o[..11]);
            s[11] = o[11] & 3;
            s[12] = (o[11] >> 2) & 3;
            s[13] = o[12] & 7;
            s[20] = (o[12] >> 3) & 15;
            s[14] = o[13] & 3;
            s[15] = (o[13] >> 2) & 7;
            s[16] = o[14];
            s[17] = o[15] & 1;
            s[18] = (o[15] >> 1) & 31;
            s[19] = o[16];
        }
        v[126..134].copy_from_slice(&p[102..110]);
        v[134] = p[110] & 31;
        v[135] = p[111] & 7;
        v[136] = (p[111] >> 3) & 1;
        v[137..141].copy_from_slice(&p[112..116]);
        v[141] = p[116] & 1;
        v[142] = (p[116] >> 1) & 7;
        v[143] = (p[116] >> 4) & 7;
        v[144] = p[117];
        v[NAME_START..].copy_from_slice(&p[118..128]);
        Self(v).clamped()
    }
}

/// Give the first byte of operator `op` (1 to 6) in a voice: operator 6 comes first.
pub fn operator_offset(op: usize) -> usize {
    (6 - op.clamp(1, 6)) * OPERATOR_SIZE
}

/// Give the largest value of byte `index` of a voice.
fn max_value(index: usize) -> u8 {
    match index {
        0..126 => OPERATOR_MAX[index % OPERATOR_SIZE],
        126..NAME_START => GLOBAL_MAX[index - 126],
        _ => 127,
    }
}

/// Give the checksum of the data bytes.
pub fn checksum(data: &[u8]) -> u8 {
    let sum = data.iter().fold(0_u8, |sum, b| sum.wrapping_add(*b));
    sum.wrapping_neg() & 0x7f
}

/// Make a single voice message (163 bytes) on MIDI channel 1.
pub fn encode_voice(voice: &Voice) -> Vec<u8> {
    frame(&SINGLE_HEADER, &voice.0)
}

/// Make a bank message (4104 bytes) on MIDI channel 1.
pub fn encode_bank(voices: &[Voice; BANK_VOICES]) -> Vec<u8> {
    let data: Vec<u8> = voices.iter().flat_map(Voice::pack).collect();
    frame(&BANK_HEADER, &data)
}

fn frame(header: &[u8], data: &[u8]) -> Vec<u8> {
    let mut message = header.to_vec();
    message.extend_from_slice(data);
    message.push(checksum(data));
    message.push(0xf7);
    message
}

/// The voices of a SysEx file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The voices: one, or 32 of a bank.
    pub voices: Vec<Voice>,
    /// Tells if the checksum is correct. A file without a frame has no checksum: then `true`.
    pub checksum_ok: bool,
}

/// The data is not a voice or a bank of the reference format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SysexError(pub String);

impl std::fmt::Display for SysexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SysexError {}

/// Read a single voice message, a bank message or 4096 bytes of bank data.
///
/// A wrong checksum is not an error: many files have one. [`Decoded::checksum_ok`] tells it.
///
/// # Errors
///
/// Gives an error if the data has another size or header.
pub fn decode(bytes: &[u8]) -> Result<Decoded, SysexError> {
    let bank_data = BANK_VOICES * PACKED_SIZE;
    if bytes.len() == bank_data {
        return Ok(Decoded {
            voices: unpack_bank(bytes),
            checksum_ok: true,
        });
    }
    let (data, sum) = unframe(bytes)?;
    let checksum_ok = checksum(data) == sum;
    // Byte 3 is the format: 0 is one voice, 9 is a bank. The low 4 bits of byte 2 are the channel.
    let voices = match (bytes[3], data.len()) {
        (0, VOICE_SIZE) => {
            let mut voice = [0; VOICE_SIZE];
            voice.copy_from_slice(data);
            vec![Voice(voice).clamped()]
        }
        (9, n) if n == bank_data => unpack_bank(data),
        _ => {
            return Err(SysexError(format!(
                "The SysEx data has format {} and {} bytes. FM6 reads one voice (155 bytes) or a bank (4096 bytes).",
                bytes[3],
                data.len()
            )));
        }
    };
    Ok(Decoded {
        voices,
        checksum_ok,
    })
}

/// Give the data bytes and the checksum of a SysEx message of the reference.
fn unframe(bytes: &[u8]) -> Result<(&[u8], u8), SysexError> {
    let framed = bytes.len() >= 8
        && bytes[0] == 0xf0
        && bytes[1] == 0x43
        && bytes[2] & 0xf0 == 0
        && bytes[bytes.len() - 1] == 0xf7;
    if !framed {
        return Err(SysexError(
            "The file is not a SysEx voice or bank of the FM6 format.".into(),
        ));
    }
    let size = usize::from(bytes[4]) << 7 | usize::from(bytes[5]);
    let data = &bytes[6..bytes.len() - 2];
    if data.len() != size {
        return Err(SysexError(format!(
            "The SysEx data has {} bytes, but the header gives {size}.",
            data.len()
        )));
    }
    Ok((data, bytes[bytes.len() - 2]))
}

fn unpack_bank(data: &[u8]) -> Vec<Voice> {
    data.as_chunks::<PACKED_SIZE>()
        .0
        .iter()
        .map(Voice::unpack)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice with each byte set to a value in its range that depends on the position.
    fn sample_voice(seed: u8) -> Voice {
        let mut voice = [0; VOICE_SIZE];
        for (index, byte) in voice.iter_mut().enumerate() {
            let max = u32::from(max_value(index));
            *byte = ((index as u32 * 7 + u32::from(seed) * 13) % (max + 1)) as u8;
        }
        let mut voice = Voice(voice);
        voice.set_name(&format!("TEST {seed}"));
        voice
    }

    #[test]
    fn pack_and_unpack_keep_all_values() {
        for seed in 0..40 {
            let voice = sample_voice(seed);
            assert_eq!(Voice::unpack(&voice.pack()), voice, "seed {seed}");
        }
    }

    #[test]
    fn single_voice_round_trip_gives_the_same_bytes() {
        let voice = sample_voice(3);
        let message = encode_voice(&voice);
        assert_eq!(message.len(), 163);
        let decoded = decode(&message).unwrap();
        assert!(decoded.checksum_ok);
        assert_eq!(decoded.voices, vec![voice]);
        assert_eq!(encode_voice(&decoded.voices[0]), message);
    }

    #[test]
    fn bank_round_trip_gives_the_same_bytes() {
        let voices: [Voice; BANK_VOICES] = std::array::from_fn(|i| sample_voice(i as u8));
        let message = encode_bank(&voices);
        assert_eq!(message.len(), 4104);
        let decoded = decode(&message).unwrap();
        assert!(decoded.checksum_ok);
        let again: [Voice; BANK_VOICES] = decoded.voices.try_into().unwrap();
        assert_eq!(encode_bank(&again), message);
        // The data without the frame is also a bank.
        assert_eq!(decode(&message[6..4102]).unwrap().voices, again.to_vec());
    }

    #[test]
    fn wrong_checksum_is_reported_and_bad_data_is_an_error() {
        let mut message = encode_voice(&sample_voice(1));
        let last = message.len() - 2;
        message[last] ^= 1;
        assert!(!decode(&message).unwrap().checksum_ok);
        assert!(decode(&message[..100]).is_err());
        assert!(decode(b"not a sysex file").is_err());
        let mut other = encode_voice(&sample_voice(1));
        other[1] = 0x41;
        assert!(decode(&other).is_err());
    }

    #[test]
    fn out_of_range_values_are_clamped_and_names_are_ascii() {
        let mut voice = Voice([127; VOICE_SIZE]).clamped();
        assert_eq!(voice.operator(1)[0], 99);
        assert_eq!(voice.0[134], 31);
        voice.set_name("Bell Pad Long Name");
        assert_eq!(voice.name(), "Bell Pad L");
        voice.set_name("Ä!");
        assert_eq!(voice.name(), "!");
        assert_eq!(operator_offset(6), 0);
        assert_eq!(operator_offset(1), 105);
    }

    #[test]
    fn checksum_of_known_data() {
        assert_eq!(checksum(&[0x7f, 0x01]), 0);
        assert_eq!(checksum(&[0x01]), 0x7f);
        assert_eq!(checksum(&[]), 0);
    }
}
