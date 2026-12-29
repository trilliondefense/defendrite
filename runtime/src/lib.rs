use std::fs;
mod storage;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::Digest;
use std::collections::HashSet;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
pub mod agent;
pub mod mcp;
pub mod playbooks;
pub mod providers;
pub mod reports;
pub use mcp::config::{McpConfig, McpServerConfig};
pub use mcp::types::McpTool;
pub use playbooks::models::{Playbook, PlaybookContent};
pub use reports::models::Report;
pub use storage::models::{
    AgentRun, AgentStep, Attachment, Conversation, EvidenceSource, GlobalEvidence, Log, Message,
    PendingToolCall,
};

// Resolve the shared MCP configuration file.
fn mcp_config_path(app_handle: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let config_dir = app_handle
        .path()
        .app_config_dir()
        .map_err(|e| format!("Could not resolve config directory: {e}"))?;

    fs::create_dir_all(&config_dir)
        .map_err(|e| format!("Could not create config directory: {e}"))?;

    Ok(config_dir.join("mcp.json"))
}

// Validate an individual MCP server.
fn validate_server(server: &McpServerConfig) -> Result<(), String> {
    if server.name.trim().is_empty() {
        return Err("MCP server name cannot be empty".into());
    }

    match server.transport.as_str() {
        "stdio" => {
            if server.command.trim().is_empty() {
                return Err(format!(
                    "Command is required for stdio server '{}'",
                    server.name
                ));
            }

            if server.url.is_some() {
                return Err("stdio server cannot have an HTTP URL".into());
            }
        }

        "streamable_http" => {
            let url = server
                .url
                .as_deref()
                .filter(|url| !url.trim().is_empty())
                .ok_or_else(|| format!("URL is required for server '{}'", server.name))?;

            let parsed =
                url::Url::parse(url).map_err(|e| format!("Invalid MCP server URL: {e}"))?;

            if !["http", "https"].contains(&parsed.scheme()) {
                return Err("Only HTTP and HTTPS URLs are supported".into());
            }

            if parsed.host_str().is_none() {
                return Err("MCP server URL must contain a hostname".into());
            }

            if !server.command.is_empty() || !server.args.is_empty() || !server.env.is_empty() {
                return Err("HTTP server cannot contain stdio command, args or env".into());
            }
        }

        other => {
            return Err(format!("Unsupported MCP transport: {other}"));
        }
    }

    Ok(())
}

// Validate the entire configuration.
fn validate_config(config: &McpConfig) -> Result<(), String> {
    let mut names = HashSet::new();

    for server in &config.servers {
        validate_server(server)?;

        if !names.insert(server.name.trim().to_lowercase()) {
            return Err(format!("Duplicate MCP server name: {}", server.name));
        }
    }

    Ok(())
}

// Read the complete MCP configuration.
pub fn get_mcp_config(app_handle: &tauri::AppHandle) -> Result<McpConfig, String> {
    let path = mcp_config_path(app_handle)?;

    if !path.exists() {
        return Ok(McpConfig {
            servers: Vec::new(),
        });
    }

    let contents =
        fs::read_to_string(&path).map_err(|e| format!("Could not read mcp.json: {e}"))?;

    serde_json::from_str(&contents).map_err(|e| format!("Could not parse mcp.json: {e}"))
}

// Save the complete MCP configuration.
pub fn save_mcp_config(app_handle: &tauri::AppHandle, config: &McpConfig) -> Result<(), String> {
    validate_config(config)?;

    let path = mcp_config_path(app_handle)?;

    let contents = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Could not serialize MCP config: {e}"))?;

    let temp_path = path.with_extension("json.tmp");

    fs::write(&temp_path, contents).map_err(|e| format!("Could not write MCP config: {e}"))?;

    fs::rename(&temp_path, &path).map_err(|e| format!("Could not replace mcp.json: {e}"))?;

    Ok(())
}

// Add or update an MCP server.
pub fn add_mcp_server(
    app_handle: &tauri::AppHandle,
    server: McpServerConfig,
) -> Result<McpConfig, String> {
    validate_server(&server)?;

    let mut config = get_mcp_config(app_handle)?;

    if let Some(existing) = config
        .servers
        .iter_mut()
        .find(|s| s.name.eq_ignore_ascii_case(&server.name))
    {
        *existing = server;
    } else {
        config.servers.push(server);
    }

    save_mcp_config(app_handle, &config)?;

    Ok(config)
}

// Remove an MCP server.
pub fn remove_mcp_server(app_handle: &tauri::AppHandle, name: &str) -> Result<McpConfig, String> {
    if name.trim().is_empty() {
        return Err("MCP server name cannot be empty".into());
    }

    let mut config = get_mcp_config(app_handle)?;

    let original_len = config.servers.len();

    config
        .servers
        .retain(|s| !s.name.eq_ignore_ascii_case(name));

    if original_len == config.servers.len() {
        return Err(format!("MCP server not found: {name}"));
    }

    save_mcp_config(app_handle, &config)?;

    Ok(config)
}

pub fn get_all_reports(app_handle: &AppHandle) -> Result<Vec<Report>, String> {
    reports::list_reports(app_handle).map_err(|e| format!("Could not retrieve playbooks: {e}"))
}

pub async fn get_all_tools(app_handle: &AppHandle) -> Result<Vec<McpTool>, String> {
    let mcp_manager =
        mcp::manager::McpManager::global(app_handle).map_err(|err| err.to_string())?;
    let mcp_tools = mcp_manager
        .discover_tools()
        .await
        .map_err(|err| err.to_string())?;
    Ok(mcp_tools)
}

pub fn get_all_logs(app_handle: &AppHandle) -> Result<Vec<Log>, String> {
    let db = open_conversation_db(app_handle)?;
    storage::list_logs(&db).map_err(|e| format!("Could not retrieve playbooks: {e}"))
}

pub fn save_log(
    app_handle: &AppHandle,
    level: String,
    message: String,
    details: String,
) -> Result<(), String> {
    let log = Log {
        id: 0,                    // Ignored when inserting.
        timestamp: String::new(), // Generated by SQLite.
        level,
        source: "Runtime Engine".to_string(),
        message,
        details: Some(details),
    };
    let mut db = open_conversation_db(app_handle)?;
    storage::save_log(&mut db, &log).map_err(|err| err.to_string())?;
    Ok(())
}

/// Create a new Markdown playbook.
pub fn create_new_playbook(
    app_handle: &AppHandle,
    name: String,
    content: String,
) -> Result<Playbook, String> {
    playbooks::create_playbook(app_handle, name, content)
        .map_err(|e| format!("Could not create playbook: {e}"))
}

pub fn export_existing_playbook(
    app_handle: &AppHandle,
    id: &str,
    destination: std::path::PathBuf,
) -> Result<(), String> {
    playbooks::export_playbook(app_handle, id, destination)
        .map_err(|e| format!("Could not export playbook: {e}"))
}

/// Retrieve all playbooks.
pub fn get_all_playbooks(app_handle: &AppHandle) -> Result<Vec<Playbook>, String> {
    playbooks::list_playbooks(app_handle).map_err(|e| format!("Could not retrieve playbooks: {e}"))
}

/// Retrieve a playbook by ID, including its Markdown content.
pub fn get_playbook_by_id(app_handle: &AppHandle, id: &str) -> Result<PlaybookContent, String> {
    playbooks::get_playbook(app_handle, id).map_err(|e| format!("Could not retrieve playbook: {e}"))
}

/// Update an existing playbook.
pub fn update_existing_playbook(
    app_handle: &AppHandle,
    id: &str,
    name: String,
    content: String,
) -> Result<Playbook, String> {
    playbooks::update_playbook(app_handle, id, name, content)
        .map_err(|e| format!("Could not update playbook: {e}"))
}

/// Delete an existing playbook.
pub fn delete_existing_playbook(app_handle: &AppHandle, id: &str) -> Result<(), String> {
    playbooks::delete_playbook(app_handle, id)
        .map_err(|e| format!("Could not delete playbook: {e}"))
}

pub fn delete_chat_before(app_handle: &AppHandle, cutoff_timestamp: i64) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::delete_conversations_before(&db, cutoff_timestamp)
        .map_err(|e| format!("Could not delete conversation: {e}"))
}

pub fn delete_logs_before(app_handle: &AppHandle, cutoff_timestamp: i64) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;
    storage::delete_logs_before(&db, cutoff_timestamp)
        .map_err(|e| format!("Could not delete conversation: {e}"))
}

fn open_conversation_db(app_handle: &AppHandle) -> Result<rusqlite::Connection, String> {
    let mut storage_path = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| format!("Could not resolve application data directory: {e}"))?;

    storage_path.push("storage");

    fs::create_dir_all(&storage_path)
        .map_err(|e| format!("Could not create storage directory: {e}"))?;

    let store = app_handle
        .store("settings.json")
        .map_err(|e| format!("Could not access application settings: {e}"))?;

    let db_key = store
        .get("HARNESS_HISTORY_DB_KEY")
        .and_then(|v| v.get("value").and_then(|v| v.as_str()).map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Conversation database key is missing.".to_string())?;

    let db_path = storage_path.join("conversation.db");

    storage::open_db(&db_path, &db_key)
        .map_err(|e| format!("Could not open conversation database: {e}"))
}

// --------------------------------------------------
// CREATE NEW CONVERSATION
// --------------------------------------------------

pub fn create_new_conversation(app_handle: &AppHandle) -> Result<Conversation, String> {
    let mut db = open_conversation_db(app_handle)?;

    storage::create_conversation(&mut db).map_err(|e| format!("Could not create conversation: {e}"))
}
// Retrieve messages for a selected conversation.
pub fn get_chat_messages(
    app_handle: &AppHandle,
    conversation_id: &str,
) -> Result<Vec<Message>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::load_history(&db, conversation_id)
        .map_err(|e| format!("Could not retrieve chat messages: {e}"))
}

pub fn get_chat_messages_from_id(
    app_handle: &AppHandle,
    from_message_id: i64,
) -> Result<Vec<Message>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::get_messages_from_id(&db, from_message_id)
        .map_err(|e| format!("Could not retrieve chat messages: {e}"))
}

// Delete a selected conversation.
pub fn delete_chat(app_handle: &AppHandle, conversation_id: &str) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::delete_conversation(&db, conversation_id)
        .map_err(|e| format!("Could not delete conversation: {e}"))
}

pub fn get_conversations(app_handle: &AppHandle) -> Result<Vec<Conversation>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::list_conversations(&db).map_err(|e| format!("Could not retrieve conversations: {e}"))
}

pub fn get_active_conversations(app_handle: &AppHandle) -> Result<Vec<Conversation>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::list_active_conversations(&db)
        .map_err(|e| format!("Could not retrieve conversations: {e}"))
}

fn register_attachment_evidence(
    conn: &rusqlite::Connection,
    message_id: i64,
    run_id: &str,
    attachment: &Attachment,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Calculate hash from actual file contents.
    let file_bytes = std::fs::read(&attachment.path)?;

    let content_hash = sha2::Sha256::digest(&file_bytes)
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect::<String>();

    let now = storage::current_timestamp();

    // Check whether this evidence already exists.
    let existing = storage::get_global_evidence_by_hash(conn, &content_hash)?;

    let evidence_id = match existing {
        Some(evidence) => evidence.id,

        None => {
            let id = uuid::Uuid::new_v4().to_string();

            let evidence = GlobalEvidence {
                id: id.clone(),
                evidence_type: "file".to_string(),
                content_hash: Some(content_hash.clone()),
                summary: attachment.name.clone(),
                content_ref: Some(attachment.path.clone()),
                status: "verified".to_string(),
                metadata: Some(
                    serde_json::json!({
                        "name": attachment.name,
                        "size": file_bytes.len(),
                    })
                    .to_string(),
                ),
                created_at: now,
                updated_at: now,
            };

            storage::create_global_evidence(conn, &evidence)?;

            id
        }
    };

    // Record where this evidence was used.
    let source = EvidenceSource {
        id: uuid::Uuid::new_v4().to_string(),
        evidence_id,
        message_id,
        run_id: Some(run_id.to_string()),
        attachment_id: Some(attachment.id.clone()),
        source_path: Some(attachment.path.clone()),
        source_hash: Some(content_hash),
        source_type: "file".to_string(),
        created_at: now,
    };

    storage::create_evidence_source(conn, &source)?;

    Ok(())
}

pub async fn handle_agent_request(
    prompt: &str,
    conversation_id: &str,
    working_dir: &str,
    attachments: &[Attachment],
    app_handle: &AppHandle,
    existing_run_id: Option<&str>,
) -> String {
    let is_recovery = existing_run_id.is_some();

    // 1. Validate conversation ID.
    if conversation_id.trim().is_empty() {
        return emit_error(app_handle, "A valid conversation ID is required.");
    }

    // 2. Open database.
    let mut db = match open_conversation_db(app_handle) {
        Ok(db) => db,
        Err(error) => {
            eprintln!("Database initialization failed: {error}");
            return emit_error(app_handle, "Could not open conversation history.");
        }
    };

    // 3. Verify conversation.
    let conversations = match storage::list_conversations(&db) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("Could not retrieve conversations: {error}");
            return emit_error(app_handle, "Could not retrieve conversations.");
        }
    };

    if !conversations.iter().any(|c| c.id == conversation_id) {
        return emit_error(app_handle, "The requested conversation does not exist.");
    }

    // 4. Read settings.
    let store = match app_handle.store("settings.json") {
        Ok(store) => store,
        Err(error) => {
            return emit_error(
                app_handle,
                &format!("Failed to access application settings: {error}"),
            );
        }
    };

    // 5. API key.
    let api_key = match store.get("HARNESS_MODEL_API_KEY") {
        Some(value) => match value.get("value").and_then(|v| v.as_str()) {
            Some(key) if !key.trim().is_empty() => key.to_string(),
            _ => return emit_error(app_handle, "API key is empty."),
        },
        None => return emit_error(app_handle, "API key is missing."),
    };

    // 6. Configured provider and model.
    let configured_model = store
        .get("HARNESS_MODEL_NAME")
        .and_then(|v| v.get("value").and_then(|v| v.as_str()).map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "ProviderAgent-1.5-flash".to_string());

    let configured_provider = store
        .get("AGENT_PROVIDER")
        .and_then(|v| v.get("value").and_then(|v| v.as_str()).map(str::to_owned))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "google".to_string());

    // 7. Determine run.
    let (run_id, provider, model) = if let Some(existing_id) = existing_run_id {
        let run = match storage::get_agent_run(&db, existing_id) {
            Ok(run) => run,
            Err(error) => {
                return emit_error(app_handle, &format!("Could not retrieve run: {error}"));
            }
        };

        if run.conversation_id != conversation_id {
            return emit_error(app_handle, "Run does not belong to this conversation.");
        }

        let run = match storage::get_agent_run(&db, existing_id) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("Could not retrieve conversations: {error}");
                return emit_error(app_handle, "Could not retrieve conversations.");
            }
        };

        if run.status != "running" {
            if let Err(error) =
                crate::agent::recovery::resume_agent_run(app_handle, &mut db, existing_id)
            {
                return emit_error(app_handle, &error);
            }
        }

        (
            existing_id.to_string(),
            run.provider.clone(),
            run.model.clone(),
        )
    } else {
        let run_id = uuid::Uuid::new_v4().to_string();

        if let Err(error) = storage::create_run(
            &mut db,
            &run_id,
            conversation_id,
            "chat",
            &configured_provider,
            &configured_model,
            None,
        ) {
            return emit_error(app_handle, &format!("Could not create run: {error}"));
        }

        (run_id, configured_provider, configured_model)
    };

    // 8. Save new user input ONLY for new runs.
    if !is_recovery {
        for attachment in attachments {
            if attachment.id.trim().is_empty()
                || attachment.name.trim().is_empty()
                || attachment.path.trim().is_empty()
            {
                return emit_error(app_handle, "Invalid attachment information.");
            }

            let path = std::path::Path::new(&attachment.path);

            if !path.is_absolute() || !path.is_file() {
                return emit_error(
                    app_handle,
                    &format!("Attachment unavailable: {}", attachment.name),
                );
            }
        }

        let user_message_id = match storage::save_message(
            &db,
            conversation_id,
            "user",
            prompt,
            None,
            None,
            None,
            None,
        ) {
            Ok(id) => id,
            Err(error) => {
                let _ = storage::update_run_status(
                    &db,
                    &run_id,
                    "failed",
                    Some("Failed to persist user message"),
                );
                return emit_error(app_handle, &format!("Could not save message: {error}"));
            }
        };

        if let Err(error) = storage::save_message_attachments(&db, user_message_id, attachments) {
            return emit_error(app_handle, &format!("Could not save attachments: {error}"));
        }
        // Register attachments in global evidence.
        for attachment in attachments {
            if let Err(error) =
                register_attachment_evidence(&db, user_message_id, &run_id, attachment)
            {
                return emit_error(
                    app_handle,
                    &format!(
                        "Could not register evidence for {}: {error}",
                        attachment.name
                    ),
                );
            }
        }

        if let Err(error) = storage::set_input_message(&db, &run_id, user_message_id) {
            return emit_error(app_handle, &format!("Could not associate input: {error}"));
        }
    }

    // 9. Mark conversation running.
    if let Err(error) = db.execute(
        "
        UPDATE conversations
        SET status = 'running',
            active_run_id = ?1,
            updated_at = ?2
        WHERE id = ?3
        ",
        rusqlite::params![run_id, storage::current_timestamp(), conversation_id],
    ) {
        return emit_error(app_handle, &format!("Conversation update failed: {error}"));
    }

    drop(db);

    // 10. RECOVERY: Execute eligible pending tool calls.
    if is_recovery {
        let db = match open_conversation_db(app_handle) {
            Ok(db) => db,
            Err(error) => {
                return emit_error(app_handle, &format!("Database error: {error}"));
            }
        };

        let pending_calls = match storage::get_pending_tool_calls(&db, &run_id) {
            Ok(calls) => calls,
            Err(error) => {
                return emit_error(app_handle, &format!("Could not load tool calls: {error}"));
            }
        };

        drop(db);

        let mcp_manager = match crate::mcp::manager::McpManager::global(app_handle) {
            Ok(manager) => manager,
            Err(error) => {
                return emit_error(app_handle, &format!("MCP initialization failed: {error}"));
            }
        };

        for call in pending_calls {
            if call.status != "pending" {
                continue;
            }

            // Never retry an execution whose previous outcome is uncertain.
            if matches!(call.verification_status.as_str(), "unverified" | "unknown")
                && call.attempt_count > 0
            {
                return emit_error(
                    app_handle,
                    &format!(
                        "Tool {} has a previous execution attempt that requires verification.",
                        call.tool_name
                    ),
                );
            }

            // Explicit Resume Agent action authorizes pending calls.
            // No additional confirmation is required here.

            // Deserialize persisted arguments.
            let args: Value = match serde_json::from_str(&call.arguments) {
                Ok(args) => args,
                Err(error) => {
                    return emit_error(app_handle, &format!("Invalid tool arguments: {error}"));
                }
            };

            // Check cancellation before executing.
            {
                let db = match open_conversation_db(app_handle) {
                    Ok(db) => db,
                    Err(error) => {
                        return emit_error(app_handle, &format!("Database error: {error}"));
                    }
                };

                match storage::is_cancellation_requested(&db, &run_id) {
                    Ok(true) => {
                        return emit_error(app_handle, "Agent run was cancelled.");
                    }
                    Ok(false) => {}
                    Err(error) => {
                        return emit_error(
                            app_handle,
                            &format!("Could not check cancellation: {error}"),
                        );
                    }
                }
            }
            let attempt_id = {
                let db = match open_conversation_db(app_handle) {
                    Ok(db) => db,
                    Err(error) => {
                        return emit_error(app_handle, &format!("Database error: {error}"));
                    }
                };

                match storage::get_latest_unfinished_tool_attempt(&db, &call.id) {
                    Ok(Some(existing_attempt_id)) => {
                        println!("Reusing unfinished tool attempt: {}", existing_attempt_id);

                        existing_attempt_id
                    }

                    Ok(None) => {
                        let new_attempt_id = uuid::Uuid::new_v4().to_string();

                        let next_attempt_number: i64 = match db.query_row(
                            "
                                SELECT COALESCE(MAX(attempt_number), 0) + 1
                                FROM tool_call_attempts
                                WHERE tool_call_id = ?1
                                ",
                            rusqlite::params![call.id],
                            |row| row.get(0),
                        ) {
                            Ok(number) => number,
                            Err(error) => {
                                return emit_error(
                                    app_handle,
                                    &format!("Could not determine attempt number: {error}"),
                                );
                            }
                        };

                        if let Err(error) = storage::create_tool_call_attempt(
                            &db,
                            &new_attempt_id,
                            &call.id,
                            next_attempt_number,
                            &call.arguments,
                        ) {
                            return emit_error(
                                app_handle,
                                &format!("Could not create tool attempt: {error}"),
                            );
                        }

                        new_attempt_id
                    }

                    Err(error) => {
                        return emit_error(
                            app_handle,
                            &format!("Could not retrieve unfinished attempt: {error}"),
                        );
                    }
                }
            };
            println!("Recovering tool: {}", call.tool_name);

            // Execute existing pending tool call.

            let current_tool_call_name = call.tool_name.clone();
            let current_tool_call_args = args.clone();
            let tool_result = mcp_manager
                .execute_tool(&call.server_name, &call.tool_name, args.clone())
                .await;

            let (response_body, tool_status, attempt_status, error_text) = match tool_result {
                Ok(value) => {
                    let body = match value {
                        Value::Object(_) => value,
                        other => json!({ "content": other }),
                    };

                    (body, "completed", "completed", None)
                }

                Err(error) => {
                    let message = error.to_string();

                    eprintln!("Recovered MCP tool failed: {}", message);

                    (
                        json!({ "error": message }),
                        "failed",
                        "failed",
                        Some(message),
                    )
                }
            };

            println!("Recovered tool result: {}", response_body);

            // Persist tool result immediately.
            {
                let db = match open_conversation_db(app_handle) {
                    Ok(db) => db,
                    Err(error) => {
                        return emit_error(app_handle, &format!("Database error: {error}"));
                    }
                };

                let result_json = response_body.to_string();

                if let Err(error) = storage::finish_tool_call_attempt(
                    &db,
                    &attempt_id,
                    attempt_status,
                    Some(&result_json),
                    error_text.as_deref(),
                ) {
                    return emit_error(
                        app_handle,
                        &format!("Could not save tool attempt: {error}"),
                    );
                }

                if let Err(error) = storage::update_pending_tool_call(
                    &db,
                    &call.id,
                    tool_status,
                    Some(&result_json),
                    error_text.as_deref(),
                ) {
                    return emit_error(
                        app_handle,
                        &format!("Could not update pending tool: {error}"),
                    );
                }

                if let Err(error) = storage::update_agent_step(
                    &db,
                    &call.step_id,
                    if tool_status == "completed" {
                        "completed"
                    } else {
                        "failed"
                    },
                    Some(&result_json),
                    error_text.as_deref(),
                ) {
                    return emit_error(
                        app_handle,
                        &format!("Could not update agent step: {error}"),
                    );
                }

                let tool_message = json!({
                    "tool_name": call.tool_name,
                    "content": response_body,
                    "tool_call_id": call.id
                });

                if let Err(error) = storage::save_message(
                    &db,
                    conversation_id,
                    "tool",
                    &tool_message.to_string(),
                    None,
                    Some(&call.id),
                    Some(&current_tool_call_name),
                    Some(&current_tool_call_args),
                ) {
                    return emit_error(app_handle, &format!("Could not save tool result: {error}"));
                }

                if let Err(error) = storage::update_run_status(&db, &run_id, "running", None) {
                    return emit_error(
                        app_handle,
                        &format!("Could not update run status: {error}"),
                    );
                }
            }
        }
    }

    // 11. Load context summary.
    let db = match open_conversation_db(app_handle) {
        Ok(db) => db,
        Err(_) => {
            return emit_error(app_handle, "Could not open conversation database.");
        }
    };

    let (context_summary, summarized_messages) =
        match storage::get_context_summary(&db, conversation_id) {
            Ok(summary) => summary,
            Err(_) => {
                return emit_error(app_handle, "Could not load conversation context.");
            }
        };

    // 12. Reload history AFTER tool results have been persisted.
    let history = match storage::load_history(&db, conversation_id) {
        Ok(history) => history,
        Err(_) => {
            return emit_error(app_handle, "Could not load conversation history.");
        }
    };

    drop(db);

    // 13. Reconstruct contents.
    let contents: Vec<Value> = history
        .into_iter()
        .map(|message| {
            let mut text = message.content;

            if !message.attachments.is_empty() {
                text.push_str("\n\nAttachments in this message:\n");

                for attachment in &message.attachments {
                    text.push_str(&format!(
                        "- {} (Attachment Path: {})\n",
                        attachment.name, attachment.path
                    ));
                }
            }
            if !working_dir.is_empty() {
                text.push_str(&format!(
                    "\n\nWorking Directory for this message :{working_dir}\n 
                and Conversation ID for this message is {conversation_id} ",
                ));
            }

            json!({
                "role": message.role,
                "parts": [
                    { "text": text }
                ]
            })
        })
        .collect();

    // 14. Continue the existing run or start the new run.
    let result = match crate::agent::r#loop::run(
        contents,
        &api_key,
        &model,
        provider,
        context_summary,
        summarized_messages,
        app_handle,
        &run_id,
        conversation_id,
    )
    .await
    {
        Ok(result) => result,

        Err(error) => {
            eprintln!("Agent execution failed: {error}");

            let _ = save_log(
                app_handle,
                "Error".to_string(),
                "Agent execution failed".to_string(),
                error.to_string(),
            );

            return emit_error(
                app_handle,
                "Agent execution failed. Check application logs.",
            );
        }
    };

    if result.answer.trim().is_empty() {
        return emit_error(app_handle, "Agent returned an empty response.");
    }

    // 15. Save latest context summary.
    let db = match open_conversation_db(app_handle) {
        Ok(db) => db,
        Err(_) => {
            return emit_error(app_handle, "Could not save conversation context.");
        }
    };

    if let Err(error) = storage::save_context_summary(
        &db,
        conversation_id,
        &result.context_summary,
        result.summarized_messages,
    ) {
        return emit_error(app_handle, &format!("Could not save context: {error}"));
    }

    result.answer
}

fn emit_error(app_handle: &AppHandle, message: &str) -> String {
    let display_message = format!("Error: {message}");

    if let Err(error) = app_handle.emit("agent-token", display_message.as_str()) {
        eprintln!("Failed to emit error event: {error}");
    }

    display_message
}

pub fn list_agent_runs(
    app_handle: &AppHandle,
    conversation_id: &str,
) -> Result<Vec<AgentRun>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::list_agent_runs(&db, conversation_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not retrieve agent runs: {e}")))
}

pub fn get_agent_run(app_handle: &AppHandle, run_id: &str) -> Result<AgentRun, String> {
    let db = open_conversation_db(app_handle)?;

    storage::get_agent_run(&db, run_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not retrieve agent run: {e}")))
}

pub fn list_interrupted_runs(app_handle: &AppHandle) -> Result<Vec<AgentRun>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::list_interrupted_runs(&db).map_err(|e| {
        emit_error(
            app_handle,
            &format!("Could not retrieve interrupted runs: {e}"),
        )
    })
}

pub fn get_agent_steps(app_handle: &AppHandle, run_id: &str) -> Result<Vec<AgentStep>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::get_agent_steps(&db, run_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not retrieve agent steps: {e}")))
}

pub fn get_pending_tool_calls(
    app_handle: &AppHandle,
    run_id: &str,
) -> Result<Vec<PendingToolCall>, String> {
    let db = open_conversation_db(app_handle)?;

    storage::get_pending_tool_calls(&db, run_id).map_err(|e| {
        emit_error(
            app_handle,
            &format!("Could not retrieve pending tool calls: {e}"),
        )
    })
}
pub fn retry_pending_tool(
    app_handle: &AppHandle,
    tool_call_id: &str,
    confirmed: bool,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    if !confirmed {
        return Err("User confirmation is required to retry this tool call".to_string());
    }

    storage::retry_pending_tool(&db, tool_call_id, confirmed)
        .map_err(|e| emit_error(app_handle, &format!("Could not retry pending tool: {e}")))
}

pub fn skip_pending_tool(app_handle: &AppHandle, tool_call_id: &str) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::skip_pending_tool(&db, tool_call_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not skip pending tool: {e}")))
}

pub fn cancel_agent_run(app_handle: &AppHandle, run_id: &str) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::request_run_cancellation(&db, run_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not cancel agent run: {e}")))?;

    emit_agent_event(
        app_handle,
        "agent:cancel_requested",
        serde_json::json!({
            "run_id": run_id,
        }),
    );

    Ok(())
}
pub fn resume_agent_run(app_handle: &AppHandle, run_id: &str) -> Result<(), String> {
    let mut db: rusqlite::Connection = open_conversation_db(app_handle)?;

    crate::agent::recovery::resume_agent_run(app_handle, &mut db, run_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not resume agent run: {e}")))?;
    Ok(())
}
pub fn get_recovery_info(
    app_handle: &AppHandle,
    conversation_id: &str,
) -> Result<Option<(String, String)>, String> {
    let db = open_conversation_db(app_handle).map_err(|e| e.to_string())?;

    let run_id: Option<String> = db
        .query_row(
            "SELECT active_run_id FROM conversations WHERE id = ?1",
            [conversation_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    let Some(run_id) = run_id else {
        return Ok(None);
    };

    let run = storage::get_agent_run(&db, &run_id).map_err(|e| e.to_string())?;

    Ok(Some((run_id, run.status)))
}

pub fn emit_agent_event<T: Serialize + Clone>(app_handle: &AppHandle, event: &str, payload: T) {
    if let Err(error) = app_handle.emit(event, payload) {
        eprintln!("Failed to emit {event} event: {error}");
    }
}

pub fn emit_run_started(app_handle: &AppHandle, run_id: &str, conversation_id: &str) {
    emit_agent_event(
        app_handle,
        "agent:run_started",
        serde_json::json!({
            "run_id": run_id,
            "conversation_id": conversation_id,
        }),
    );
}

pub fn emit_run_status(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
    status: &str,
    current_step: i64,
) {
    emit_agent_event(
        app_handle,
        "agent:run_status",
        serde_json::json!({
            "run_id": run_id,
            "conversation_id": conversation_id,
            "status": status,
            "current_step": current_step,
        }),
    );
}

pub fn emit_assistant_chunk(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
    step_id: &str,
    content: &str,
) {
    emit_agent_event(
        app_handle,
        "agent:assistant_chunk",
        serde_json::json!({
            "run_id": run_id,
            "conversation_id": conversation_id,
            "step_id": step_id,
            "content": content,
        }),
    );
}

pub fn emit_tool_call(
    app_handle: &AppHandle,
    run_id: &str,
    step_id: &str,
    tool_call_id: &str,
    tool_name: &str,
    server_name: &str,
    arguments: &str,
) {
    emit_agent_event(
        app_handle,
        "agent:tool_call",
        serde_json::json!({
            "run_id": run_id,
            "step_id": step_id,
            "tool_call_id": tool_call_id,
            "tool_name": tool_name,
            "server_name": server_name,
            "arguments": arguments,
        }),
    );
}

pub fn emit_tool_started(app_handle: &AppHandle, run_id: &str, step_id: &str, tool_call_id: &str) {
    emit_agent_event(
        app_handle,
        "agent:tool_started",
        serde_json::json!({
            "run_id": run_id,
            "step_id": step_id,
            "tool_call_id": tool_call_id,
        }),
    );
}

pub fn emit_tool_completed(
    app_handle: &AppHandle,
    run_id: &str,
    step_id: &str,
    tool_call_id: &str,
    result: &str,
) {
    emit_agent_event(
        app_handle,
        "agent:tool_completed",
        serde_json::json!({
            "run_id": run_id,
            "step_id": step_id,
            "tool_call_id": tool_call_id,
            "result": result,
        }),
    );
}

pub fn emit_tool_failed(
    app_handle: &AppHandle,
    run_id: &str,
    step_id: &str,
    tool_call_id: &str,
    error: &str,
) {
    emit_agent_event(
        app_handle,
        "agent:tool_failed",
        serde_json::json!({
            "run_id": run_id,
            "step_id": step_id,
            "tool_call_id": tool_call_id,
            "error": error,
        }),
    );
}

pub fn emit_needs_attention(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
    tool_call_id: &str,
    reason: &str,
    retry_safety: &str,
    retry_policy: &str,
) {
    emit_agent_event(
        app_handle,
        "agent:needs_attention",
        serde_json::json!({
            "run_id": run_id,
            "conversation_id": conversation_id,
            "tool_call_id": tool_call_id,
            "reason": reason,
            "retry_safety": retry_safety,
            "retry_policy": retry_policy,
        }),
    );
}

pub fn emit_run_finished(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
    status: &str,
    error: Option<&str>,
) {
    let event = match status {
        "completed" => "agent:run_completed",
        "interrupted" => "agent:run_interrupted",
        "failed" => "agent:run_failed",
        "cancelled" => "agent:run_cancelled",
        _ => "agent:run_status",
    };

    emit_agent_event(
        app_handle,
        event,
        serde_json::json!({
            "run_id": run_id,
            "conversation_id": conversation_id,
            "status": status,
            "error": error,
        }),
    );
}

pub fn emit_context_compacted(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
    summarized_messages: i64,
) {
    emit_agent_event(
        app_handle,
        "agent:context_compacted",
        serde_json::json!({
            "run_id": run_id,
            "conversation_id": conversation_id,
            "summarized_messages": summarized_messages,
        }),
    );
}

pub fn start_agent_run(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
    trigger_type: &str,
    provider: &str,
    model: &str,
    parent_run_id: Option<&str>,
) -> Result<(), String> {
    let mut db = open_conversation_db(app_handle)?;

    storage::create_run(
        &mut db,
        run_id,
        conversation_id,
        trigger_type,
        provider,
        model,
        parent_run_id,
    )
    .map_err(|e| emit_error(app_handle, &format!("Could not create agent run: {e}")))?;

    emit_run_started(app_handle, run_id, conversation_id);

    Ok(())
}

pub fn set_agent_run_status(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
    status: &str,
    error: Option<&str>,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::update_run_status(&db, run_id, status, error)
        .map_err(|e| emit_error(app_handle, &format!("Could not update run status: {e}")))?;

    emit_run_status(app_handle, run_id, conversation_id, status, 0);

    Ok(())
}

pub fn finish_agent_run(
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
) -> Result<(), String> {
    let mut db = open_conversation_db(app_handle)?;

    storage::complete_run(&mut db, run_id, conversation_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not complete agent run: {e}")))?;

    emit_run_finished(app_handle, run_id, conversation_id, "completed", None);

    Ok(())
}

pub fn start_agent_step(
    app_handle: &AppHandle,
    run_id: &str,
    step_type: &str,
    input: Option<&str>,
    metadata: Option<&str>,
) -> Result<String, String> {
    let mut db = open_conversation_db(app_handle)?;

    let step_id = storage::create_agent_step(&mut db, run_id, step_type, input, metadata)
        .map_err(|e| emit_error(app_handle, &format!("Could not create agent step: {e}")))?;

    Ok(step_id)
}
pub fn finish_agent_step(
    app_handle: &AppHandle,
    run_id: &str,
    step_id: &str,
    status: &str,
    output: Option<&str>,
    error: Option<&str>,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::update_agent_step(&db, step_id, status, output, error)
        .map_err(|e| emit_error(app_handle, &format!("Could not update agent step: {e}")))?;

    emit_agent_event(
        app_handle,
        "agent:step_updated",
        serde_json::json!({
            "run_id": run_id,
            "step_id": step_id,
            "status": status,
            "output": output,
            "error": error,
        }),
    );

    Ok(())
}

pub fn register_pending_tool_call(
    app_handle: &AppHandle,
    id: &str,
    run_id: &str,
    step_id: &str,
    tool_name: &str,
    server_name: &str,
    arguments: &str,
    idempotency_key: Option<&str>,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::create_pending_tool_call(
        &db,
        id,
        run_id,
        step_id,
        tool_name,
        server_name,
        arguments,
        idempotency_key,
    )
    .map_err(|e| {
        emit_error(
            app_handle,
            &format!("Could not create pending tool call: {e}"),
        )
    })?;

    emit_tool_call(
        app_handle,
        run_id,
        step_id,
        id,
        tool_name,
        server_name,
        arguments,
    );

    Ok(())
}

pub fn set_pending_tool_status(
    app_handle: &AppHandle,
    run_id: &str,
    step_id: &str,
    tool_call_id: &str,
    status: &str,
    result: Option<&str>,
    error: Option<&str>,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::update_pending_tool_call(&db, tool_call_id, status, result, error)
        .map_err(|e| emit_error(app_handle, &format!("Could not update tool call: {e}")))?;

    match status {
        "completed" => {
            emit_tool_completed(
                app_handle,
                run_id,
                step_id,
                tool_call_id,
                result.unwrap_or(""),
            );
        }
        "failed" => {
            emit_tool_failed(
                app_handle,
                run_id,
                step_id,
                tool_call_id,
                error.unwrap_or("Tool execution failed"),
            );
        }
        "running" => {
            emit_tool_started(app_handle, run_id, step_id, tool_call_id);
        }
        _ => {}
    }

    Ok(())
}

pub fn retry_tool_call(
    app_handle: &AppHandle,
    tool_call_id: &str,
    confirmed: bool,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::retry_pending_tool(&db, tool_call_id, confirmed)
        .map_err(|e| emit_error(app_handle, &format!("Could not retry tool call: {e}")))?;

    emit_agent_event(
        app_handle,
        "agent:tool_retry_requested",
        serde_json::json!({
            "tool_call_id": tool_call_id,
        }),
    );

    Ok(())
}

pub fn skip_tool_call(app_handle: &AppHandle, tool_call_id: &str) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::skip_pending_tool(&db, tool_call_id)
        .map_err(|e| emit_error(app_handle, &format!("Could not skip tool call: {e}")))?;

    emit_agent_event(
        app_handle,
        "agent:tool_skipped",
        serde_json::json!({
            "tool_call_id": tool_call_id,
        }),
    );

    Ok(())
}

pub fn start_tool_attempt(
    app_handle: &AppHandle,
    attempt_id: &str,
    tool_call_id: &str,
    attempt_number: i64,
    input_snapshot: &str,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::create_tool_call_attempt(
        &db,
        attempt_id,
        tool_call_id,
        attempt_number,
        input_snapshot,
    )
    .map_err(|e| emit_error(app_handle, &format!("Could not create tool attempt: {e}")))?;

    emit_agent_event(
        app_handle,
        "agent:tool_attempt_started",
        serde_json::json!({
            "attempt_id": attempt_id,
            "tool_call_id": tool_call_id,
            "attempt_number": attempt_number,
        }),
    );

    Ok(())
}

pub fn finish_tool_attempt(
    app_handle: &AppHandle,
    attempt_id: &str,
    tool_call_id: &str,
    status: &str,
    result: Option<&str>,
    error: Option<&str>,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::finish_tool_call_attempt(&db, attempt_id, status, result, error)
        .map_err(|e| emit_error(app_handle, &format!("Could not finish tool attempt: {e}")))?;

    emit_agent_event(
        app_handle,
        "agent:tool_attempt_finished",
        serde_json::json!({
            "attempt_id": attempt_id,
            "tool_call_id": tool_call_id,
            "status": status,
            "error": error,
        }),
    );

    Ok(())
}

pub fn associate_run_input(
    app_handle: &AppHandle,
    run_id: &str,
    message_id: i64,
) -> Result<(), String> {
    let db = open_conversation_db(app_handle)?;

    storage::set_input_message(&db, run_id, message_id).map_err(|e| {
        emit_error(
            app_handle,
            &format!("Could not associate input message: {e}"),
        )
    })?;

    Ok(())
}

pub fn get_all_global_evidences(app_handle: &AppHandle) -> Result<Vec<GlobalEvidence>, String> {
    let db = open_conversation_db(app_handle)?;
    storage::list_global_evidences(&db).map_err(|e| format!("Could not retrieve playbooks: {e}"))
}

pub fn get_all_evidence_sources(app_handle: &AppHandle) -> Result<Vec<EvidenceSource>, String> {
    let db = open_conversation_db(app_handle)?;
    storage::list_evidence_sources(&db).map_err(|e| format!("Could not retrieve playbooks: {e}"))
}
