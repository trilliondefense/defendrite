
use serde_json::Value;

/// Approximate token counter.
///
/// This is a heuristic, NOT an exact tokenizer.
/// JSON, code, non-English text and tool schemas can
/// have significantly different token densities.
pub struct TokenCounter;

impl TokenCounter {
    /// Estimate tokens from text.
    pub fn estimate_text(text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }

        // Rough estimate: 1 token per 3 characters.
        // Slightly more conservative than the common
        // 4-character approximation.
        (text.len() + 2) / 3
    }

    /// Estimate tokens from JSON.
    pub fn estimate_json(value: &Value) -> usize {
        Self::estimate_text(&value.to_string())
    }

    /// Estimate tokens across conversation history.
    pub fn estimate_messages(messages: &[Value]) -> usize {
        let content_tokens: usize = messages
            .iter()
            .map(Self::estimate_json)
            .sum();

        // Account for message boundaries and role metadata.
        content_tokens + messages.len() * 4
    }

    /// Estimate the complete request budget.
    pub fn estimate_request(
        system_prompt: &str,
        messages: &[Value],
        tools: &Value,
    ) -> usize {
        Self::estimate_text(system_prompt)
            + Self::estimate_messages(messages)
            + Self::estimate_json(tools)
    }
}
