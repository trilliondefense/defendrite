use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub chat_number: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i64,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub created_at: i64,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub message_id: i64,
    pub name: String,
    pub path: String,
    pub size: i64,
    pub mime_type: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Log {
    pub id: i64,
    pub timestamp: String,
    pub level: String,
    pub source: String,
    pub message: String,
    pub details: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AgentRun {
    pub id: String,
    pub conversation_id: String,
    pub parent_run_id: Option<String>,

    pub trigger_type: String,
    pub status: String,

    pub provider: String,
    pub model: String,

    pub input_message_id: Option<i64>,

    pub current_step: i64,
    pub checkpoint_step_id: Option<String>,

    pub resume_count: i64,
    pub cancel_requested: bool,

    pub execution_context: Option<String>,
    pub error: Option<String>,

    pub started_at: Option<i64>,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AgentStep {
    pub id: String,
    pub run_id: String,

    pub sequence_number: i64,
    pub step_type: String,
    pub status: String,

    pub input: Option<String>,
    pub output: Option<String>,

    pub retry_count: i64,
    pub idempotency_key: Option<String>,

    pub error: Option<String>,
    pub metadata: Option<String>,

    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,

    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RunArtifact {
    pub id: String,
    pub run_id: String,
    pub tool_call_id: Option<String>,

    pub artifact_type: String,
    pub operation: String,

    pub artifact_path: Option<String>,
    pub content_hash: Option<String>,
    pub size_bytes: Option<i64>,

    pub verification_status: String,
    pub metadata: Option<String>,

    pub created_at: i64,
    pub verified_at: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PendingToolCall {
    pub id: String,

    pub run_id: String,
    pub step_id: String,

    pub tool_name: String,
    pub server_name: String,

    pub arguments: String,

    pub status: String,

    pub retry_safety: String,
    pub retry_policy: String,

    pub idempotency_key: Option<String>,

    pub lease_owner: Option<String>,
    pub lease_expires_at: Option<i64>,

    pub verification_status: String,

    pub result: Option<String>,
    pub error: Option<String>,

    pub attempt_count: i64,

    pub started_at: Option<i64>,
    pub last_attempt_at: Option<i64>,
    pub completed_at: Option<i64>,

    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolCacheEntry {
    pub cache_key: String,
    pub server_name: String,
    pub tool_name: String,
    pub canonical_args: String,
    pub args_hash: String,
    pub input_fingerprint: String,
    pub tool_version: Option<String>,
    pub processor_version: Option<String>,
    pub output: Option<String>,
    pub output_blob_path: Option<String>,
    pub output_hash: Option<String>,
    pub created_at: i64,
    pub last_accessed_at: i64,
    pub expires_at: Option<i64>,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GlobalEvidence {
    pub id: String,
    pub evidence_type: String,
    pub content_hash: Option<String>,
    pub summary: String,
    pub content_ref: Option<String>,
    pub status: String,
    pub metadata: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EvidenceSource {
    pub id: String,
    pub evidence_id: String,
    pub message_id: i64,
    pub run_id: Option<String>,
    pub attachment_id: Option<String>,
    pub source_path: Option<String>,
    pub source_hash: Option<String>,
    pub source_type: String,
    pub created_at: i64,
}
