use rusqlite::{params, Connection};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::storage::models::{AgentRun, AgentStep,GlobalEvidence,EvidenceSource, PendingToolCall, RunArtifact, ToolCacheEntry};

use super::models::{Attachment, Conversation, Log, Message};

pub fn current_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn open_db(path: &Path, key: &str) -> rusqlite::Result<Connection> {
    let mut conn = Connection::open(path)?;

    // Configure SQLCipher before accessing database tables.
    conn.pragma_update(None, "key", key)?;

    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;

    // Create conversations table.
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS conversations (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            chat_number INTEGER NOT NULL UNIQUE,
            
            context_summary TEXT NOT NULL DEFAULT '',
            summarized_messages INTEGER NOT NULL DEFAULT 0,
            
            status TEXT NOT NULL DEFAULT 'idle'
            CHECK (status IN ('idle', 'running', 'interrupted')),
            workspace_path TEXT,
            active_run_id TEXT,

            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        ",
    )?;
    conn.execute_batch(
        "
       CREATE INDEX IF NOT EXISTS idx_conversations_status
        ON conversations(status);
       CREATE INDEX IF NOT EXISTS idx_conversations_active_run
                ON conversations(active_run_id);

        ",
    )?;

    // Create messages table.
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            conversation_id TEXT NOT NULL,
            role TEXT NOT NULL
                CHECK (role IN ('system', 'user', 'assistant', 'tool')),
            content TEXT NOT NULL,

            tool_calls TEXT,
            tool_call_id TEXT,
            metadata TEXT,

            created_at INTEGER NOT NULL DEFAULT 0,

            FOREIGN KEY (conversation_id)
                REFERENCES conversations(id)
                ON DELETE CASCADE
        );
        ",
    )?;
    conn.execute_batch(
        "    
        CREATE INDEX IF NOT EXISTS idx_messages_conversation
            ON messages(conversation_id, id);

        CREATE INDEX IF NOT EXISTS idx_messages_tool_call
            ON messages(tool_call_id);
        ",
    )?;

    conn.execute_batch(
        "
    CREATE TABLE IF NOT EXISTS agent_runs (
        id TEXT PRIMARY KEY,

        conversation_id TEXT NOT NULL,

        parent_run_id TEXT,

        trigger_type TEXT NOT NULL DEFAULT 'chat'
            CHECK (
                trigger_type IN (
                    'chat',
                    'playbook',
                    'resume'
                )
            ),

        status TEXT NOT NULL DEFAULT 'queued'
            CHECK (
                status IN (
                    'queued',
                    'running',
                    'waiting_for_tool',
                    'interrupted',
                    'needs_attention',
                    'failed',
                    'completed',
                    'cancelled'
                )
            ),

        provider TEXT NOT NULL,
        model TEXT NOT NULL,

        input_message_id INTEGER,

        current_step INTEGER NOT NULL DEFAULT 0,

        checkpoint_step_id TEXT,

        resume_count INTEGER NOT NULL DEFAULT 0,

        cancel_requested INTEGER NOT NULL DEFAULT 0
            CHECK (cancel_requested IN (0, 1)),

        execution_context TEXT,

        error TEXT,

        started_at INTEGER,
        updated_at INTEGER NOT NULL,
        completed_at INTEGER,

        created_at INTEGER NOT NULL,

        FOREIGN KEY (conversation_id)
            REFERENCES conversations(id)
            ON DELETE CASCADE,

        FOREIGN KEY (parent_run_id)
            REFERENCES agent_runs(id)
            ON DELETE SET NULL,

        FOREIGN KEY (input_message_id)
            REFERENCES messages(id)
            ON DELETE SET NULL
    );

    CREATE INDEX IF NOT EXISTS idx_agent_runs_conversation
        ON agent_runs(conversation_id);

    CREATE INDEX IF NOT EXISTS idx_agent_runs_status
        ON agent_runs(status);

    CREATE INDEX IF NOT EXISTS idx_agent_runs_created
        ON agent_runs(created_at);

    CREATE INDEX IF NOT EXISTS idx_agent_runs_parent
        ON agent_runs(parent_run_id);

    CREATE INDEX IF NOT EXISTS idx_agent_runs_checkpoint
        ON agent_runs(checkpoint_step_id);
    ",
    )?;

    conn.execute_batch(
        "
    CREATE TABLE IF NOT EXISTS agent_steps (
        id TEXT PRIMARY KEY,

        run_id TEXT NOT NULL,

        sequence_number INTEGER NOT NULL,

        step_type TEXT NOT NULL
            CHECK (
                step_type IN (
                    'llm_request',
                    'assistant_response',
                    'tool_call',
                    'tool_result',
                    'context_compaction'
                )
            ),

        status TEXT NOT NULL DEFAULT 'pending'
            CHECK (
                status IN (
                    'pending',
                    'running',
                    'completed',
                    'interrupted',
                    'failed'
                )
            ),

        input TEXT,
        output TEXT,

        retry_count INTEGER NOT NULL DEFAULT 0,

        idempotency_key TEXT,

        error TEXT,

        metadata TEXT,

        started_at INTEGER,
        completed_at INTEGER,

        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,

        FOREIGN KEY (run_id)
            REFERENCES agent_runs(id)
            ON DELETE CASCADE,

        UNIQUE (run_id, sequence_number)
    );

    CREATE INDEX IF NOT EXISTS idx_agent_steps_run
        ON agent_steps(run_id, sequence_number);

    CREATE INDEX IF NOT EXISTS idx_agent_steps_status
        ON agent_steps(status);

    CREATE INDEX IF NOT EXISTS idx_agent_steps_idempotency
        ON agent_steps(run_id, idempotency_key);
    ",
    )?;

    conn.execute_batch(
        "
    CREATE TABLE IF NOT EXISTS pending_tool_calls (
        id TEXT PRIMARY KEY,

        run_id TEXT NOT NULL,
        step_id TEXT NOT NULL,

        tool_name TEXT NOT NULL,
        server_name TEXT NOT NULL,

        arguments TEXT NOT NULL,

        status TEXT NOT NULL DEFAULT 'pending'
            CHECK (
                status IN (
                    'pending',
                    'running',
                    'completed',
                    'failed',
                    'unknown',
                    'skipped'
                )
            ),

        retry_safety TEXT NOT NULL DEFAULT 'requires_confirmation'
            CHECK (
                retry_safety IN (
                    'safe',
                    'requires_confirmation',
                    'unsafe'
                )
            ),

        retry_policy TEXT NOT NULL DEFAULT 'manual'
            CHECK (
                retry_policy IN (
                    'manual',
                    'automatic',
                    'never'
                )
            ),

        idempotency_key TEXT,

        lease_owner TEXT,
        lease_expires_at INTEGER,

        verification_status TEXT NOT NULL DEFAULT 'unverified'
            CHECK (
                verification_status IN (
                    'unverified',
                    'verified',
                    'missing',
                    'modified',
                    'unknown'
                )
            ),

        result TEXT,
        error TEXT,

        attempt_count INTEGER NOT NULL DEFAULT 0,

        started_at INTEGER,
        last_attempt_at INTEGER,
        completed_at INTEGER,

        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,

        FOREIGN KEY (run_id)
            REFERENCES agent_runs(id)
            ON DELETE CASCADE,

        FOREIGN KEY (step_id)
            REFERENCES agent_steps(id)
            ON DELETE CASCADE
    );

    CREATE INDEX IF NOT EXISTS idx_tool_calls_run
        ON pending_tool_calls(run_id);

    CREATE INDEX IF NOT EXISTS idx_tool_calls_status
        ON pending_tool_calls(status);

    CREATE INDEX IF NOT EXISTS idx_tool_calls_step
        ON pending_tool_calls(step_id);

    CREATE INDEX IF NOT EXISTS idx_tool_calls_lease
        ON pending_tool_calls(status, lease_expires_at);

    CREATE INDEX IF NOT EXISTS idx_tool_calls_idempotency
        ON pending_tool_calls(idempotency_key);
    ",
    )?;

    conn.execute_batch(
        "
    CREATE TABLE IF NOT EXISTS tool_cache (
        cache_key TEXT PRIMARY KEY,

        server_name TEXT NOT NULL,
        tool_name TEXT NOT NULL,

        canonical_args TEXT NOT NULL,
        args_hash TEXT NOT NULL,

        input_fingerprint TEXT NOT NULL,

        tool_version TEXT,
        processor_version TEXT,

        output TEXT,
        output_blob_path TEXT,

        output_hash TEXT,

        created_at INTEGER NOT NULL,
        last_accessed_at INTEGER NOT NULL,
        expires_at INTEGER,

        size_bytes INTEGER NOT NULL DEFAULT 0
    );
    ",
    )?;

    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_tool_cache_accessed
        ON tool_cache(last_accessed_at);

        CREATE INDEX IF NOT EXISTS idx_tool_cache_expiry
        ON tool_cache(expires_at);

        CREATE INDEX IF NOT EXISTS idx_tool_cache_input
        ON tool_cache(input_fingerprint);
    ",
    )?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS tool_cache_inputs (
            id TEXT PRIMARY KEY,

            cache_key TEXT NOT NULL,

            input_path TEXT,
            input_hash TEXT NOT NULL,

            input_role TEXT,

            FOREIGN KEY (cache_key)
                REFERENCES tool_cache(cache_key)
                ON DELETE CASCADE
        );

        CREATE INDEX IF NOT EXISTS idx_tool_cache_inputs_hash
        ON tool_cache_inputs(input_hash);
    ",
    )?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS tool_call_attempts (
            id TEXT PRIMARY KEY,

            tool_call_id TEXT NOT NULL,

            attempt_number INTEGER NOT NULL,

            status TEXT NOT NULL DEFAULT 'running'
                CHECK (
                    status IN (
                        'running',
                        'completed',
                        'failed',
                        'unknown',
                        'cancelled'
                    )
                ),

            input_snapshot TEXT,

            result TEXT,
            error TEXT,

            started_at INTEGER NOT NULL,
            completed_at INTEGER,

            created_at INTEGER NOT NULL,

            FOREIGN KEY (tool_call_id)
                REFERENCES pending_tool_calls(id)
                ON DELETE CASCADE,

            UNIQUE (tool_call_id, attempt_number)
        );

        CREATE INDEX IF NOT EXISTS idx_tool_attempts_call
        ON tool_call_attempts(tool_call_id);
    ",
    )?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS run_artifacts (
            id TEXT PRIMARY KEY,

            run_id TEXT NOT NULL,

            tool_call_id TEXT,

            artifact_type TEXT NOT NULL
                CHECK (
                    artifact_type IN (
                        'file',
                        'directory',
                        'report',
                        'finding',
                        'other'
                    )
                ),

            operation TEXT NOT NULL
                CHECK (
                    operation IN (
                        'read',
                        'created',
                        'modified',
                        'deleted'
                    )
                ),

            artifact_path TEXT,

            content_hash TEXT,

            size_bytes INTEGER,

            verification_status TEXT NOT NULL DEFAULT 'unverified'
                CHECK (
                    verification_status IN (
                        'unverified',
                        'verified',
                        'missing',
                        'modified',
                        'stale'
                    )
                ),

            metadata TEXT,

            created_at INTEGER NOT NULL,
            verified_at INTEGER,

            FOREIGN KEY (run_id)
                REFERENCES agent_runs(id)
                ON DELETE CASCADE,

            FOREIGN KEY (tool_call_id)
                REFERENCES pending_tool_calls(id)
                ON DELETE SET NULL
        );

    ",
    )?;

    conn.execute_batch(
        "
        
        CREATE INDEX IF NOT EXISTS idx_run_artifacts_run
           ON run_artifacts(run_id);   

        CREATE INDEX IF NOT EXISTS idx_run_artifacts_hash
          ON run_artifacts(content_hash);

        CREATE INDEX IF NOT EXISTS idx_run_artifacts_tool
           ON run_artifacts(tool_call_id);

        CREATE INDEX IF NOT EXISTS idx_run_artifacts_status
           ON run_artifacts(verification_status);
    ",
    )?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS global_evidence (
            id TEXT PRIMARY KEY,

            evidence_type TEXT NOT NULL
                CHECK (
                    evidence_type IN (
                        'file',
                        'extracted_text',
                        'image_analysis',
                        'observation',
                        'finding',
                        'summary',
                        'other'
                    )
                ),

            content_hash TEXT,

            summary TEXT NOT NULL,

            content_ref TEXT,

            status TEXT NOT NULL DEFAULT 'verified'
                CHECK (
                    status IN (
                        'verified',
                        'stale',
                        'archived'
                    )
                ),

            metadata TEXT,

            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );

    ",
    )?;

    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_global_evidence_hash
        ON global_evidence(content_hash);

        CREATE INDEX IF NOT EXISTS idx_global_evidence_status
        ON global_evidence(status);

        CREATE INDEX IF NOT EXISTS idx_global_evidence_type
        ON global_evidence(evidence_type);
    ",
    )?;

    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS evidence_sources (
            id TEXT PRIMARY KEY,

            evidence_id TEXT NOT NULL,

            run_id TEXT,

            artifact_id TEXT,

            source_path TEXT,

            source_hash TEXT,

            source_type TEXT NOT NULL
                CHECK (
                    source_type IN (
                        'file',
                        'tool_output',
                        'agent_finding',
                        'manual',
                        'other'
                    )
                ),

            created_at INTEGER NOT NULL,

            FOREIGN KEY (evidence_id)
                REFERENCES global_evidence(id)
                ON DELETE CASCADE,

            FOREIGN KEY (run_id)
                REFERENCES agent_runs(id)
                ON DELETE SET NULL,

            FOREIGN KEY (artifact_id)
                REFERENCES run_artifacts(id)
                ON DELETE SET NULL
        );

    ",
    )?;

    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_evidence_sources_evidence
        ON evidence_sources(evidence_id);

        CREATE INDEX IF NOT EXISTS idx_evidence_sources_run
        ON evidence_sources(run_id);

        CREATE INDEX IF NOT EXISTS idx_evidence_sources_hash
        ON evidence_sources(source_hash);
    ",
    )?;

    conn.execute_batch(
        "
    CREATE TABLE IF NOT EXISTS logs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        timestamp TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
        level TEXT NOT NULL,
        source TEXT NOT NULL,
        message TEXT NOT NULL,
        details TEXT
    );

    CREATE INDEX IF NOT EXISTS idx_logs_timestamp
    ON logs(timestamp DESC);
    ",
    )?;

    // Check existing message columns.
    let mut columns = Vec::new();

    {
        let mut stmt = conn.prepare("PRAGMA table_info(messages)")?;

        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;

        for column in rows {
            columns.push(column?);
        }
    }

    let has_conversation_id = columns.iter().any(|c| c == "conversation_id");

    let has_created_at = columns.iter().any(|c| c == "created_at");

    // Migrate legacy messages.
    {
        let tx = conn.transaction()?;

        if !has_conversation_id {
            tx.execute_batch(
                "
                ALTER TABLE messages
                ADD COLUMN conversation_id TEXT
                REFERENCES conversations(id)
                ON DELETE CASCADE;
                ",
            )?;
        }

        if !has_created_at {
            tx.execute_batch(
                "
                ALTER TABLE messages
                ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
                ",
            )?;
        }

        let unassigned_count: i64 = tx.query_row(
            "
            SELECT COUNT(*)
            FROM messages
            WHERE conversation_id IS NULL
            ",
            [],
            |row| row.get(0),
        )?;

        if unassigned_count > 0 {
            let now = current_timestamp();

            let legacy_id = Uuid::new_v4().to_string();

            tx.execute(
                "
                INSERT INTO conversations (
                    id,
                    title,
                    chat_number,
                    created_at,
                    updated_at
                )
                VALUES (?1, 'Chat 001', 1, ?2, ?2)
                ON CONFLICT(chat_number) DO NOTHING
                ",
                params![legacy_id, now],
            )?;

            let conversation_id: String = tx.query_row(
                "
                SELECT id
                FROM conversations
                WHERE chat_number = 1
                ",
                [],
                |row| row.get(0),
            )?;

            tx.execute(
                "
                UPDATE messages
                SET conversation_id = ?1
                WHERE conversation_id IS NULL
                ",
                params![conversation_id],
            )?;

            tx.execute(
                "
                UPDATE messages
                SET created_at = ?1
                WHERE created_at = 0
                ",
                params![now],
            )?;
        }

        tx.commit()?;
    }

    // Message indexes.
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_messages_conversation
        ON messages(conversation_id, id);

        CREATE INDEX IF NOT EXISTS idx_conversations_updated
        ON conversations(updated_at DESC);
        ",
    )?;

    // Create attachments table.
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS message_attachments (
            id TEXT PRIMARY KEY,
            message_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            path TEXT NOT NULL,
            size INTEGER NOT NULL,
            mime_type TEXT,
            created_at INTEGER NOT NULL,

            FOREIGN KEY (message_id)
                REFERENCES messages(id)
                ON DELETE CASCADE
        );

        CREATE INDEX IF NOT EXISTS idx_attachments_message
        ON message_attachments(message_id);
        ",
    )?;

    // Persistent chat numbering sequence.
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS chat_sequence (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            next_number INTEGER NOT NULL
        );

        INSERT OR IGNORE INTO chat_sequence (id, next_number)
        SELECT 1, COALESCE(MAX(chat_number), 0) + 1
        FROM conversations;
        ",
    )?;

    Ok(conn)
}

pub fn save_log(conn: &mut Connection, log: &Log) -> rusqlite::Result<()> {
    conn.execute(
        "
        INSERT INTO logs (
            level,
            source,
            message,
            details
        )
        VALUES (?1, ?2, ?3, ?4)
        ",
        (&log.level, &log.source, &log.message, &log.details),
    )?;

    Ok(())
}
pub fn save_context_summary(
    conn: &Connection,
    conversation_id: &str,
    summary: &str,
    summarized_messages: usize,
) -> rusqlite::Result<()> {
    conn.execute(
        "
        UPDATE conversations
        SET
            context_summary = ?1,
            summarized_messages = ?2,
            updated_at = ?3
        WHERE id = ?4
        ",
        params![
            summary,
            summarized_messages as i64,
            current_timestamp(),
            conversation_id
        ],
    )?;

    Ok(())
}
pub fn get_context_summary(
    conn: &Connection,
    conversation_id: &str,
) -> rusqlite::Result<(String, usize)> {
    conn.query_row(
        "
        SELECT context_summary, summarized_messages
        FROM conversations
        WHERE id = ?1
        ",
        params![conversation_id],
        |row| Ok((row.get(0)?, row.get::<_, i64>(1)? as usize)),
    )
}
pub fn list_logs(conn: &Connection) -> rusqlite::Result<Vec<Log>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id,
            timestamp,
            level,
            source,
            message,
            details
        FROM logs
        ORDER BY timestamp DESC, id DESC
        ",
    )?;

    let logs = stmt
        .query_map([], |row| {
            Ok(Log {
                id: row.get(0)?,
                timestamp: row.get(1)?,
                level: row.get(2)?,
                source: row.get(3)?,
                message: row.get(4)?,
                details: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<Log>>>()?;

    Ok(logs)
}

// Create a new independent conversation.
pub fn create_conversation(conn: &mut Connection) -> rusqlite::Result<Conversation> {
    let tx = conn.transaction()?;

    let chat_number: i64 = tx.query_row(
        "SELECT next_number FROM chat_sequence WHERE id = 1",
        [],
        |row| row.get(0),
    )?;

    tx.execute(
        "
        UPDATE chat_sequence
        SET next_number = next_number + 1
        WHERE id = 1
        ",
        [],
    )?;

    let now = current_timestamp();

    let id = Uuid::new_v4().to_string();

    let title = format!("Chat {:03}", chat_number);

    tx.execute(
        "
        INSERT INTO conversations
            (id, title, chat_number, created_at, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?4)
        ",
        params![id, title, chat_number, now],
    )?;

    tx.commit()?;

    Ok(Conversation {
        id,
        title,
        chat_number,
        created_at: now,
        updated_at: now,
        messages: Vec::new(),
    })
}

// Retrieve all conversations with messages and attachments,
// most recently active first.
pub fn list_conversations(conn: &Connection) -> rusqlite::Result<Vec<Conversation>> {
    let mut stmt = conn.prepare(
        "
        SELECT id, title, chat_number, created_at, updated_at
        FROM conversations
        ORDER BY updated_at DESC, chat_number DESC
        ",
    )?;

    let rows = stmt.query_map([], |row| {
        Ok(Conversation {
            id: row.get(0)?,
            title: row.get(1)?,
            chat_number: row.get(2)?,
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
            messages: Vec::new(),
        })
    })?;

    let mut conversations = Vec::new();

    for row in rows {
        let mut conversation = row?;

        conversation.messages = get_messages(conn, &conversation.id)?;

        conversations.push(conversation);
    }

    Ok(conversations)
}

pub fn list_active_conversations(conn: &Connection) -> rusqlite::Result<Vec<Conversation>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            c.id,
            c.title,
            c.chat_number,
            c.created_at,
            c.updated_at
        FROM conversations c
        INNER JOIN messages m
            ON m.conversation_id = c.id
        GROUP BY c.id
        HAVING COUNT(m.id) > 1
        ORDER BY c.updated_at DESC, c.chat_number DESC
        ",
    )?;

    let rows = stmt.query_map([], |row| {
        Ok(Conversation {
            id: row.get(0)?,
            title: row.get(1)?,
            chat_number: row.get(2)?,
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
            messages: Vec::new(),
        })
    })?;

    let mut conversations = Vec::new();

    for row in rows {
        let mut conversation = row?;

        conversation.messages = get_messages(conn, &conversation.id)?;

        conversations.push(conversation);
    }

    Ok(conversations)
}

// Save one message to a particular conversation.
// pub fn save_message(
//     conn: &mut Connection,
//     conversation_id: &str,
//     role: &str,
//     content: &str,
// ) -> rusqlite::Result<()> {
//     let tx = conn.transaction()?;

//     let now = current_timestamp();

//     tx.execute(
//         "
//         INSERT INTO messages
//             (conversation_id, role, content, created_at)
//         VALUES (?1, ?2, ?3, ?4)
//         ",
//         params![conversation_id, role, content, now],
//     )?;

//     let updated = tx.execute(
//         "
//         UPDATE conversations
//         SET updated_at = ?1
//         WHERE id = ?2
//         ",
//         params![now, conversation_id],
//     )?;

//     if updated == 0 {
//         return Err(rusqlite::Error::QueryReturnedNoRows);
//     }

//     tx.commit()?;

//     Ok(())
// }

// Save the complete user/model exchange atomically.
// pub fn load_history(
//     conn: &Connection,
//     conversation_id: &str,
// ) -> rusqlite::Result<Vec<Message>> {
//     let mut stmt = conn.prepare(
//         "
//         SELECT id, conversation_id, role, content, created_at
//         FROM messages
//         WHERE conversation_id = ?1
//         ORDER BY id ASC
//         ",
//     )?;

//     let rows = stmt.query_map(params![conversation_id], |row| {
//         Ok((
//             row.get::<_, i64>(0)?,
//             row.get::<_, String>(1)?,
//             row.get::<_, String>(2)?,
//             row.get::<_, String>(3)?,
//             row.get::<_, i64>(4)?,
//         ))
//     })?;

//     let mut messages = Vec::new();

//     for row in rows {
//         let (message_id, conversation_id, role, content, created_at) = row?;

//         let mut attachment_stmt = conn.prepare(
//             "
//             SELECT id, message_id, name, path, size, mime_type, created_at
//             FROM message_attachments
//             WHERE message_id = ?1
//             ORDER BY created_at ASC
//             ",
//         )?;

//         let attachment_rows =
//             attachment_stmt.query_map(params![message_id], |row| {
//                 Ok(Attachment {
//                     id: row.get(0)?,
//                     message_id: row.get(1)?,
//                     name: row.get(2)?,
//                     path: row.get(3)?,
//                     size: row.get(4)?,
//                     mime_type: row.get(5)?,
//                     created_at: row.get(6)?,
//                 })
//             })?;

//         let attachments =
//             attachment_rows.collect::<rusqlite::Result<Vec<_>>>()?;

//         messages.push(Message {
//             id: message_id,
//             conversation_id,
//             role,
//             content,
//             created_at,
//             attachments,
//         });
//     }

//     Ok(messages)
// }

pub fn save_message(
    conn: &Connection,
    conversation_id: &str,
    role: &str,
    content: &str,
    tool_calls: Option<&str>,
    tool_call_id: Option<&str>,
) -> rusqlite::Result<i64> {
    conn.execute(
        "
        INSERT INTO messages (
            conversation_id,
            role,
            content,
            tool_calls,
            tool_call_id,
            created_at
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        ",
        params![
            conversation_id,
            role,
            content,
            tool_calls,
            tool_call_id,
            current_timestamp()
        ],
    )?;

    Ok(conn.last_insert_rowid())
}

// pub fn save_exchange(
//     conn: &mut Connection,
//     conversation_id: &str,
//     user_content: &str,
//     model_content: &str,
//     attachments: &[Attachment],
// ) -> rusqlite::Result<()> {
//     let tx = conn.transaction()?;

//     let now = current_timestamp();

//     // Verify that the conversation exists.
//     let exists: bool = tx.query_row(
//         "
//         SELECT EXISTS(
//             SELECT 1
//             FROM conversations
//             WHERE id = ?1
//         )
//         ",
//         params![conversation_id],
//         |row| row.get(0),
//     )?;

//     if !exists {
//         return Err(rusqlite::Error::QueryReturnedNoRows);
//     }

//     // Save user message.
//     tx.execute(
//         "
//         INSERT INTO messages (
//             conversation_id,
//             role,
//             content,
//             created_at
//         )
//         VALUES (?1, 'user', ?2, ?3)
//         ",
//         params![conversation_id, user_content, now],
//     )?;

//     let user_message_id = tx.last_insert_rowid();

//     // Save attachments belonging to the user message.
//     for attachment in attachments {
//         tx.execute(
//             "
//             INSERT INTO message_attachments (
//                 id,
//                 message_id,
//                 name,
//                 path,
//                 size,
//                 mime_type,
//                 created_at
//             )
//             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
//             ",
//             params![
//                 attachment.id,
//                 user_message_id,
//                 attachment.name,
//                 attachment.path,
//                 attachment.size,
//                 attachment.mime_type,
//                 now
//             ],
//         )?;
//     }

//     // Save model response.
//     tx.execute(
//         "
//         INSERT INTO messages (
//             conversation_id,
//             role,
//             content,
//             created_at
//         )
//         VALUES (?1, 'model', ?2, ?3)
//         ",
//         params![conversation_id, model_content, now],
//     )?;

//     // Update conversation activity.
//     tx.execute(
//         "
//         UPDATE conversations
//         SET updated_at = ?1
//         WHERE id = ?2
//         ",
//         params![now, conversation_id],
//     )?;

//     tx.commit()?;

//     Ok(())
// }
pub fn delete_conversation(conn: &Connection, conversation_id: &str) -> rusqlite::Result<()> {
    conn.execute(
        "
        DELETE FROM conversations
        WHERE id = ?1
        ",
        params![conversation_id],
    )?;

    Ok(())
}

/// Deletes all conversations (and cascading messages/attachments)
/// that were last updated before the given Unix timestamp.
pub fn delete_conversations_before(
    conn: &Connection,
    cutoff_timestamp: i64,
) -> rusqlite::Result<()> {
    // Ensure foreign key cascades are active on this connection
    conn.execute("PRAGMA foreign_keys = ON;", [])?;

    conn.execute(
        "
        DELETE FROM conversations
        WHERE updated_at < ?1
        ",
        params![cutoff_timestamp],
    )?;

    Ok(())
}

/// Deletes all logs recorded before the given Unix timestamp (in seconds).
pub fn delete_logs_before(conn: &Connection, cutoff_timestamp: i64) -> rusqlite::Result<()> {
    conn.execute(
        "
        DELETE FROM logs
        WHERE unixepoch(timestamp) < ?1
        ",
        params![cutoff_timestamp],
    )?;

    Ok(())
}

pub fn get_attachments(conn: &Connection, message_id: i64) -> rusqlite::Result<Vec<Attachment>> {
    let mut stmt = conn.prepare(
        "
        SELECT id, message_id, name, path, size, mime_type, created_at
        FROM message_attachments
        WHERE message_id = ?1
        ORDER BY created_at ASC, id ASC
        ",
    )?;

    let rows = stmt.query_map(params![message_id], |row| {
        Ok(Attachment {
            id: row.get(0)?,
            message_id: row.get(1)?,
            name: row.get(2)?,
            path: row.get(3)?,
            size: row.get(4)?,
            mime_type: row.get(5)?,
            created_at: row.get(6)?,
        })
    })?;

    rows.collect()
}

// pub fn get_attachment(
//     conn: &Connection,
//     attachment_id: &str,
// ) -> rusqlite::Result<Attachment> {
//     conn.query_row(
//         "
//         SELECT id, message_id, name, path, size, mime_type, created_at
//         FROM message_attachments
//         WHERE id = ?1
//         ",
//         params![attachment_id],
//         |row| {
//             Ok(Attachment {
//                 id: row.get(0)?,
//                 message_id: row.get(1)?,
//                 name: row.get(2)?,
//                 path: row.get(3)?,
//                 size: row.get(4)?,
//                 mime_type: row.get(5)?,
//                 created_at: row.get(6)?,
//             })
//         },
//     )
// }

// pub fn delete_attachment(
//     conn: &Connection,
//     attachment_id: &str,
// ) -> rusqlite::Result<()> {
//     conn.execute(
//         "
//         DELETE FROM message_attachments
//         WHERE id = ?1
//         ",
//         params![attachment_id],
//     )?;

//     Ok(())
// }

pub fn get_messages(conn: &Connection, conversation_id: &str) -> rusqlite::Result<Vec<Message>> {
    let mut stmt = conn.prepare(
        "
        SELECT id, conversation_id, role, content, created_at
        FROM messages
        WHERE conversation_id = ?1
        ORDER BY id ASC
        ",
    )?;

    let rows = stmt.query_map(params![conversation_id], |row| {
        Ok(Message {
            id: row.get(0)?,
            conversation_id: row.get(1)?,
            role: row.get(2)?,
            content: row.get(3)?,
            created_at: row.get(4)?,
            attachments: Vec::new(),
        })
    })?;

    let mut messages = Vec::new();

    for row in rows {
        let mut message = row?;

        message.attachments = get_attachments(conn, message.id)?;

        messages.push(message);
    }

    Ok(messages)
}

// pub fn get_message(
//     conn: &Connection,
//     message_id: i64,
// ) -> rusqlite::Result<Message> {
//     let mut message = conn.query_row(
//         "
//         SELECT id, conversation_id, role, content, created_at
//         FROM messages
//         WHERE id = ?1
//         ",
//         params![message_id],
//         |row| {
//             Ok(Message {
//                 id: row.get(0)?,
//                 conversation_id: row.get(1)?,
//                 role: row.get(2)?,
//                 content: row.get(3)?,
//                 created_at: row.get(4)?,
//                 attachments: Vec::new(),
//             })
//         },
//     )?;

//     message.attachments = get_attachments(conn, message.id)?;

//     Ok(message)
// }

// pub fn delete_message(
//     conn: &Connection,
//     message_id: i64,
// ) -> rusqlite::Result<()> {
//     conn.execute(
//         "
//         DELETE FROM messages
//         WHERE id = ?1
//         ",
//         params![message_id],
//     )?;

//     Ok(())
// }

pub fn load_history(conn: &Connection, conversation_id: &str) -> rusqlite::Result<Vec<Message>> {
    get_messages(conn, conversation_id)
}

// pub fn add_attachment(
//     conn: &Connection,
//     message_id: i64,
//     attachment: &Attachment,
// ) -> rusqlite::Result<()> {
//     let now = current_timestamp();

//     conn.execute(
//         "
//         INSERT INTO message_attachments
//             (id, message_id, name, path, size, mime_type, created_at)
//         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
//         ",
//         params![
//             attachment.id,
//             message_id,
//             attachment.name,
//             attachment.path,
//             attachment.size,
//             attachment.mime_type,
//             now,
//         ],
//     )?;

//     Ok(())
// }

// pub fn increment_resume_count(conn: &Connection, run_id: &str) -> rusqlite::Result<()> {
//     let affected = conn.execute(
//         "
//         UPDATE agent_runs
//         SET resume_count = resume_count + 1,
//             updated_at = ?1
//         WHERE id = ?2
//         ",
//         params![current_timestamp(), run_id],
//     )?;

//     if affected == 0 {
//         return Err(rusqlite::Error::QueryReturnedNoRows);
//     }

//     Ok(())
// }
pub fn is_cancellation_requested(conn: &Connection, run_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "
        SELECT cancel_requested
        FROM agent_runs
        WHERE id = ?1
        ",
        params![run_id],
        |row| row.get(0),
    )
}

// pub fn update_execution_context(
//     conn: &Connection,
//     run_id: &str,
//     execution_context: &str,
// ) -> rusqlite::Result<()> {
//     let affected = conn.execute(
//         "
//         UPDATE agent_runs
//         SET execution_context = ?1,
//             updated_at = ?2
//         WHERE id = ?3
//         ",
//         params![execution_context, current_timestamp(), run_id],
//     )?;

//     if affected == 0 {
//         return Err(rusqlite::Error::QueryReturnedNoRows);
//     }

//     Ok(())
// }
pub fn complete_run(
    conn: &mut Connection,
    run_id: &str,
    conversation_id: &str,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    let now = current_timestamp();

    let affected = tx.execute(
        "
        UPDATE agent_runs
        SET status = 'completed',
            updated_at = ?1,
            completed_at = ?1
        WHERE id = ?2
          AND conversation_id = ?3
          AND status NOT IN ('completed', 'cancelled', 'failed')
        ",
        params![now, run_id, conversation_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    tx.execute(
        "
        UPDATE conversations
        SET status = 'idle',
            active_run_id = NULL,
            updated_at = ?1
        WHERE id = ?2
          AND active_run_id = ?3
        ",
        params![now, conversation_id, run_id],
    )?;

    tx.commit()?;

    Ok(())
}

pub fn update_run_status(
    conn: &Connection,
    run_id: &str,
    status: &str,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    let now = current_timestamp();

    let affected = conn.execute(
        "
        UPDATE agent_runs
        SET status = ?1,
            error = ?2,
            updated_at = ?3,
            started_at = CASE
                WHEN ?1 = 'running' AND started_at IS NULL
                THEN ?3
                ELSE started_at
            END,
            completed_at = CASE
                WHEN ?1 IN ('completed', 'failed', 'cancelled')
                THEN ?3
                ELSE completed_at
            END
        WHERE id = ?4
        ",
        params![status, error, now, run_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}

pub fn create_agent_step(
    conn: &mut Connection,
    run_id: &str,
    step_type: &str,
    input: Option<&str>,
    metadata: Option<&str>,
) -> rusqlite::Result<String> {
    let tx = conn.transaction()?;

    let sequence: i64 = tx.query_row(
        "
        SELECT COALESCE(MAX(sequence_number), 0) + 1
        FROM agent_steps
        WHERE run_id = ?1
        ",
        params![run_id],
        |row| row.get(0),
    )?;

    let id = uuid::Uuid::new_v4().to_string();
    let now = current_timestamp();

    tx.execute(
        "
        INSERT INTO agent_steps (
            id,
            run_id,
            sequence_number,
            step_type,
            status,
            input,
            metadata,
            created_at,
            updated_at
        )
        VALUES (?1, ?2, ?3, ?4, 'running', ?5, ?6, ?7, ?7)
        ",
        params![id, run_id, sequence, step_type, input, metadata, now],
    )?;

    tx.commit()?;

    Ok(id)
}
pub fn update_agent_step(
    conn: &Connection,
    step_id: &str,
    status: &str,
    output: Option<&str>,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    let now = current_timestamp();

    let affected = conn.execute(
        "
        UPDATE agent_steps
        SET status = ?1,
            output = ?2,
            error = ?3,
            updated_at = ?4,
            completed_at = CASE
                WHEN ?1 IN ('completed', 'failed')
                THEN ?4
                ELSE completed_at
            END
        WHERE id = ?5
        ",
        params![status, output, error, now, step_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}
// pub fn get_incomplete_steps(
//     conn: &Connection,
//     run_id: &str,
// ) -> rusqlite::Result<Vec<(String, String, String)>> {
//     let mut stmt = conn.prepare(
//         "
//         SELECT id, step_type, status
//         FROM agent_steps
//         WHERE run_id = ?1
//           AND status IN ('pending', 'running', 'interrupted')
//         ORDER BY sequence_number ASC
//         ",
//     )?;

//     let rows = stmt.query_map(params![run_id], |row| {
//         Ok((row.get(0)?, row.get(1)?, row.get(2)?))
//     })?;

//     rows.collect()
// }

pub fn create_pending_tool_call(
    conn: &Connection,
    id: &str,
    run_id: &str,
    step_id: &str,
    tool_name: &str,
    server_name: &str,
    arguments: &str,
    idempotency_key: Option<&str>,
) -> rusqlite::Result<()> {
    let now = current_timestamp();

    conn.execute(
        "
        INSERT INTO pending_tool_calls (
            id,
            run_id,
            step_id,
            tool_name,
            server_name,
            arguments,
            status,
            retry_safety,
            retry_policy,
            idempotency_key,
            created_at,
            updated_at
        )
        VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6,
            'pending',
            'requires_confirmation',
            'manual',
            ?7, ?8, ?8
        )
        ",
        params![
            id,
            run_id,
            step_id,
            tool_name,
            server_name,
            arguments,
            idempotency_key,
            now
        ],
    )?;

    Ok(())
}
pub fn update_pending_tool_call(
    conn: &Connection,
    tool_call_id: &str,
    status: &str,
    result: Option<&str>,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    let now = current_timestamp();

    let affected = conn.execute(
        "
        UPDATE pending_tool_calls
        SET status = ?1,
            result = ?2,
            error = ?3,
            updated_at = ?4,
            completed_at = CASE
                WHEN ?1 IN ('completed', 'failed', 'skipped')
                THEN ?4
                ELSE completed_at
            END
        WHERE id = ?5
        ",
        params![status, result, error, now, tool_call_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}
// pub fn get_unresolved_tool_calls(
//     conn: &Connection,
//     run_id: &str,
// ) -> rusqlite::Result<Vec<(String, String, String, String, String)>> {
//     let mut stmt = conn.prepare(
//         "
//         SELECT
//             id,
//             tool_name,
//             server_name,
//             arguments,
//             status
//         FROM pending_tool_calls
//         WHERE run_id = ?1
//           AND status IN ('pending', 'running', 'unknown')
//         ORDER BY created_at ASC
//         ",
//     )?;

//     let rows = stmt.query_map(params![run_id], |row| {
//         Ok((
//             row.get(0)?,
//             row.get(1)?,
//             row.get(2)?,
//             row.get(3)?,
//             row.get(4)?,
//         ))
//     })?;

//     rows.collect()
// }

pub fn create_tool_call_attempt(
    conn: &Connection,
    attempt_id: &str,
    tool_call_id: &str,
    attempt_number: i64,
    input_snapshot: &str,
) -> rusqlite::Result<()> {
    let now = current_timestamp();

    conn.execute(
        "
        INSERT INTO tool_call_attempts (
            id,
            tool_call_id,
            attempt_number,
            status,
            input_snapshot,
            started_at,
            created_at
        )
        VALUES (?1, ?2, ?3, 'running', ?4, ?5, ?5)
        ",
        params![
            attempt_id,
            tool_call_id,
            attempt_number,
            input_snapshot,
            now
        ],
    )?;

    Ok(())
}
use rusqlite::OptionalExtension;
pub fn get_latest_unfinished_tool_attempt(
    conn: &Connection,
    tool_call_id: &str,
) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "
        SELECT id
        FROM tool_call_attempts
        WHERE tool_call_id = ?1
          AND status = 'running'
        ORDER BY attempt_number DESC
        LIMIT 1
        ",
        params![tool_call_id],
        |row| row.get(0),
    )
    .optional()
}
pub fn finish_tool_call_attempt(
    conn: &Connection,
    attempt_id: &str,
    status: &str,
    result: Option<&str>,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    let now = current_timestamp();

    let affected = conn.execute(
        "
        UPDATE tool_call_attempts
        SET status = ?1,
            result = ?2,
            error = ?3,
            completed_at = ?4
        WHERE id = ?5
          AND status = 'running'
        ",
        params![status, result, error, now, attempt_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}
pub fn create_run(
    conn: &mut Connection,
    run_id: &str,
    conversation_id: &str,
    trigger_type: &str,
    provider: &str,
    model: &str,
    parent_run_id: Option<&str>,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;

    let now = current_timestamp();

    tx.execute(
        "
        INSERT INTO agent_runs (
            id,
            conversation_id,
            parent_run_id,
            trigger_type,
            status,
            provider,
            model,
            created_at,
            updated_at
        )
        VALUES (?1, ?2, ?3, ?4, 'queued', ?5, ?6, ?7, ?7)
        ",
        params![
            run_id,
            conversation_id,
            parent_run_id,
            trigger_type,
            provider,
            model,
            now,
        ],
    )?;

    tx.commit()?;

    Ok(())
}
pub fn set_input_message(conn: &Connection, run_id: &str, message_id: i64) -> rusqlite::Result<()> {
    let affected = conn.execute(
        "
        UPDATE agent_runs
        SET input_message_id = ?1,
            updated_at = ?2
        WHERE id = ?3
        ",
        params![message_id, current_timestamp(), run_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}
pub fn save_message_attachments(
    conn: &Connection,
    message_id: i64,
    attachments: &[Attachment],
) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;

    let now = crate::storage::current_timestamp();

    for attachment in attachments {
        tx.execute(
            "
            INSERT INTO message_attachments (
                id,
                message_id,
                name,
                path,
                size,
                mime_type,
                created_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ",
            params![
                attachment.id,
                message_id,
                attachment.name,
                attachment.path,
                attachment.size,
                attachment.mime_type,
                now,
            ],
        )?;
    }

    tx.commit()?;

    Ok(())
}

// Eventually combine create_run(), save_message(), save_message_attachments(), and set_input_message() into one transaction. This prevents a crash from leaving a run without its input message or vice versa.

pub fn list_agent_runs(
    conn: &Connection,
    conversation_id: &str,
) -> rusqlite::Result<Vec<AgentRun>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id, conversation_id, parent_run_id,
            trigger_type, status,
            provider, model, input_message_id,
            current_step, checkpoint_step_id,
            resume_count, cancel_requested,
            execution_context, error,
            started_at, updated_at, completed_at, created_at
        FROM agent_runs
        WHERE conversation_id = ?1
        ORDER BY created_at DESC
        ",
    )?;

    let rows = stmt.query_map([conversation_id], |row| {
        Ok(AgentRun {
            id: row.get(0)?,
            conversation_id: row.get(1)?,
            parent_run_id: row.get(2)?,
            trigger_type: row.get(3)?,
            status: row.get(4)?,
            provider: row.get(5)?,
            model: row.get(6)?,
            input_message_id: row.get(7)?,
            current_step: row.get(8)?,
            checkpoint_step_id: row.get(9)?,
            resume_count: row.get(10)?,
            cancel_requested: row.get(11)?,
            execution_context: row.get(12)?,
            error: row.get(13)?,
            started_at: row.get(14)?,
            updated_at: row.get(15)?,
            completed_at: row.get(16)?,
            created_at: row.get(17)?,
        })
    })?;

    rows.collect()
}

pub fn get_agent_run(conn: &Connection, run_id: &str) -> rusqlite::Result<AgentRun> {
    conn.query_row(
        "
        SELECT
            id, conversation_id, parent_run_id,
            trigger_type, status,
            provider, model, input_message_id,
            current_step, checkpoint_step_id,
            resume_count, cancel_requested,
            execution_context, error,
            started_at, updated_at, completed_at, created_at
        FROM agent_runs
        WHERE id = ?1
        ",
        [run_id],
        |row| {
            Ok(AgentRun {
                id: row.get(0)?,
                conversation_id: row.get(1)?,
                parent_run_id: row.get(2)?,
                trigger_type: row.get(3)?,
                status: row.get(4)?,
                provider: row.get(5)?,
                model: row.get(6)?,
                input_message_id: row.get(7)?,
                current_step: row.get(8)?,
                checkpoint_step_id: row.get(9)?,
                resume_count: row.get(10)?,
                cancel_requested: row.get(11)?,
                execution_context: row.get(12)?,
                error: row.get(13)?,
                started_at: row.get(14)?,
                updated_at: row.get(15)?,
                completed_at: row.get(16)?,
                created_at: row.get(17)?,
            })
        },
    )
}

pub fn list_interrupted_runs(conn: &Connection) -> rusqlite::Result<Vec<AgentRun>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id, conversation_id, parent_run_id,
            trigger_type, status,
            provider, model, input_message_id,
            current_step, checkpoint_step_id,
            resume_count, cancel_requested,
            execution_context, error,
            started_at, updated_at, completed_at, created_at
        FROM agent_runs
        WHERE status IN ('interrupted', 'needs_attention')
        ORDER BY updated_at DESC
        ",
    )?;

    let rows = stmt.query_map([], |row| {
        Ok(AgentRun {
            id: row.get(0)?,
            conversation_id: row.get(1)?,
            parent_run_id: row.get(2)?,
            trigger_type: row.get(3)?,
            status: row.get(4)?,
            provider: row.get(5)?,
            model: row.get(6)?,
            input_message_id: row.get(7)?,
            current_step: row.get(8)?,
            checkpoint_step_id: row.get(9)?,
            resume_count: row.get(10)?,
            cancel_requested: row.get(11)?,
            execution_context: row.get(12)?,
            error: row.get(13)?,
            started_at: row.get(14)?,
            updated_at: row.get(15)?,
            completed_at: row.get(16)?,
            created_at: row.get(17)?,
        })
    })?;

    rows.collect()
}

pub fn request_run_cancellation(conn: &Connection, run_id: &str) -> rusqlite::Result<()> {
    let affected = conn.execute(
        "
        UPDATE agent_runs
        SET
            cancel_requested = 1,
            updated_at = ?1
        WHERE id = ?2
          AND status IN (
              'queued',
              'running',
              'waiting_for_tool',
              'needs_attention'
          )
        ",
        params![current_timestamp(), run_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}

pub fn get_agent_steps(conn: &Connection, run_id: &str) -> rusqlite::Result<Vec<AgentStep>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id, run_id, sequence_number,
            step_type, status,
            input, output,
            retry_count, idempotency_key,
            error, metadata,
            started_at, completed_at,
            created_at, updated_at
        FROM agent_steps
        WHERE run_id = ?1
        ORDER BY sequence_number ASC
        ",
    )?;

    let rows = stmt.query_map([run_id], |row| {
        Ok(AgentStep {
            id: row.get(0)?,
            run_id: row.get(1)?,
            sequence_number: row.get(2)?,
            step_type: row.get(3)?,
            status: row.get(4)?,
            input: row.get(5)?,
            output: row.get(6)?,
            retry_count: row.get(7)?,
            idempotency_key: row.get(8)?,
            error: row.get(9)?,
            metadata: row.get(10)?,
            started_at: row.get(11)?,
            completed_at: row.get(12)?,
            created_at: row.get(13)?,
            updated_at: row.get(14)?,
        })
    })?;

    rows.collect()
}

pub fn get_pending_tool_calls(
    conn: &Connection,
    run_id: &str,
) -> rusqlite::Result<Vec<PendingToolCall>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id, run_id, step_id,
            tool_name, server_name,
            arguments, status,
            retry_safety, retry_policy,
            idempotency_key,
            lease_owner, lease_expires_at,
            verification_status,
            result, error,
            attempt_count,
            started_at, last_attempt_at, completed_at,
            created_at, updated_at
        FROM pending_tool_calls
        WHERE run_id = ?1
          AND status IN ('pending', 'running', 'failed', 'unknown')
        ORDER BY created_at ASC
        ",
    )?;

    let rows = stmt.query_map([run_id], |row| {
        Ok(PendingToolCall {
            id: row.get(0)?,
            run_id: row.get(1)?,
            step_id: row.get(2)?,
            tool_name: row.get(3)?,
            server_name: row.get(4)?,
            arguments: row.get(5)?,
            status: row.get(6)?,
            retry_safety: row.get(7)?,
            retry_policy: row.get(8)?,
            idempotency_key: row.get(9)?,
            lease_owner: row.get(10)?,
            lease_expires_at: row.get(11)?,
            verification_status: row.get(12)?,
            result: row.get(13)?,
            error: row.get(14)?,
            attempt_count: row.get(15)?,
            started_at: row.get(16)?,
            last_attempt_at: row.get(17)?,
            completed_at: row.get(18)?,
            created_at: row.get(19)?,
            updated_at: row.get(20)?,
        })
    })?;

    rows.collect()
}

pub fn retry_pending_tool(
    conn: &Connection,
    tool_call_id: &str,
    confirmed: bool,
) -> rusqlite::Result<()> {
    let (status, retry_safety, retry_policy, verification_status): (
        String,
        String,
        String,
        String,
    ) = conn.query_row(
        "
        SELECT status, retry_safety, retry_policy, verification_status
        FROM pending_tool_calls
        WHERE id = ?1
        ",
        [tool_call_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;

    if status != "failed" && status != "unknown" {
        return Err(rusqlite::Error::InvalidQuery);
    }

    if retry_policy == "never" || retry_safety == "unsafe" {
        return Err(rusqlite::Error::InvalidQuery);
    }

    if retry_safety == "requires_confirmation" && !confirmed {
        return Err(rusqlite::Error::InvalidQuery);
    }

    // An unknown outcome must be verified before retrying,
    // otherwise the original operation could execute twice.
    if status == "unknown" && verification_status != "missing" {
        return Err(rusqlite::Error::InvalidQuery);
    }

    let affected = conn.execute(
        "
        UPDATE pending_tool_calls
        SET
            status = 'pending',
            error = NULL,
            lease_owner = NULL,
            lease_expires_at = NULL,
            updated_at = CAST(strftime('%s', 'now') AS INTEGER)
        WHERE id = ?1
          AND status IN ('failed', 'unknown')
        ",
        [tool_call_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}

pub fn skip_pending_tool(conn: &Connection, tool_call_id: &str) -> rusqlite::Result<()> {
    let affected = conn.execute(
        "
        UPDATE pending_tool_calls
        SET
            status = 'skipped',
            lease_owner = NULL,
            lease_expires_at = NULL,
            updated_at = CAST(strftime('%s', 'now') AS INTEGER)
        WHERE id = ?1
          AND status IN ('pending', 'failed', 'unknown')
        ",
        [tool_call_id],
    )?;

    if affected == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(())
}

pub fn get_run_artifacts(conn: &Connection, run_id: &str) -> rusqlite::Result<Vec<RunArtifact>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id, run_id, tool_call_id,
            artifact_type, operation,
            artifact_path, content_hash, size_bytes,
            verification_status, metadata,
            created_at, verified_at
        FROM run_artifacts
        WHERE run_id = ?1
        ORDER BY created_at ASC
        ",
    )?;

    let rows = stmt.query_map([run_id], |row| {
        Ok(RunArtifact {
            id: row.get(0)?,
            run_id: row.get(1)?,
            tool_call_id: row.get(2)?,
            artifact_type: row.get(3)?,
            operation: row.get(4)?,
            artifact_path: row.get(5)?,
            content_hash: row.get(6)?,
            size_bytes: row.get(7)?,
            verification_status: row.get(8)?,
            metadata: row.get(9)?,
            created_at: row.get(10)?,
            verified_at: row.get(11)?,
        })
    })?;

    rows.collect()
}

pub fn create_run_artifact(
    conn: &Connection,
    artifact: &RunArtifact,
) -> rusqlite::Result<()> {
    conn.execute(
        "
        INSERT INTO run_artifacts (
            id, run_id, tool_call_id,
            artifact_type, operation,
            artifact_path, content_hash, size_bytes,
            verification_status, metadata,
            created_at, verified_at
        )
        VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6,
            ?7, ?8, ?9, ?10, ?11, ?12
        )
        ",
        rusqlite::params![
            artifact.id,
            artifact.run_id,
            artifact.tool_call_id,
            artifact.artifact_type,
            artifact.operation,
            artifact.artifact_path,
            artifact.content_hash,
            artifact.size_bytes,
            artifact.verification_status,
            artifact.metadata,
            artifact.created_at,
            artifact.verified_at,
        ],
    )?;

    Ok(())
}
pub fn update_run_artifact_verification(
    conn: &Connection,
    artifact_id: &str,
    status: &str,
    verified_at: Option<i64>,
) -> rusqlite::Result<()> {
    conn.execute(
        "
        UPDATE run_artifacts
        SET verification_status = ?1,
            verified_at = ?2
        WHERE id = ?3
        ",
        rusqlite::params![status, verified_at, artifact_id],
    )?;

    Ok(())
}

pub fn get_global_evidence(
    conn: &Connection,
    evidence_id: &str,
) -> rusqlite::Result<Option<GlobalEvidence>> {
    conn.query_row(
        "
        SELECT
            id, evidence_type, content_hash,
            summary, content_ref, status,
            metadata, created_at, updated_at
        FROM global_evidence
        WHERE id = ?1
        ",
        [evidence_id],
        |row| {
            Ok(GlobalEvidence {
                id: row.get(0)?,
                evidence_type: row.get(1)?,
                content_hash: row.get(2)?,
                summary: row.get(3)?,
                content_ref: row.get(4)?,
                status: row.get(5)?,
                metadata: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    )
    .optional()
}
pub fn get_global_evidence_by_hash(
    conn: &Connection,
    content_hash: &str,
) -> rusqlite::Result<Option<GlobalEvidence>> {
    conn.query_row(
        "
        SELECT
            id, evidence_type, content_hash,
            summary, content_ref, status,
            metadata, created_at, updated_at
        FROM global_evidence
        WHERE content_hash = ?1
          AND status = 'verified'
        ORDER BY updated_at DESC
        LIMIT 1
        ",
        [content_hash],
        |row| {
            Ok(GlobalEvidence {
                id: row.get(0)?,
                evidence_type: row.get(1)?,
                content_hash: row.get(2)?,
                summary: row.get(3)?,
                content_ref: row.get(4)?,
                status: row.get(5)?,
                metadata: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    )
    .optional()
}
pub fn create_global_evidence(
    conn: &Connection,
    evidence: &GlobalEvidence,
) -> rusqlite::Result<()> {
    conn.execute(
        "
        INSERT INTO global_evidence (
            id, evidence_type, content_hash,
            summary, content_ref, status,
            metadata, created_at, updated_at
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        ",
        rusqlite::params![
            evidence.id,
            evidence.evidence_type,
            evidence.content_hash,
            evidence.summary,
            evidence.content_ref,
            evidence.status,
            evidence.metadata,
            evidence.created_at,
            evidence.updated_at,
        ],
    )?;

    Ok(())
}
pub fn update_global_evidence_status(
    conn: &Connection,
    evidence_id: &str,
    status: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "
        UPDATE global_evidence
        SET status = ?1,
            updated_at = ?2
        WHERE id = ?3
        ",
        rusqlite::params![
            status,
            current_timestamp(),
            evidence_id
        ],
    )?;

    Ok(())
}
pub fn get_evidence_sources(
    conn: &Connection,
    evidence_id: &str,
) -> rusqlite::Result<Vec<EvidenceSource>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id, evidence_id, run_id,
            artifact_id, source_path,
            source_hash, source_type, created_at
        FROM evidence_sources
        WHERE evidence_id = ?1
        ORDER BY created_at ASC
        ",
    )?;

    let rows = stmt.query_map([evidence_id], |row| {
        Ok(EvidenceSource {
            id: row.get(0)?,
            evidence_id: row.get(1)?,
            run_id: row.get(2)?,
            artifact_id: row.get(3)?,
            source_path: row.get(4)?,
            source_hash: row.get(5)?,
            source_type: row.get(6)?,
            created_at: row.get(7)?,
        })
    })?;

    rows.collect()
}
pub fn create_evidence_source(
    conn: &Connection,
    source: &EvidenceSource,
) -> rusqlite::Result<()> {
    conn.execute(
        "
        INSERT INTO evidence_sources (
            id, evidence_id, run_id,
            artifact_id, source_path,
            source_hash, source_type, created_at
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        ",
        rusqlite::params![
            source.id,
            source.evidence_id,
            source.run_id,
            source.artifact_id,
            source.source_path,
            source.source_hash,
            source.source_type,
            source.created_at,
        ],
    )?;

    Ok(())
}
pub fn get_evidence_sources_by_hash(
    conn: &Connection,
    source_hash: &str,
) -> rusqlite::Result<Vec<EvidenceSource>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id, evidence_id, run_id,
            artifact_id, source_path,
            source_hash, source_type, created_at
        FROM evidence_sources
        WHERE source_hash = ?1
        ORDER BY created_at ASC
        ",
    )?;

    let rows = stmt.query_map([source_hash], |row| {
        Ok(EvidenceSource {
            id: row.get(0)?,
            evidence_id: row.get(1)?,
            run_id: row.get(2)?,
            artifact_id: row.get(3)?,
            source_path: row.get(4)?,
            source_hash: row.get(5)?,
            source_type: row.get(6)?,
            created_at: row.get(7)?,
        })
    })?;

    rows.collect()
}
pub fn get_tool_cache(
    conn: &Connection,
    server_name: &str,
    tool_name: &str,
    canonical_args: &str,
    input_fingerprint: &str,
) -> rusqlite::Result<Option<ToolCacheEntry>> {
    let now = current_timestamp();

    let result = conn.query_row(
        "
        SELECT
            cache_key, server_name, tool_name,
            canonical_args, args_hash, input_fingerprint,
            tool_version, processor_version,
            output, output_blob_path, output_hash,
            created_at, last_accessed_at, expires_at, size_bytes
        FROM tool_cache
        WHERE server_name = ?1
          AND tool_name = ?2
          AND canonical_args = ?3
          AND input_fingerprint = ?4
          AND (expires_at IS NULL OR expires_at > ?5)
          AND (output IS NOT NULL OR output_blob_path IS NOT NULL)
        LIMIT 1
        ",
        params![
            server_name,
            tool_name,
            canonical_args,
            input_fingerprint,
            now
        ],
        |row| {
            Ok(ToolCacheEntry {
                cache_key: row.get(0)?,
                server_name: row.get(1)?,
                tool_name: row.get(2)?,
                canonical_args: row.get(3)?,
                args_hash: row.get(4)?,
                input_fingerprint: row.get(5)?,
                tool_version: row.get(6)?,
                processor_version: row.get(7)?,
                output: row.get(8)?,
                output_blob_path: row.get(9)?,
                output_hash: row.get(10)?,
                created_at: row.get(11)?,
                last_accessed_at: row.get(12)?,
                expires_at: row.get(13)?,
                size_bytes: row.get(14)?,
            })
        },
    );

    match result {
        Ok(entry) => {
            conn.execute(
                "UPDATE tool_cache SET last_accessed_at = ?1 WHERE cache_key = ?2",
                params![now, entry.cache_key],
            )?;

            Ok(Some(entry))
        }
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn save_tool_cache(conn: &Connection, entry: &ToolCacheEntry) -> rusqlite::Result<()> {
    let now = current_timestamp();

    conn.execute(
        "
        INSERT INTO tool_cache (
            cache_key, server_name, tool_name,
            canonical_args, args_hash, input_fingerprint,
            tool_version, processor_version,
            output, output_blob_path, output_hash,
            created_at, last_accessed_at, expires_at, size_bytes
        )
        VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
            ?9, ?10, ?11, ?12, ?13, ?14, ?15
        )
        ON CONFLICT(cache_key) DO UPDATE SET
            output = excluded.output,
            output_blob_path = excluded.output_blob_path,
            output_hash = excluded.output_hash,
            last_accessed_at = excluded.last_accessed_at,
            expires_at = excluded.expires_at,
            size_bytes = excluded.size_bytes
        ",
        params![
            entry.cache_key,
            entry.server_name,
            entry.tool_name,
            entry.canonical_args,
            entry.args_hash,
            entry.input_fingerprint,
            entry.tool_version,
            entry.processor_version,
            entry.output,
            entry.output_blob_path,
            entry.output_hash,
            entry.created_at,
            now,
            entry.expires_at,
            entry.size_bytes,
        ],
    )?;

    Ok(())
}

// pub fn save_tool_cache_input(
//     conn: &Connection,
//     id: &str,
//     cache_key: &str,
//     input_path: Option<&str>,
//     input_hash: &str,
//     input_role: Option<&str>,
// ) -> rusqlite::Result<()> {
//     conn.execute(
//         "
//         INSERT INTO tool_cache_inputs (
//             id, cache_key, input_path, input_hash, input_role
//         )
//         VALUES (?1, ?2, ?3, ?4, ?5)
//         ",
//         params![id, cache_key, input_path, input_hash, input_role],
//     )?;

//     Ok(())
// }

// pub fn invalidate_tool_cache_by_input(
//     conn: &Connection,
//     input_hash: &str,
// ) -> rusqlite::Result<usize> {
//     conn.execute(
//         "
//         DELETE FROM tool_cache
//         WHERE cache_key IN (
//             SELECT cache_key
//             FROM tool_cache_inputs
//             WHERE input_hash = ?1
//         )
//         ",
//         params![input_hash],
//     )
// }

// pub fn delete_expired_tool_cache(conn: &Connection) -> rusqlite::Result<usize> {
//     conn.execute(
//         "
//         DELETE FROM tool_cache
//         WHERE expires_at IS NOT NULL
//           AND expires_at <= ?1
//         ",
//         params![current_timestamp()],
//     )
// }
pub fn list_global_evidences(
    conn: &Connection,
) -> rusqlite::Result<Vec<GlobalEvidence>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id,
            evidence_type,
            content_hash,
            summary,
            content_ref,
            status,
            metadata,
            created_at,
            updated_at
        FROM global_evidence
        ORDER BY created_at DESC, id DESC
        ",
    )?;

    let evidences = stmt
        .query_map([], |row| {
            Ok(GlobalEvidence {
                id: row.get(0)?,
                evidence_type: row.get(1)?,
                content_hash: row.get(2)?,
                summary: row.get(3)?,
                content_ref: row.get(4)?,
                status: row.get(5)?,
                metadata: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<GlobalEvidence>>>()?;

    Ok(evidences)
}

pub fn list_evidence_sources(
    conn: &Connection,
) -> rusqlite::Result<Vec<EvidenceSource>> {
    let mut stmt = conn.prepare(
        "
        SELECT
            id,
            evidence_id,
            run_id,
            artifact_id,
            source_path,
            source_hash,
            source_type,
            created_at
        FROM evidence_sources
        ORDER BY created_at DESC, id DESC
        ",
    )?;

    let sources = stmt
        .query_map([], |row| {
            Ok(EvidenceSource {
                id: row.get(0)?,
                evidence_id: row.get(1)?,
                run_id: row.get(2)?,
                artifact_id: row.get(3)?,
                source_path: row.get(4)?,
                source_hash: row.get(5)?,
                source_type: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<EvidenceSource>>>()?;

    Ok(sources)
}
