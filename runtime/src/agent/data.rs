/// Shared context configuration for all providers and models.

/// Maximum context window allocated to the agent.
pub const CONTEXT_WINDOW: usize = 32_000;

/// Start compaction when context usage reaches 80%.
pub const CONTEXT_COMPACTION_THRESHOLD: f32 = 0.80;

/// Target usage after compaction.
pub const CONTEXT_TARGET_USAGE: f32 = 0.65;

/// Reserve tokens for model output.
pub const CONTEXT_RESERVED_TOKENS: usize = 4_000;

/// Additional safety margin.
pub const CONTEXT_SAFETY_MARGIN: usize = 1_000;

/// Maximum summary length.
pub const CONTEXT_SUMMARY_MAX_TOKENS: usize = 1_000;

/// Minimum recent messages to preserve.
pub const CONTEXT_KEEP_RECENT_MESSAGES: usize = 6;
