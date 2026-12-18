
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub provider: String,
    pub name: String,
    pub context_window: usize,
    pub max_output_tokens: usize,
}

impl ModelInfo {
    pub fn new(
        provider: impl Into<String>,
        name: impl Into<String>,
        context_window: usize,
        max_output_tokens: usize,
    ) -> Self {
        Self {
            provider: provider.into(),
            name: name.into(),
            context_window,
            max_output_tokens,
        }
    }
}

/// Resolve model information.
///
/// Unknown models receive a conservative fallback.
/// Prefer user-configured metadata or provider-reported
/// limits over these defaults.
pub fn get_model_info(
    provider: &str,
    model: &str,
) -> ModelInfo {
    let provider = provider.trim().to_lowercase();
    let model_lower = model.trim().to_lowercase();

    match provider.as_str() {
        "google" | "gemini" => {
            let (context, output) = match model_lower.as_str() {
                "gemini-2.5-pro" => (1_000_000, 65_536),
                "gemini-2.5-flash" => (1_000_000, 65_536),

                // Conservative fallback for unknown Gemini models.
                _ => (32_000, 4_096),
            };

            ModelInfo::new(
                provider,
                model,
                context,
                output,
            )
        }

        "ollama" => {
            // Ollama's effective context length depends on
            // the local runtime configuration.
            // Allow this to be overridden by app settings.
            ModelInfo::new(
                provider,
                model,
                32_000,
                4_096,
            )
        }

        _ => ModelInfo::new(
            provider,
            model,
            16_000,
            2_048,
        ),
    }
}
