//! References to external plugins (CLAP) in the project.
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
}

/// A reference to a plugin and its saved state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// The plugin state from the CLAP state extension, or `None`.
    #[serde(default, with = "base64_state")]
    pub state: Option<Vec<u8>>,
}

impl PluginRef {
    /// Give the default values of all parameters, in index order.
    pub fn default_values(&self) -> Vec<f32> {
        self.params.iter().map(|p| p.default).collect()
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
            }],
            state: Some(vec![0, 1, 2, 250, 255]),
        }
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
}
