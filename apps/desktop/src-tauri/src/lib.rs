use std::{fs, path::Path};

use runtime::{Attachment, McpConfig, McpServerConfig};
use tauri::Manager;
use tauri_plugin_store::StoreExt;

// Read complete MCP configuration.
#[tauri::command]
fn get_mcp_config(app_handle: tauri::AppHandle) -> Result<McpConfig, String> {
    runtime::get_mcp_config(&app_handle).map_err(|e| format!("Could not read MCP config: {e}"))
}

// Save complete MCP configuration.
#[tauri::command]
fn save_mcp_config(app_handle: tauri::AppHandle, config: McpConfig) -> Result<(), String> {
    runtime::save_mcp_config(&app_handle, &config)
        .map_err(|e| format!("Could not save MCP config: {e}"))
}

// Add or update an MCP server.
#[tauri::command]
fn add_mcp_server(
    app_handle: tauri::AppHandle,
    server: McpServerConfig,
) -> Result<McpConfig, String> {
    runtime::add_mcp_server(&app_handle, server)
        .map_err(|e| format!("Could not add MCP server: {e}"))
}

// Remove an MCP server.
#[tauri::command]
fn remove_mcp_server(app_handle: tauri::AppHandle, name: String) -> Result<McpConfig, String> {
    runtime::remove_mcp_server(&app_handle, &name)
        .map_err(|e| format!("Could not remove MCP server: {e}"))
}

#[tauri::command]
async fn ask_agent(
    prompt: String,
    conversation_id: String,
    attachments: Vec<Attachment>,
    run_id: Option<String>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    // Verify that the API key exists.

    let store = app_handle
        .store("settings.json")
        .map_err(|e| format!("Configuration store failed: {e}"))?;

    let key_is_missing = match store.get("HARNESS_MODEL_API_KEY") {
        Some(value) => match value.get("value").and_then(|v| v.as_str()) {
            Some(s) => s.trim().is_empty(),
            None => true,
        },
        None => true,
    };

    if key_is_missing {
        return Err(
            "SETUP_REQUIRED: Google AI Studio API key is missing. Please add your key in Workspace settings.".into()
        );
    }
    let working_dir: String = match store.get("WORKING_DIR") {
        Some(value) => match value.get("value").and_then(|v| v.as_str()) {
            Some(key) if !key.trim().is_empty() => key.to_string(),
            _ => "".to_string(),
        },
        None => "".to_string(),
    };

    // Send the prompt to the selected conversation.

    let result = runtime::handle_agent_request(
        &prompt,
        &conversation_id,
        &working_dir,
        &attachments[..],
        &app_handle,
        run_id.as_deref(),
    )
    .await;

    if result.starts_with("Error:") {
        return Err(result);
    }

    Ok(())
}

// --------------------------------------------------
// CREATE NEW CHAT
// --------------------------------------------------

#[tauri::command]
fn create_chat(app_handle: tauri::AppHandle) -> Result<runtime::Conversation, String> {
    runtime::create_new_conversation(&app_handle)
}

// --------------------------------------------------
// LIST ALL CHATS
// --------------------------------------------------

#[tauri::command]
fn list_chats(app_handle: tauri::AppHandle) -> Result<Vec<runtime::Conversation>, String> {
    runtime::get_conversations(&app_handle)
}

#[tauri::command]
fn get_all_logs(app_handle: tauri::AppHandle) -> Result<Vec<runtime::Log>, String> {
    runtime::get_all_logs(&app_handle)
}

#[tauri::command]
fn get_all_evidence_sources(
    app_handle: tauri::AppHandle,
) -> Result<Vec<runtime::EvidenceSource>, String> {
    runtime::get_all_evidence_sources(&app_handle)
}

#[tauri::command]
fn get_all_global_evidences(
    app_handle: tauri::AppHandle,
) -> Result<Vec<runtime::GlobalEvidence>, String> {
    runtime::get_all_global_evidences(&app_handle)
}

#[tauri::command]
fn list_active_chats(app_handle: tauri::AppHandle) -> Result<Vec<runtime::Conversation>, String> {
    runtime::get_active_conversations(&app_handle)
}

// --------------------------------------------------
// GET MESSAGES FOR A CHAT
// --------------------------------------------------

#[tauri::command]
fn get_chat_messages(
    conversation_id: String,
    app_handle: tauri::AppHandle,
) -> Result<Vec<runtime::Message>, String> {
    runtime::get_chat_messages(&app_handle, &conversation_id)
}

#[tauri::command]
fn get_chat_messages_from_id(
    from_message_id: i64,
    app_handle: tauri::AppHandle,
) -> Result<Vec<runtime::Message>, String> {
    runtime::get_chat_messages_from_id(&app_handle, from_message_id)
}

// --------------------------------------------------
// DELETE CHAT
// --------------------------------------------------

#[tauri::command]
fn delete_chat(conversation_id: String, app_handle: tauri::AppHandle) -> Result<(), String> {
    runtime::delete_chat(&app_handle, &conversation_id)
}

#[tauri::command]
fn delete_chat_before(cutoff_timestamp: i64, app_handle: tauri::AppHandle) -> Result<(), String> {
    runtime::delete_chat_before(&app_handle, cutoff_timestamp)
}

#[tauri::command]
fn get_all_reports(app_handle: tauri::AppHandle) -> Result<Vec<runtime::Report>, String> {
    runtime::get_all_reports(&app_handle)
}

#[tauri::command]
async fn get_all_tools(app_handle: tauri::AppHandle) -> Result<Vec<runtime::McpTool>, String> {
    let result = runtime::get_all_tools(&app_handle).await;
    result
}

#[tauri::command]
fn create_playbook(
    app_handle: tauri::AppHandle,
    name: String,
    content: String,
) -> Result<runtime::Playbook, String> {
    runtime::create_new_playbook(&app_handle, name, content)
}

#[tauri::command]
fn get_all_playbooks(app_handle: tauri::AppHandle) -> Result<Vec<runtime::Playbook>, String> {
    runtime::get_all_playbooks(&app_handle)
}

#[tauri::command]
fn get_playbook_by_id(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<runtime::PlaybookContent, String> {
    runtime::get_playbook_by_id(&app_handle, &id)
}

#[tauri::command]
fn export_playbook(
    app_handle: tauri::AppHandle,
    id: String,
    destination: String,
) -> Result<(), String> {
    runtime::export_existing_playbook(&app_handle, &id, std::path::PathBuf::from(destination))
}

#[tauri::command]
fn update_playbook(
    app_handle: tauri::AppHandle,
    id: String,
    name: String,
    content: String,
) -> Result<runtime::Playbook, String> {
    runtime::update_existing_playbook(&app_handle, &id, name, content)
}

#[tauri::command]
fn delete_playbook(app_handle: tauri::AppHandle, id: String) -> Result<(), String> {
    runtime::delete_existing_playbook(&app_handle, &id)
}

#[tauri::command]
fn log_to_terminal(message: String) {
    println!("Frontend :{}", message);
}

#[tauri::command]
fn list_agent_runs(
    app_handle: tauri::AppHandle,
    conversation_id: String,
) -> Result<Vec<runtime::AgentRun>, String> {
    runtime::list_agent_runs(&app_handle, &conversation_id)
}

#[tauri::command]
fn get_agent_run(
    app_handle: tauri::AppHandle,
    run_id: String,
) -> Result<runtime::AgentRun, String> {
    runtime::get_agent_run(&app_handle, &run_id)
}

#[tauri::command]
fn list_interrupted_runs(app_handle: tauri::AppHandle) -> Result<Vec<runtime::AgentRun>, String> {
    runtime::list_interrupted_runs(&app_handle)
}
#[tauri::command]
fn get_recovery_info(
    app_handle: tauri::AppHandle,
    conversation_id: String,
) -> Result<Option<(String, String)>, String> {
    runtime::get_recovery_info(&app_handle, &conversation_id)
}

#[tauri::command]
fn get_agent_steps(
    app_handle: tauri::AppHandle,
    run_id: String,
) -> Result<Vec<runtime::AgentStep>, String> {
    runtime::get_agent_steps(&app_handle, &run_id)
}

#[tauri::command]
fn start_agent_step(
    app_handle: tauri::AppHandle,
    run_id: String,
    step_type: String,
    input: Option<String>,
    metadata: Option<String>,
) -> Result<String, String> {
    runtime::start_agent_step(
        &app_handle,
        &run_id,
        &step_type,
        input.as_deref(),
        metadata.as_deref(),
    )
}

#[tauri::command]
fn finish_agent_step(
    app_handle: tauri::AppHandle,
    run_id: String,
    step_id: String,
    status: String,
    output: Option<String>,
    error: Option<String>,
) -> Result<(), String> {
    runtime::finish_agent_step(
        &app_handle,
        &run_id,
        &step_id,
        &status,
        output.as_deref(),
        error.as_deref(),
    )
}

#[tauri::command]
fn get_pending_tool_calls(
    app_handle: tauri::AppHandle,
    run_id: String,
) -> Result<Vec<runtime::PendingToolCall>, String> {
    runtime::get_pending_tool_calls(&app_handle, &run_id)
}

#[tauri::command]
fn register_pending_tool_call(
    app_handle: tauri::AppHandle,
    id: String,
    run_id: String,
    step_id: String,
    tool_name: String,
    server_name: String,
    arguments: String,
    idempotency_key: Option<String>,
) -> Result<(), String> {
    runtime::register_pending_tool_call(
        &app_handle,
        &id,
        &run_id,
        &step_id,
        &tool_name,
        &server_name,
        &arguments,
        idempotency_key.as_deref(),
    )
}

#[tauri::command]
fn set_pending_tool_status(
    app_handle: tauri::AppHandle,
    run_id: String,
    step_id: String,
    tool_call_id: String,
    status: String,
    result: Option<String>,
    error: Option<String>,
) -> Result<(), String> {
    runtime::set_pending_tool_status(
        &app_handle,
        &run_id,
        &step_id,
        &tool_call_id,
        &status,
        result.as_deref(),
        error.as_deref(),
    )
}

#[tauri::command]
fn retry_tool_call(
    app_handle: tauri::AppHandle,
    tool_call_id: String,
    confirmed: bool,
) -> Result<(), String> {
    runtime::retry_tool_call(&app_handle, &tool_call_id, confirmed)
}

#[tauri::command]
fn skip_tool_call(app_handle: tauri::AppHandle, tool_call_id: String) -> Result<(), String> {
    runtime::skip_tool_call(&app_handle, &tool_call_id)
}

#[tauri::command]
fn start_tool_attempt(
    app_handle: tauri::AppHandle,
    attempt_id: String,
    tool_call_id: String,
    attempt_number: i64,
    input_snapshot: String,
) -> Result<(), String> {
    runtime::start_tool_attempt(
        &app_handle,
        &attempt_id,
        &tool_call_id,
        attempt_number,
        &input_snapshot,
    )
}

#[tauri::command]
fn finish_tool_attempt(
    app_handle: tauri::AppHandle,
    attempt_id: String,
    tool_call_id: String,
    status: String,
    result: Option<String>,
    error: Option<String>,
) -> Result<(), String> {
    runtime::finish_tool_attempt(
        &app_handle,
        &attempt_id,
        &tool_call_id,
        &status,
        result.as_deref(),
        error.as_deref(),
    )
}

#[tauri::command]
fn start_agent_run(
    app_handle: tauri::AppHandle,
    run_id: String,
    conversation_id: String,
    trigger_type: String,
    provider: String,
    model: String,
    parent_run_id: Option<String>,
) -> Result<(), String> {
    runtime::start_agent_run(
        &app_handle,
        &run_id,
        &conversation_id,
        &trigger_type,
        &provider,
        &model,
        parent_run_id.as_deref(),
    )
}

#[tauri::command]
fn set_agent_run_status(
    app_handle: tauri::AppHandle,
    run_id: String,
    conversation_id: String,
    status: String,
    error: Option<String>,
) -> Result<(), String> {
    runtime::set_agent_run_status(
        &app_handle,
        &run_id,
        &conversation_id,
        &status,
        error.as_deref(),
    )
}

#[tauri::command]
fn finish_agent_run(
    app_handle: tauri::AppHandle,
    run_id: String,
    conversation_id: String,
) -> Result<(), String> {
    runtime::finish_agent_run(&app_handle, &run_id, &conversation_id)
}

#[tauri::command]
fn cancel_agent_run(app_handle: tauri::AppHandle, run_id: String) -> Result<(), String> {
    runtime::cancel_agent_run(&app_handle, &run_id)
}

#[tauri::command]
fn resume_agent_run(app_handle: tauri::AppHandle, run_id: String) -> Result<(), String> {
    runtime::resume_agent_run(&app_handle, &run_id)
}


#[tauri::command]
fn create_agent_dir(_app_handle: tauri::AppHandle, working_dir: String,conversation_id : String) -> Result<(), String> {
    println!("Creating the Directory {}", working_dir);
    let path  = Path::new(&working_dir).join(&conversation_id);
    if !path.starts_with(&working_dir) {
        return Err("Access Denied: Invalid Path".to_string());
    }
    fs::create_dir_all(path).map_err(|err| format!("Failed to create Directory{}",err.to_string()))?;
    Ok(())
}

#[tauri::command]
fn associate_run_input(
    app_handle: tauri::AppHandle,
    run_id: String,
    message_id: i64,
) -> Result<(), String> {
    runtime::associate_run_input(&app_handle, &run_id, message_id)
}

// --------------------------------------------------
// APPLICATION ENTRY POINT
// --------------------------------------------------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Single instance plugin.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        // Settings storage.
        .plugin(tauri_plugin_store::Builder::new().build())
        // External URL opener.
        .plugin(tauri_plugin_opener::init())
        // Dialog opener.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        // Register frontend commands.
        .invoke_handler(tauri::generate_handler![
            ask_agent,
            create_chat,
            list_chats,
            list_active_chats,
            get_all_logs,
            get_all_evidence_sources,
            get_all_global_evidences,
            get_chat_messages,
            delete_chat,
            delete_chat_before,
            get_all_reports,
            get_all_tools,
            log_to_terminal,
            create_playbook,
            get_all_playbooks,
            get_playbook_by_id,
            update_playbook,
            delete_playbook,
            export_playbook,
            get_mcp_config,
            save_mcp_config,
            add_mcp_server,
            remove_mcp_server,
            list_agent_runs,
            get_agent_run,
            list_interrupted_runs,
            start_agent_run,
            set_agent_run_status,
            finish_agent_run,
            cancel_agent_run,
            resume_agent_run,
            // Agent steps
            get_agent_steps,
            start_agent_step,
            finish_agent_step,
            // Tool calls
            get_pending_tool_calls,
            register_pending_tool_call,
            set_pending_tool_status,
            retry_tool_call,
            skip_tool_call,
            // Tool attempts
            start_tool_attempt,
            finish_tool_attempt,
            // Artifacts
            // Run input
            associate_run_input,
            get_recovery_info,
            get_chat_messages_from_id,
            create_agent_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
