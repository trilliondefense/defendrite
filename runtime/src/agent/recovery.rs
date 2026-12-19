
use rusqlite::Connection;
use tauri::AppHandle;
use crate::{emit_agent_event, storage};

pub fn resume_agent_run(
    app_handle: &AppHandle,
    conn: &mut Connection,
    run_id: &str,
) -> Result<(), String> {
    // 1. Load the existing run.
    let run = storage::get_agent_run(conn, run_id)
        .map_err(|e| format!("Could not retrieve agent run: {e}"))?;

    // 2. Validate run status.
    if run.status != "interrupted" && run.status != "needs_attention" {
        return Err(format!(
            "Cannot resume run with status: {}",
            run.status
        ));
    }

    // 3. Check cancellation request.
    let cancelled = storage::is_cancellation_requested(conn, run_id)
        .map_err(|e| format!("Could not check cancellation: {e}"))?;

    if cancelled {
        return Err("Run cancellation has been requested".to_string());
    }

    // 4. Load execution steps.
    let steps = storage::get_agent_steps(conn, run_id)
        .map_err(|e| format!("Could not retrieve agent steps: {e}"))?;

    // 5. Load pending tool calls.
    let tool_calls = storage::get_pending_tool_calls(conn, run_id)
        .map_err(|e| format!("Could not retrieve pending tool calls: {e}"))?;

    // 6. Load execution artifacts.
    let artifacts = storage::get_run_artifacts(conn, run_id)
        .map_err(|e| format!("Could not retrieve run artifacts: {e}"))?;

    // 7. Validate unresolved tool calls.
    for tool_call in &tool_calls {
        if tool_call.status == "running" {
            return Err(format!(
                "Tool call {} has an unresolved execution state. Verification is required.",
                tool_call.id
            ));
        }

        if tool_call.status == "unknown" {
            return Err(format!(
                "Tool call {} has an unknown execution outcome. Verification is required.",
                tool_call.id
            ));
        }
    }

    // 8. Restore execution context.
    let execution_context = run.execution_context
        .as_deref()
        .ok_or_else(|| "Run execution context is missing".to_string())?;

    if execution_context.is_empty() {
        return Err("Run execution context is empty".to_string());
    }

    // 9. Verify that the run has recoverable execution history.
    if steps.is_empty() {
        return Err("No execution steps found for this run".to_string());
    }

    // 10. Check for unresolved tool calls requiring user intervention.
    let needs_attention = tool_calls.iter().any(|tool_call| {
        tool_call.status == "failed"
            || (
                tool_call.status == "pending"
                && tool_call.retry_policy == "manual"
            )
    });

    if needs_attention {
        return Err(
            "Run has pending tool calls requiring user intervention".to_string()
        );
    }

    // 11. Update run status.
    storage::update_run_status(
        conn,
        run_id,
        "running",
        None,
    )
    .map_err(|e| format!("Could not update run status: {e}"))?;

    // 12. Emit resume event.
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
