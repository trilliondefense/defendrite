export interface Conversation {
  id: string;
  title: string;
  chatNumber: number;
  createdAt: number;
  updatedAt: number;
  messages: Message[];
}

export interface Attachment {
  id: string;
  messageId: number;
  name: string;
  path: string;
  size: number;
  mimeType: string | null;
  createdAt: number;
}

export type MessageRole = 'system' | 'user' | 'assistant' | 'tool';

export interface Message {
  id: number | string;
  conversationId: string;
  role: MessageRole;
  content: string;
  toolCalls?: string | null;
  toolCallId?: string | null;
  toolCallName?: string | null;
  toolCallArgs?: Record<string, unknown> | null;
  metadata?: string | null;
  createdAt: number;
  attachments: Attachment[];
}

export interface DraftAttachment {
  id: string;
  messageId: number;
  name: string;
  path: string;
  size: number;
  mimeType: string | null;
}

export interface McpTool {
  server: string;
  name: string;
  description: string;
  input_schema: unknown;
}

export interface PendingToolCall {
  id: string;
  run_id: string;
  step_id: string;

  tool_name: string;
  server_name: string;

  arguments: string;

  status: string;

  retry_safety: string;
  retry_policy: string;

  idempotency_key: string | null;

  lease_owner: string | null;
  lease_expires_at: number | null;

  verification_status: string;

  result: string | null;
  error: string | null;

  attempt_count: number;

  started_at: number | null;
  last_attempt_at: number | null;
  completed_at: number | null;

  created_at: number;
  updated_at: number;
}
export interface GlobalEvidence {
  id: string;
  evidence_type:
    'file' | 'extracted_text' | 'image_analysis' | 'observation' | 'finding' | 'summary' | 'other';

  content_hash: string | null;
  summary: string;
  content_ref: string | null;

  status: 'verified' | 'stale' | 'archived';

  metadata: string | null;

  created_at: number;
  updated_at: number;
}

export interface EvidenceSource {
  id: string;
  evidence_id: string;

  run_id: string | null;
  artifact_id: string | null;

  source_path: string | null;
  source_hash: string | null;

  source_type: 'file' | 'tool_output' | 'agent_finding' | 'manual' | 'other';

  created_at: number;
}
