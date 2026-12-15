//! The catalog of well-known models and their reasoning settings.

use serde_json::{Value, json};

/// How a model's request body switches thinking on or off.
#[derive(Clone, Copy)]
pub(crate) enum ThinkingFormat {
    /// `"thinking": {"type": "enabled"}` or `"disabled"`.
    ThinkingType,
    /// `"enable_thinking": true` or `false`.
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

/// The body key that carries a reasoning effort.
pub(crate) const EFFORT_KEY: &str = "reasoning_effort";

/// A family of models and the reasoning settings Kiri sends them.
pub(crate) struct CatalogEntry {
    ids: &'static [&'static str],
    /// The efforts the model accepts, empty when it has no effort setting.
    pub(crate) efforts: &'static [&'static str],
    /// How the model switches thinking, if it can.
    pub(crate) thinking: Option<ThinkingFormat>,
    /// Whether earlier reasoning goes back to the model with the conversation.
    pub(crate) replays_reasoning: bool,
}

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
