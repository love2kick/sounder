//! `.vstpreset` files: the preset format of VST 3.
//!
//! Layout (little-endian): the header `VST3`, the version (`i32`, 1), the
//! class ID as 32 ASCII hexadecimal digits, the offset of the chunk list
//! (`i64`). Then the chunk data. The chunk list is `List`, the count (`i32`)
//! and for each chunk the ID (4 bytes, `Comp` or `Cont`), the offset and the
//! size (`i64` each).

use std::path::Path;

/// The file extension of a VST3 preset.
pub const VSTPRESET_EXTENSION: &str = "vstpreset";

/// The length of the file header in bytes.
const HEADER: usize = 4 + 4 + 32 + 8;

/// The content of a `.vstpreset` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VstPreset {
    /// The class ID as 32 hexadecimal digits.
    pub class_id: String,
    /// The component state.
    pub component: Vec<u8>,
    /// The controller state. Empty if the file has none.
    pub controller: Vec<u8>,
}

impl VstPreset {
    /// Give the bytes of the file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"VST3");
        bytes.extend_from_slice(&1i32.to_le_bytes());
        let mut id = self.class_id.clone().into_bytes();
        id.resize(32, b'0');
        bytes.extend_from_slice(&id);
        let list = HEADER + self.component.len() + self.controller.len();
        bytes.extend_from_slice(&(list as i64).to_le_bytes());
        bytes.extend_from_slice(&self.component);
        bytes.extend_from_slice(&self.controller);
        let chunks = [
            (b"Comp", HEADER, self.component.len()),
            (
                b"Cont",
                HEADER + self.component.len(),
                self.controller.len(),
            ),
        ];
        let count = if self.controller.is_empty() { 1 } else { 2 };
        bytes.extend_from_slice(b"List");
        bytes.extend_from_slice(&(count as i32).to_le_bytes());
        for (id, offset, size) in &chunks[..count] {
            bytes.extend_from_slice(*id);
            bytes.extend_from_slice(&(*offset as i64).to_le_bytes());
            bytes.extend_from_slice(&(*size as i64).to_le_bytes());
        }
        bytes
    }

    /// Read the bytes of a file.
    ///
    /// # Errors
    ///
    /// Gives an error text if the bytes are not a VST3 preset.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let bad = || "the file is not a VST3 preset".to_owned();
        if bytes.len() < HEADER || &bytes[..4] != b"VST3" {
            return Err(bad());
        }
        let class_id = String::from_utf8(bytes[8..40].to_vec()).map_err(|_| bad())?;
        let list = read_i64(bytes, 40).ok_or_else(bad)?;
        let list = usize::try_from(list).map_err(|_| bad())?;
        if bytes.get(list..list + 4) != Some(b"List") {
            return Err(bad());
        }
        let count = read_i32(bytes, list + 4).ok_or_else(bad)?;
        let mut preset = Self {
            class_id,
            component: Vec::new(),
            controller: Vec::new(),
        };
        for index in 0..usize::try_from(count).map_err(|_| bad())? {
            let at = list + 8 + index * 20;
            let id = bytes.get(at..at + 4).ok_or_else(bad)?;
            let offset =
                usize::try_from(read_i64(bytes, at + 4).ok_or_else(bad)?).map_err(|_| bad())?;
            let size =
                usize::try_from(read_i64(bytes, at + 12).ok_or_else(bad)?).map_err(|_| bad())?;
            let data = bytes
                .get(offset..offset.checked_add(size).ok_or_else(bad)?)
                .ok_or_else(bad)?
                .to_vec();
            match id {
                b"Comp" => preset.component = data,
                b"Cont" => preset.controller = data,
                _ => {}
            }
        }
        Ok(preset)
    }

    /// Read a preset file.
    ///
    /// # Errors
    ///
    /// Gives an error text if the file does not read or is not a VST3 preset.
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_bytes(&bytes)
    }

    /// Write a preset file.
    ///
    /// # Errors
    ///
    /// Gives an error text if the file does not write.
    pub fn write(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.to_bytes()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn read_i64(bytes: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn read_i32(bytes: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset() -> VstPreset {
        VstPreset {
            class_id: "0123456789ABCDEF0123456789ABCDEF".into(),
            component: vec![1, 2, 3],
            controller: vec![9, 8],
        }
    }

    #[test]
    fn preset_round_trips() {
        let bytes = preset().to_bytes();
        assert_eq!(&bytes[..4], b"VST3");
        assert_eq!(VstPreset::from_bytes(&bytes), Ok(preset()));
    }

    #[test]
    fn preset_without_controller_state_has_one_chunk() {
        let only = VstPreset {
            controller: Vec::new(),
            ..preset()
        };
        let bytes = only.to_bytes();
        assert_eq!(VstPreset::from_bytes(&bytes), Ok(only));
    }

    #[test]
    fn bad_bytes_are_refused() {
        assert!(VstPreset::from_bytes(b"VST3").is_err());
        let mut bytes = preset().to_bytes();
        bytes.truncate(bytes.len() - 3);
        assert!(VstPreset::from_bytes(&bytes).is_err());
    }
}
