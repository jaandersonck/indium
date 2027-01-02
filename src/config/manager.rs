//! Per-module configuration.
//!
//! A module owns its configuration type: a plain struct that derives the serde traits and
//! `JsonSchema` (the same single-source-of-truth trick `ShellArgs` uses for tool arguments)
//! and names the section it lives under with `Config::KEY`. The tree type is
//! [`valuetree::Value`] (re-exported here as [`ConfigValue`]), a format-neutral mirror of
//! serde's data model; its ser/de impls live in the `valuetree` crate, so this module only
//! holds configuration semantics. No storage format leaks into modules or into the
//! manager: a format adapter converts its own tree (JSON, TOML, env vars, ...) with
//! [`valuetree::to_value`] at the edge, layers are merged with [`ConfigManager::layer`],
//! and [`ConfigManager::get`] hands back the concrete struct.
//!
//! Layers represent different methods of receiving configuration. Layers apply in order, 
//! so later layers win. Maps merge recursively, everything else is replaced.
//! 
//! i.e. global < local < env

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;

pub use valuetree::Value as ConfigValue;

/// Errors raised while converting configuration values or deserializing a section.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigError {
    /// A section did not match its type.
    Invalid { key: &'static str, message: String },
    /// A value could not be converted to or from a [`ConfigValue`].
    Value(valuetree::Error),
}
impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Invalid { key, message } => {
                write!(f, "invalid configuration for section `{key}`: {message}")
            }
            ConfigError::Value(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for ConfigError {}
impl From<valuetree::Error> for ConfigError {
    fn from(error: valuetree::Error) -> Self {
        ConfigError::Value(error)
    }
}

/// Implemented by each module's configuration struct.
///
/// This is a bound, not a trait object: `Clone`/`Default`/`JsonSchema` make it
/// dyn-incompatible, and [`ConfigManager`] never needs a vtable because it keys resolved
/// values by `TypeId`.
pub trait Config:
    'static + Send + Sync + Clone + Serialize + DeserializeOwned + JsonSchema + Default
{
    /// Section path in the configuration tree, e.g. `"agent.chat"`.
    const KEY: &'static str;
}

/// Deep-merge `overlay` into `base`: maps merge recursively, anything else is replaced.
pub fn merge(base: &mut ConfigValue, overlay: ConfigValue) {
    match (base, overlay) {
        (ConfigValue::Map(base), ConfigValue::Map(over)) => {
            for (key, value) in over {
                if let Some(existing) = base.get_mut(&key) {
                    merge(existing, value);
                } else {
                    base.insert(key, value);
                }
            }
        }
        (this, over) => *this = over,
    }
}

/// Look up a dotted path, e.g. `"agent.chat"`.
pub fn section<'a>(root: &'a ConfigValue, path: &str) -> Option<&'a ConfigValue> {
    path.split('.').try_fold(root, |node, part| match node {
        ConfigValue::Map(map) => map.get(part),
        _ => None,
    })
}

/// Holds the merged configuration tree and hands out typed sections.
#[derive(Default)]
pub struct ConfigManager {
    root: ConfigValue,
    resolved: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl ConfigManager {
    /// An empty manager; every section falls back to its `Default`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a manager over an already-loaded tree (e.g. from one file).
    pub fn from_value(root: ConfigValue) -> Self {
        Self {
            root,
            resolved: HashMap::new(),
        }
    }

    /// Merge another layer over the current tree; later layers win. Clears the typed cache.
    pub fn layer(&mut self, overlay: ConfigValue) {
        merge(&mut self.root, overlay);
        self.resolved.clear();
    }

    /// Deserialize `T`'s section and cache it. A missing section falls back to `T::default()`.
    pub fn get<T: Config>(&mut self) -> Result<T, ConfigError> {
        if let Some(cached) = self.resolved.get(&TypeId::of::<T>()) {
            // the cache is keyed by TypeId, so this downcast cannot fail
            return Ok(cached
                .downcast_ref::<T>()
                .expect("cached value has the requested type")
                .clone());
        }
        let value = match section(&self.root, T::KEY) {
            Some(section) => T::deserialize(section.clone()).map_err(|e| ConfigError::Invalid {
                key: T::KEY,
                message: e.to_string(),
            })?,
            None => T::default(),
        };
        self.resolved.insert(TypeId::of::<T>(), Box::new(value.clone()));
        Ok(value)
    }

    /// JSON Schema for `T`'s section, derived from the same struct serde parses. Returned
    /// as a `ConfigValue` so it can be written out in whatever format the caller wants.
    pub fn schema<T: Config>() -> Result<ConfigValue, ConfigError> {
        Ok(valuetree::to_value(schemars::schema_for!(T))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json; // tests only: stands in for a format adapter's tree

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    #[serde(default, deny_unknown_fields)]
    struct ChatConfig {
        /// Maximum model turns before the agent gives up.
        max_turns: u32,
        model: Option<String>,
        tags: Vec<String>,
        mode: Mode,
        temperature: f64,
        verbose: bool,
    }
    impl Default for ChatConfig {
        fn default() -> Self {
            ChatConfig {
                max_turns: 64,
                model: None,
                tags: vec![],
                mode: Mode::Fast,
                temperature: 0.0,
                verbose: false,
            }
        }
    }
    impl Config for ChatConfig {
        const KEY: &'static str = "agent.chat";
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    enum Mode {
        Fast,
        Custom(u32),
        Named { name: String },
    }

    fn tree(value: serde_json::Value) -> ConfigValue {
        valuetree::to_value(value).unwrap()
    }

    #[test]
    fn missing_section_falls_back_to_default() {
        let mut manager = ConfigManager::new();
        assert_eq!(manager.get::<ChatConfig>().unwrap(), ChatConfig::default());
    }

    #[test]
    fn section_is_deserialized_into_the_module_type() {
        let mut manager = ConfigManager::from_value(tree(json!({
            "agent": { "chat": {
                "max_turns": 8,
                "model": "some/model",
                "tags": ["a", "b"],
                "mode": "Fast",
                "temperature": 0.5,
                "verbose": true
            }}
        })));
        let config = manager.get::<ChatConfig>().unwrap();
        assert_eq!(
            config,
            ChatConfig {
                max_turns: 8,
                model: Some("some/model".into()),
                tags: vec!["a".into(), "b".into()],
                mode: Mode::Fast,
                temperature: 0.5,
                verbose: true,
            }
        );
    }

    #[test]
    fn partial_section_keeps_defaults() {
        let mut manager = ConfigManager::from_value(tree(json!({
            "agent": { "chat": { "max_turns": 3, "model": null } }
        })));
        let config = manager.get::<ChatConfig>().unwrap();
        assert_eq!(config.max_turns, 3);
        assert_eq!(config.model, None);
        assert_eq!(config.tags, Vec::<String>::new());
        assert_eq!(config.mode, Mode::Fast);
    }

    #[test]
    fn enum_variants_round_trip() {
        let original = ChatConfig {
            mode: Mode::Custom(3),
            ..ChatConfig::default()
        };
        let mut manager = ConfigManager::from_value(tree(json!({
            "agent": { "chat": valuetree::to_value(original.clone()).unwrap() }
        })));
        assert_eq!(manager.get::<ChatConfig>().unwrap(), original);

        let mut manager = ConfigManager::from_value(tree(json!({
            "agent": { "chat": { "mode": { "Named": { "name": "x" } } } }
        })));
        assert_eq!(
            manager.get::<ChatConfig>().unwrap().mode,
            Mode::Named { name: "x".into() }
        );
    }

    #[test]
    fn round_trip_through_to_value() {
        let original = ChatConfig {
            max_turns: 12,
            model: Some("m".into()),
            tags: vec!["t".into()],
            mode: Mode::Named { name: "n".into() },
            temperature: -1.25,
            verbose: true,
        };
        let encoded = valuetree::to_value(original.clone()).unwrap();
        let mut manager = ConfigManager::from_value(tree(json!({ "agent": { "chat": encoded } })));
        assert_eq!(manager.get::<ChatConfig>().unwrap(), original);
    }

    #[test]
    fn unknown_field_is_rejected() {
        let mut manager = ConfigManager::from_value(tree(json!({
            "agent": { "chat": { "max_turn": 8 } }
        })));
        let err = manager.get::<ChatConfig>().unwrap_err();
        match &err {
            ConfigError::Invalid { key, message } => {
                assert_eq!(*key, "agent.chat");
                assert!(message.contains("unknown field"), "{message}");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(err.to_string().contains("agent.chat"));
    }

    #[test]
    fn wrong_type_is_rejected() {
        let mut manager = ConfigManager::from_value(tree(json!({
            "agent": { "chat": { "max_turns": "eight" } }
        })));
        let err = manager.get::<ChatConfig>().unwrap_err();
        assert!(matches!(err, ConfigError::Invalid { .. }), "{err:?}");
        assert!(err.to_string().contains("invalid type"), "{err}");
    }

    #[test]
    fn layers_deep_merge_and_invalidate_cache() {
        let mut manager = ConfigManager::from_value(tree(json!({
            "agent": { "chat": { "max_turns": 8, "tags": ["a"], "verbose": true } }
        })));
        assert_eq!(manager.get::<ChatConfig>().unwrap().max_turns, 8);

        manager.layer(tree(json!({
            "agent": { "chat": { "max_turns": 2, "tags": ["b"] } }
        })));
        let config = manager.get::<ChatConfig>().unwrap();
        assert_eq!(config.max_turns, 2);
        assert_eq!(config.tags, vec!["b".to_string()]);
        assert!(config.verbose); // untouched by the overlay
    }

    #[test]
    fn value_conversion_errors_surface_as_config_errors() {
        let mut map = std::collections::BTreeMap::new();
        map.insert(1u32, 2u32);
        let err: ConfigError = valuetree::to_value(map).unwrap_err().into();
        assert!(
            matches!(err, ConfigError::Value(valuetree::Error::Unsupported(_))),
            "{err:?}"
        );
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn schema_is_derived_from_the_same_struct() {
        let schema = ConfigManager::schema::<ChatConfig>().unwrap();
        let schema = match schema {
            ConfigValue::Map(map) => map,
            other => panic!("expected a map, got {}", other.kind()),
        };
        assert_eq!(schema.get("type"), Some(&ConfigValue::String("object".into())));
        let properties = match schema.get("properties") {
            Some(ConfigValue::Map(map)) => map,
            other => panic!("expected properties map, got {other:?}"),
        };
        assert!(properties.contains_key("max_turns"));
        assert_eq!(schema.get("additionalProperties"), Some(&ConfigValue::Bool(false)));
    }
}
