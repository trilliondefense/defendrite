use crate::{emit_agent_event, storage};
use rusqlite::Connection;
use tauri::AppHandle;

pub fn resume_agent_run(
    app_handle: &AppHandle,
    conn: &mut Connection,
    run_id: &str,
) -> Result<(), String> {

    // 1. Load existing run.
    let run = storage::get_agent_run(conn, run_id)
        .map_err(|e| format!("Could not retrieve agent run: {e}"))?;

    // 2. Validate status.
    if !matches!(
        run.status.as_str(),
        "interrupted" | "needs_attention" | "waiting_for_tool"
    ) {
        return Err(format!(
            "Cannot resume run with status: {}",
            run.status
        ));
    }

    // 3. Check cancellation.
    if storage::is_cancellation_requested(conn, run_id)
        .map_err(|e| format!("Could not check cancellation: {e}"))?
    {
        return Err("Run cancellation has been requested".into());
    }

    // 4. Load execution steps.
    let steps = storage::get_agent_steps(conn, run_id)
        .map_err(|e| format!("Could not retrieve agent steps: {e}"))?;

    if steps.is_empty() {
        return Err("No execution steps found for this run".into());
    }

    // 5. Load pending tool calls.
    let tool_calls = storage::get_pending_tool_calls(conn, run_id)
        .map_err(|e| format!("Could not retrieve pending tool calls: {e}"))?;

    // 6. Validate tool execution states.
    for call in &tool_calls {
        match call.status.as_str() {

            "running" | "unknown" => {
                return Err(format!(
                    "Tool call {} requires execution verification.",
                    call.id
                ));
            }

            "failed" => {
                return Err(format!(
                    "Tool call {} failed and requires intervention.",
                    call.id
                ));
            }

            "pending" => {
                // Manual calls are allowed because the user
                // explicitly requested resuming this run.
                //
                // The execution loop will execute these calls
                // using their persisted arguments.
            }

            "completed" => {
                // Already completed. Never execute again.
            }

            status => {
                return Err(format!(
                    "Tool call {} has unsupported status: {}",
                    call.id,
                    status
                ));
            }
        }
    }

    // 7. Load artifacts.
    let artifacts = storage::get_run_artifacts(conn, run_id)
        .map_err(|e| format!("Could not retrieve run artifacts: {e}"))?;

    // 8. Update run status.
    storage::update_run_status(conn, run_id, "running", None)
        .map_err(|e| format!("Could not update run status: {e}"))?;

    // 9. Emit resume event.
    emit_agent_event(
        app_handle,
        "agent:run_resumed",
        serde_json::json!({
            "run_id": run.id,
            "conversation_id": run.conversation_id,
            "current_step": run.current_step,
            "resume_count": run.resume_count + 1,
            "artifact_count": artifacts.len(),
        }),
    );

    Ok(())
}
