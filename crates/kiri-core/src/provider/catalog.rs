//! The catalog of well-known models and their reasoning settings.

use serde_json::{Map, Value, json};

use crate::env::ConfigError;

/// How a model's request body switches thinking on or off.
#[derive(Clone, Copy)]
pub(crate) enum ThinkingFormat {
    ThinkingType,
    EnableThinking,
}

impl ThinkingFormat {
    /// The body key and value that set thinking.
    pub(crate) fn body_entry(self, enabled: bool) -> (&'static str, Value) {
        match self {
            Self::ThinkingType => {
                let kind = if enabled { "enabled" } else { "disabled" };
                ("thinking", json!({"type": kind}))
            }
            Self::EnableThinking => ("enable_thinking", json!(enabled)),
        }
    }
}

/// A family of models and the reasoning settings Kiri sends them.
pub(crate) struct CatalogEntry {
    ids: &'static [&'static str],
    pub(crate) efforts: &'static [&'static str],
    pub(crate) thinking: Option<ThinkingFormat>,
    pub(crate) replays_reasoning: bool,
}

const EFFORT_KEY: &str = "reasoning_effort";

static CATALOG: [CatalogEntry; 5] = [
    CatalogEntry {
        ids: &["deepseek-v4-pro", "deepseek-flash"],
        efforts: &["low", "high", "max"],
        thinking: Some(ThinkingFormat::ThinkingType),
        replays_reasoning: true,
    },
    CatalogEntry {
        ids: &["kimi-k3.1-pro"],
        efforts: &["low", "high", "max"],
        thinking: None,
        replays_reasoning: true,
    },
    CatalogEntry {
        ids: &["glm-5.3", "glm-5.3-flash"],
        efforts: &["low", "high", "max"],
        thinking: None,
        replays_reasoning: true,
    },
    CatalogEntry {
        ids: &["qwen3.8-max", "qwen3.8-flash"],
        efforts: &[],
        thinking: Some(ThinkingFormat::EnableThinking),
        replays_reasoning: false,
    },
    CatalogEntry {
        ids: &["gemini-4-argon", "gemini-3.8-flash"],
        efforts: &["low", "medium", "high"],
        thinking: None,
        replays_reasoning: false,
    },
];

/// The catalog entry of a model, matched by its exact ID.
pub(crate) fn find(model: &str) -> Option<&'static CatalogEntry> {
    CATALOG.iter().find(|entry| entry.ids.contains(&model))
}

/// The body entries the catalog sends for the effort and thinking settings, and whether the model's reasoning is
/// replayed.
pub(crate) fn settings(
    model: &str,
    effort: Option<String>,
    thinking: Option<bool>,
) -> Result<(Map<String, Value>, bool), ConfigError> {
    let Some(entry) = find(model) else {
        if effort.is_some() || thinking.is_some() {
            return Err(ConfigError::NotInCatalog(model.to_owned()));
        }
        return Ok((Map::new(), false));
    };
    let mut settings = Map::new();
    if let Some(effort) = effort {
        if entry.efforts.is_empty() {
            return Err(ConfigError::NoEffortSetting(model.to_owned()));
        }
        if !entry.efforts.contains(&effort.as_str()) {
            return Err(ConfigError::UnacceptedEffort {
                model: model.to_owned(),
                accepted: entry.efforts.join(", "),
                got: effort,
            });
        }
        settings.insert(EFFORT_KEY.to_owned(), Value::String(effort));
    }
    if let Some(enabled) = thinking {
        let Some(format) = entry.thinking else {
            return Err(ConfigError::NoThinkingSwitch(model.to_owned()));
        };
        let (key, value) = format.body_entry(enabled);
        settings.insert(key.to_owned(), value);
    }
    Ok((settings, entry.replays_reasoning))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_matches_only_by_its_exact_id() {
        assert!(find("glm-5.3").is_some());
        assert!(find("GLM-5.3").is_none());
        assert!(find("z-ai/glm-5.3").is_none());
    }
}
