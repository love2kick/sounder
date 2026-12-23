//! References to external plugins (CLAP and VST3) in the project.
//!
//! A [`PluginRef`] names the plugin and keeps everything that the project
//! needs when the plugin is not installed: the parameter list and the last
//! saved plugin state. Thus a project with a missing plugin keeps its data,
//! and a save does not lose it.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One parameter of a plugin, as the plugin described it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginParam {
    /// The stable parameter ID of the plugin.
    pub id: u32,
    /// The name for people.
    pub name: String,
    /// The lowest value.
    pub min: f32,
    /// The highest value.
    pub max: f32,
    /// The default value.
    pub default: f32,
    /// Tells if the parameter has whole-number steps only.
    pub stepped: bool,
    /// The names of the steps of a stepped parameter from 0, as the plugin
    /// shows them. Empty if the plugin gives no names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    /// The unit that the plugin shows after a value, for example `Hz` or `ms`.
    /// Empty if the value has no unit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// The section of the plugin that has the parameter (the CLAP module path),
    /// for example `Filter`. Empty if the plugin gives none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub module: String,
}

/// The format of a plugin file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginFormat {
    /// CLAP, the first format of Sounder.
    #[default]
    Clap,
    /// VST 3.
    Vst3,
}

impl PluginFormat {
    /// Tell if the format is CLAP. Serde uses it to leave out the default.
    pub fn is_clap(&self) -> bool {
        *self == Self::Clap
    }

    /// The short name for people, for example `VST3`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Clap => "CLAP",
            Self::Vst3 => "VST3",
        }
    }
}

/// A reference to a plugin and its saved state.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRef {
    /// The plugin ID, for example `com.example.reverb`.
    pub id: String,
    /// The plugin name for people.
    pub name: String,
    /// The vendor name.
    #[serde(default)]
    pub vendor: String,
    /// The plugin version when the state was saved.
    #[serde(default)]
    pub version: String,
    /// The parameters, in the index order of the device.
    #[serde(default)]
    pub params: Vec<PluginParam>,
    /// The plugin state (CLAP state extension, or the VST3 component and
    /// controller states), or `None`.
    #[serde(default, with = "base64_state")]
    pub state: Option<Vec<u8>>,
    /// The parameter IDs of the favorite parameters, in the order of the
    /// user. The device panel shows them in one row. Empty for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorites: Vec<u32>,
    /// Tells if the plugin runs in its own process. A crash of the plugin
    /// then does not stop Sounder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub isolated: bool,
    /// The plugin format. Old projects have CLAP plugins only.
    #[serde(default, skip_serializing_if = "PluginFormat::is_clap")]
    pub format: PluginFormat,
}

/// The debug text has the size and a hash of the state, not its bytes: the
/// agent marks take a fingerprint of the debug text of the project at each
/// tool call, and a state can have megabytes (D120).
impl std::fmt::Debug for PluginRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use std::hash::{Hash, Hasher};
        let state = self.state.as_ref().map(|state| {
            let mut hasher = std::hash::DefaultHasher::new();
            state.hash(&mut hasher);
            format!("{} bytes, hash {:016x}", state.len(), hasher.finish())
        });
        f.debug_struct("PluginRef")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("vendor", &self.vendor)
            .field("version", &self.version)
            .field("params", &self.params)
            .field("state", &state)
            .field("favorites", &self.favorites)
            .field("isolated", &self.isolated)
            .field("format", &self.format)
            .finish()
    }
}

impl PluginRef {
    /// Give the default values of all parameters, in index order.
    pub fn default_values(&self) -> Vec<f32> {
        self.params.iter().map(|p| p.default).collect()
    }

    /// Give the indices of the favorite parameters that the plugin still has.
    pub fn favorite_indices(&self) -> Vec<usize> {
        self.favorites
            .iter()
            .filter_map(|id| self.params.iter().position(|p| p.id == *id))
            .collect()
    }
}

/// The file extension of a plugin preset file.
pub const PRESET_EXTENSION: &str = "sounderpreset";

/// A preset of a plugin: a name and a plugin state, saved as a RON file.
///
/// A preset file is in a folder that has the name of the plugin ID, so the
/// preset list of a plugin is one folder read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginPreset {
    /// The plugin ID.
    pub plugin_id: String,
    /// The preset name for people.
    pub name: String,
    /// The plugin state from the CLAP state extension, as Base64 text in the file.
    #[serde(with = "base64_state")]
    pub state: Option<Vec<u8>>,
    /// The chains and the macro mappings of a rack preset, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rack: Option<crate::rack::RackModel>,
    /// Words for the browser search, for example `bass` or `pad`. Empty for no tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

impl PluginPreset {
    /// Give the RON text of the preset.
    ///
    /// # Errors
    ///
    /// Gives an error if the serialization fails.
    pub fn to_ron(&self) -> Result<String, ron::Error> {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::new().new_line("\n"))
    }

    /// Read a preset from RON text.
    ///
    /// # Errors
    ///
    /// Gives an error if the text is not a preset.
    pub fn from_ron(text: &str) -> Result<Self, ron::error::SpannedError> {
        ron::from_str(text)
    }
}

/// The plugin state in the project file is a Base64 text.
mod base64_state {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    pub fn serialize<S: Serializer>(
        state: &Option<Vec<u8>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        state
            .as_ref()
            .map(|bytes| STANDARD.encode(bytes))
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Vec<u8>>, D::Error> {
        let text: Option<String> = Option::deserialize(deserializer)?;
        text.map(|text| STANDARD.decode(text).map_err(serde::de::Error::custom))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin() -> PluginRef {
        PluginRef {
            id: "org.example.gain".into(),
            name: "Gain".into(),
            vendor: "Example".into(),
            version: "1.0".into(),
            params: vec![PluginParam {
                id: 7,
                name: "Gain".into(),
                min: -60.0,
                max: 12.0,
                default: 0.0,
                stepped: false,
                steps: Vec::new(),
                unit: String::new(),
                module: String::new(),
            }],
            state: Some(vec![0, 1, 2, 250, 255]),
            favorites: Vec::new(),
            isolated: false,
            format: PluginFormat::Clap,
        }
    }

    #[test]
    fn debug_text_has_a_hash_of_the_state_not_its_bytes() {
        let mut a = plugin();
        a.state = Some(vec![7; 1 << 20]);
        let mut b = a.clone();
        b.state.as_mut().unwrap()[1000] = 8;
        let (text_a, text_b) = (format!("{a:?}"), format!("{b:?}"));
        assert!(
            text_a.len() < 1000 && text_a.contains("1048576 bytes"),
            "{text_a}"
        );
        assert_ne!(text_a, text_b);
    }

    #[test]
    fn format_is_written_only_for_vst3() {
        assert!(!ron::to_string(&plugin()).unwrap().contains("format"));
        let vst3 = PluginRef {
            format: PluginFormat::Vst3,
            ..plugin()
        };
        let text = ron::to_string(&vst3).unwrap();
        assert!(text.contains("format:Vst3"), "{text}");
        assert_eq!(ron::from_str::<PluginRef>(&text).unwrap(), vst3);
    }

    #[test]
    fn state_round_trips_as_base64_text() {
        let text = ron::to_string(&plugin()).unwrap();
        assert!(text.contains("\"AAEC+v8=\""), "{text}");
        let back: PluginRef = ron::from_str(&text).unwrap();
        assert_eq!(back, plugin());
    }

    #[test]
    fn missing_optional_fields_have_defaults() {
        let back: PluginRef = ron::from_str(r#"(id: "a", name: "A")"#).unwrap();
        assert_eq!(back.state, None);
        assert!(back.params.is_empty());
        assert_eq!(plugin().default_values(), [0.0]);
    }

    #[test]
    fn parameter_without_unit_and_module_reads_and_writes_without_them() {
        let old = r#"(id: 7, name: "Gain", min: -60.0, max: 12.0, default: 0.0, stepped: false)"#;
        let param: PluginParam = ron::from_str(old).unwrap();
        assert_eq!(param, plugin().params[0]);
        assert!(!ron::to_string(&param).unwrap().contains("unit"));
        let new = PluginParam {
            unit: "dB".into(),
            module: "Out".into(),
            ..param
        };
        let back: PluginParam = ron::from_str(&ron::to_string(&new).unwrap()).unwrap();
        assert_eq!(back, new);
    }

    #[test]
    fn preset_round_trips() {
        let preset = PluginPreset {
            plugin_id: "org.example.gain".into(),
            name: "Loud".into(),
            state: Some(b"state".to_vec()),
            rack: None,
            tags: Vec::new(),
        };
        let text = preset.to_ron().unwrap();
        assert!(text.contains("c3RhdGU="), "{text}");
        assert_eq!(PluginPreset::from_ron(&text).unwrap(), preset);
        assert!(PluginPreset::from_ron("(name: 1)").is_err());
    }
}
