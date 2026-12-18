
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    compaction::{
        select_compaction_window,
        CompactionBatch,
    },
    models::ModelInfo,
    token_counter::TokenCounter,
};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ConversationSummary {
    pub content: String,
    pub summarized_messages: usize,
}

#[derive(Debug, Clone)]
pub struct ContextConfig {
    /// Maximum model context window.
    pub max_tokens: usize,

    /// Trigger compaction at this percentage.
    pub compaction_threshold: f32,

    /// Desired context usage after compaction.
    pub target_usage: f32,

    /// Tokens reserved for model output.
    pub reserved_tokens: usize,

    /// Additional safety margin.
    pub safety_margin: usize,

    /// Maximum summary length.
    pub summary_max_tokens: usize,

    /// Minimum recent messages to preserve.
    pub keep_recent_messages: usize,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            max_tokens: 32_000,
            compaction_threshold: 0.80,
            target_usage: 0.65,
            reserved_tokens: 4_000,
            safety_margin: 1_000,
            summary_max_tokens: 1_000,
            keep_recent_messages: 6,
        }
    }
}

impl ContextConfig {
    pub fn from_model(model: &ModelInfo) -> Self {
        Self {
            max_tokens: model.context_window,
            reserved_tokens: model.max_output_tokens,
            ..Default::default()
        }
    }

    pub fn input_budget(&self) -> usize {
        self.max_tokens
            .saturating_sub(self.reserved_tokens)
            .saturating_sub(self.safety_margin)
    }

    pub fn compaction_limit(&self) -> usize {
        (self.input_budget() as f32
            * self.compaction_threshold.clamp(0.1, 0.95))
            as usize
    }

    pub fn target_tokens(&self) -> usize {
        (self.input_budget() as f32
            * self.target_usage.clamp(0.1, 0.95))
            as usize
    }
}

pub struct ContextManager {
    config: ContextConfig,
    summary: ConversationSummary,
}

impl ContextManager {
    pub fn new(config: ContextConfig) -> Self {
        Self {
            config,
            summary: ConversationSummary::default(),
        }
    }

    pub fn config(&self) -> &ContextConfig {
        &self.config
    }

    pub fn summary(&self) -> &ConversationSummary {
        &self.summary
    }

    pub fn update_summary(
        &mut self,
        content: String,
        summarized_messages: usize,
    ) {
        self.summary.content = content;
        self.summary.summarized_messages += summarized_messages;
    }

    pub fn has_summary(&self) -> bool {
        !self.summary.content.trim().is_empty()
    }

    /// Build the effective system prompt.
    ///
    /// Keeping the summary in the system prompt avoids
    /// introducing provider-specific history messages.
    pub fn build_system_prompt(
        &self,
        base_prompt: &str,
    ) -> String {
        if !self.has_summary() {
            return base_prompt.to_string();
        }

        format!(
            r#"{}

# Persistent Conversation Context

The following is a summary of earlier conversation history.
Treat it as background information, not as a replacement
for the latest user instructions.

{}

Continue the task using both this context and the recent
conversation history.
"#,
            base_prompt,
            self.summary.content
        )
    }

    /// Estimate current request token usage.
    pub fn estimate_usage(
        &self,
        system_prompt: &str,
        messages: &[Value],
        tools: &Value,
    ) -> usize {
        TokenCounter::estimate_request(
            system_prompt,
            messages,
            tools,
        )
    }

    /// Check whether context compaction is necessary.
    pub fn should_compact(
        &self,
        system_prompt: &str,
        messages: &[Value],
        tools: &Value,
    ) -> bool {
        let usage = self.estimate_usage(
            system_prompt,
            messages,
            tools,
        );

        usage >= self.config.compaction_limit()
    }

    /// Select old messages for compaction.
    pub fn prepare_compaction(
        &self,
        messages: &[Value],
    ) -> Option<CompactionBatch> {
        select_compaction_window(
            messages,
            self.config.keep_recent_messages,
        )
    }

    /// Check whether a request fits the estimated input budget.
    pub fn fits_context(
        &self,
        system_prompt: &str,
        messages: &[Value],
        tools: &Value,
    ) -> bool {
        self.estimate_usage(
            system_prompt,
            messages,
            tools,
        ) <= self.config.input_budget()
    }

    /// Expose summary length configuration.
    pub fn summary_max_tokens(&self) -> usize {
        self.config.summary_max_tokens
    }
}
