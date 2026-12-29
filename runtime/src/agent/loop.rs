use crate::open_conversation_db;
use crate::storage;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::storage::models::ToolCacheEntry;
use crate::{
    agent::{
        compaction::build_summary_prompt,
        context::{AgentResult, ContextConfig, ContextManager},
    },
    mcp::manager,
    providers::{gemini, ollama},
};
use std::prelude::v1::Some;

const SYSTEM_PROMPT: &str = include_str!("system_prompt.md");
use sha2::{Digest, Sha256};
use std::fmt::Write;
fn cache_hash(value: &str) -> String {
    let hash = Sha256::digest(value.as_bytes());
    let mut hex = String::with_capacity(hash.len() * 2);
    for byte in hash {
        write!(&mut hex, "{:02x}", byte).unwrap();
    }
    hex
}

pub async fn run(
    mut contents: Vec<Value>,
    api_key: &str,
    model: &str,
    provider: String,
    initial_summary: String,
    summarized_messages: usize,
    app_handle: &AppHandle,
    run_id: &str,
    conversation_id: &str,
) -> Result<AgentResult, Box<dyn std::error::Error + Send + Sync>> {
    const MAX_ITERATIONS: usize = 8;

    let provider = provider.trim().to_lowercase();

    println!("Selected AI provider: {}", provider);
    println!("Selected model: {}", model);

    // 1. Initialize MCP.
    let mcp_manager = manager::McpManager::global(app_handle)?;
    let mcp_tools = mcp_manager.discover_tools().await?;

    println!("Available MCP tools: {mcp_tools:#?}");

    // 2. HTTP client.
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(600))
        .build()?;

    // 3. Provider tools.
    let provider_tools = match provider.as_str() {
        "google" | "gemini" => gemini::convert_tools(&mcp_tools),
        "ollama" => ollama::convert_tools(&mcp_tools),
        _ => {
            return Err(format!("Unsupported provider: {}", provider).into());
        }
    };

    // 4. Context manager.
    let mut context = ContextManager::with_summary(
        ContextConfig::default(),
        initial_summary,
        summarized_messages,
    );

    println!("Context window: {} tokens", context.config().max_tokens);

    // 5. Provider-specific history.
    let mut ollama_messages = if provider == "ollama" {
        convert_contents_to_ollama(&contents)
    } else {
        Vec::new()
    };

    let tools_value = serde_json::to_value(&provider_tools).unwrap_or(Value::Null);

    // 6. Agent execution loop.
    for iteration in 0..MAX_ITERATIONS {
        println!("Agent iteration: {}", iteration + 1);

        // Check cancellation.
        {
            let db = open_conversation_db(app_handle)?;

            if storage::is_cancellation_requested(&db, run_id)? {
                drop(db);

                let db = open_conversation_db(app_handle)?;

                storage::update_run_status(
                    &db,
                    run_id,
                    "cancelled",
                    Some("Cancellation requested"),
                )?;

                return Err("Agent run cancelled".into());
            }
        }

        // Get active history.
        let active_history = if provider == "ollama" {
            &ollama_messages
        } else {
            &contents
        };

        let effective_system_prompt = context.build_system_prompt(SYSTEM_PROMPT);

        // 7. Context compaction.
        if context.should_compact(&effective_system_prompt, active_history, &tools_value) {
            println!("Starting context compaction.");
            app_handle
                .emit("status-update", "Building a compact summary!")
                .unwrap();

            let batch = context
                .prepare_compaction(active_history)
                .ok_or_else(|| "No safe context compaction boundary available")?;

            // Persist compaction checkpoint.
            let summary_step_id;

            {
                let mut db = open_conversation_db(app_handle)?;

                summary_step_id = storage::create_agent_step(
                    &mut db,
                    run_id,
                    "context_compaction",
                    Some(&serde_json::to_string(&batch.messages)?),
                    None,
                )?;
            }

            // Build summary prompt.
            let summary_prompt = build_summary_prompt(
                &context.summary().content,
                &batch.messages,
                context.summary_max_tokens(),
            );

            // Summarization must not access MCP tools.
            let summary_result = match provider.as_str() {
                "google" | "gemini" => {
                    let summary_contents = vec![json!({
                        "role": "user",
                        "parts": [{
                            "text": summary_prompt
                        }]
                    })];
                    let normalized_contents = normalize_gemini_history(&summary_contents);

                    let response = gemini::generate(
                        &client,
                        api_key,
                        model,
                        &normalized_contents,
                        &gemini::convert_tools(&[]),
                        "You are a conversation summarization engine. \
                        Return only the requested summary. \
                        Do not call tools.",
                        app_handle,
                    )
                    .await?;
                    if response
                        .parts
                        .iter()
                        .any(|part| part.get("functionCall").is_some())
                    {
                        return Err("Summarization unexpectedly requested a tool".into());
                    }

                    response.text
                }

                "ollama" => {
                    let summary_messages = vec![json!({
                        "role": "user",
                        "content": summary_prompt
                    })];

                    let response = ollama::generate(
                        &client,
                        "http://localhost:11434",
                        model,
                        &summary_messages,
                        &ollama::convert_tools(&[]),
                        "You are a conversation summarization engine. \
                         Return only the requested summary. \
                         Do not call tools.",
                        app_handle,
                    )
                    .await?;

                    if !response.tool_calls.is_empty() {
                        return Err("Summarization unexpectedly requested a tool".into());
                    }

                    response.text
                }

                _ => unreachable!(),
            };

            if summary_result.trim().is_empty() {
                let db = open_conversation_db(app_handle)?;

                storage::update_agent_step(
                    &db,
                    &summary_step_id,
                    "failed",
                    None,
                    Some("Empty context summary"),
                )?;

                return Err("Context summary was empty".into());
            }

            // Update rolling summary.
            context.update_summary(summary_result, batch.compacted_count);

            // Replace old history with remaining messages.
            match provider.as_str() {
                "google" | "gemini" => {
                    contents = batch.remaining;
                }

                "ollama" => {
                    ollama_messages = batch.remaining;
                }

                _ => unreachable!(),
            }

            // Persist updated summary and checkpoint.
            {
                let db = open_conversation_db(app_handle)?;

                storage::update_agent_step(
                    &db,
                    &summary_step_id,
                    "completed",
                    Some(&context.summary().content),
                    None,
                )?;

                storage::save_context_summary(
                    &db,
                    conversation_id,
                    &context.summary().content,
                    context.summary().summarized_messages,
                )?;
            }

            println!(
                "Context compaction completed. Total summarized messages: {}",
                context.summary().summarized_messages
            );
        }

        // 8. Recalculate context budget.
        let effective_system_prompt = context.build_system_prompt(SYSTEM_PROMPT);

        let active_history = if provider == "ollama" {
            &ollama_messages
        } else {
            &contents
        };

        if !context.fits_context(&effective_system_prompt, active_history, &tools_value) {
            return Err("Context exceeds input budget after compaction".into());
        }

        // 9. Persist LLM request checkpoint.
        let llm_step_id;

        {
            let mut db = open_conversation_db(app_handle)?;

            llm_step_id = storage::create_agent_step(
                &mut db,
                run_id,
                "llm_request",
                Some(&serde_json::to_string(active_history)?),
                Some(
                    &json!({
                        "provider": provider,
                        "model": model,
                        "iteration": iteration + 1
                    })
                    .to_string(),
                ),
            )?;

            storage::update_run_status(&db, run_id, "running", None)?;
        }

        // 10. Generate model response.
        let normalized_contents = normalize_gemini_history(&contents);

        let generation_result = match provider.as_str() {
            "google" | "gemini" => gemini::generate(
                &client,
                api_key,
                model,
                &normalized_contents,
                &provider_tools,
                &effective_system_prompt,
                app_handle,
            )
            .await
            .map(|response| {
                // Keep your existing response handling here.
                let calls = response
                    .parts
                    .iter()
                    .filter_map(|part| {
                        let call = part.get("functionCall")?;

                        Some((
                            call.get("name")?.as_str()?.to_string(),
                            call.get("args").cloned().unwrap_or_else(|| json!({})),
                        ))
                    })
                    .collect::<Vec<_>>();

                let assistant_message = if !calls.is_empty() {
                    Some(json!({
                        "role": "model",
                        "parts": response.parts
                    }))
                } else {
                    None
                };

                (response.text, calls, assistant_message)
            }),

            "ollama" => ollama::generate(
                &client,
                "http://localhost:11434",
                model,
                &ollama_messages,
                &provider_tools,
                &effective_system_prompt,
                app_handle,
            )
            .await
            .map(|response| {
                println!("Ollama thinking: {}", response.thinking);

                let calls = response
                    .tool_calls
                    .iter()
                    .filter_map(|call| {
                        let function = call.get("function")?;

                        Some((
                            function.get("name")?.as_str()?.to_string(),
                            function
                                .get("arguments")
                                .cloned()
                                .unwrap_or_else(|| json!({})),
                        ))
                    })
                    .collect::<Vec<_>>();

                let assistant_message = if !calls.is_empty() {
                    Some(response.message.clone())
                } else {
                    None
                };

                (response.text, calls, assistant_message)
            }),

            _ => unreachable!(),
        };

        app_handle.emit("status-update", "Thinking...").unwrap();
        let (response_text, tool_calls, assistant_message) = match generation_result {
            Ok(response) => response,

            Err(error) => {
                let db = open_conversation_db(app_handle)?;

                storage::update_agent_step(
                    &db,
                    &llm_step_id,
                    "interrupted",
                    None,
                    Some(&error.to_string()),
                )?;

                storage::update_run_status(&db, run_id, "interrupted", Some(&error.to_string()))?;

                return Err(error);
            }
        };

        // 11. Persist complete assistant response before tool execution.
        {
            let db = open_conversation_db(app_handle)?;

            let assistant_output = json!({
                "text": response_text,
                "tool_calls": tool_calls,
                "provider_message": assistant_message
            });

            storage::update_agent_step(
                &db,
                &llm_step_id,
                "completed",
                Some(&assistant_output.to_string()),
                None,
            )?;

            // Persist assistant message and tool calls.
            let tool_calls_json = if tool_calls.is_empty() {
                None
            } else {
                Some(serde_json::to_string(&tool_calls)?)
            };

            storage::save_message(
                &db,
                conversation_id,
                "assistant",
                &response_text,
                tool_calls_json.as_deref(),
                None,
                None,
                None,
            )?;
            // storage::save_message(
            //     &db,
            //     conversation_id,
            //     "assistant",
            //     &response_text,
            //     if tool_calls.is_empty() {
            //         None
            //     } else {
            //         Some(&serde_json::to_string(&tool_calls)?)
            //     },
            //     None,
            // )?;

            // Preserve complete provider message in memory.
            if let Some(message) = &assistant_message {
                match provider.as_str() {
                    "google" | "gemini" => {
                        contents.push(message.clone());
                    }

                    "ollama" => {
                        ollama_messages.push(message.clone());
                    }

                    _ => unreachable!(),
                }
            }
        }

        // 12. Final response.
        if tool_calls.is_empty() {
            if response_text.trim().is_empty() {
                let db = open_conversation_db(app_handle)?;

                storage::update_run_status(
                    &db,
                    run_id,
                    "failed",
                    Some("Provider returned an empty response"),
                )?;

                return Err(format!("{} returned an empty response", provider).into());
            }

            let mut db = open_conversation_db(app_handle)?;

            // Persist latest context summary.
            storage::save_context_summary(
                &db,
                conversation_id,
                &context.summary().content,
                context.summary().summarized_messages,
            )?;

            // Mark run completed and conversation idle.
            storage::complete_run(&mut db, run_id, conversation_id)?;
            app_handle.emit("status-update", "Done").unwrap();

            return Ok(AgentResult {
                answer: response_text,
                context_summary: context.summary().content.clone(),
                summarized_messages: context.summary().summarized_messages,
            });
        }

        println!("Model requested {} tool call(s)", tool_calls.len());

        // 13. Execute MCP tool calls.
        for (name, args) in tool_calls {
            println!("Executing MCP tool: {}", name);
            println!("Arguments: {}", args);
            app_handle
                .emit("status-update", format!("Executing tool call {name}"))
                .unwrap();

            // Check cancellation before executing each tool.
            {
                let db = open_conversation_db(app_handle)?;

                if storage::is_cancellation_requested(&db, run_id)? {
                    drop(db);

                    let db = open_conversation_db(app_handle)?;

                    storage::update_run_status(
                        &db,
                        run_id,
                        "cancelled",
                        Some("Cancellation requested"),
                    )?;

                    return Err("Agent run cancelled".into());
                }
            }

            // Resolve MCP tool.
            let tool = match mcp_tools.iter().find(|tool| tool.name == name) {
                Some(tool) => tool,

                None => {
                    let db = open_conversation_db(app_handle)?;

                    storage::update_run_status(
                        &db,
                        run_id,
                        "needs_attention",
                        Some(&format!("Unknown MCP tool: {}", name)),
                    )?;

                    return Err(format!("Unknown MCP tool: {}", name).into());
                }
            };

            let server_name = tool.server.clone();

            let is_cachable = tool.is_cachable.clone();

            let tool_call_id = uuid::Uuid::new_v4().to_string();

            let tool_step_id;
            // 14. Persist pending tool call.
            {
                let mut db = open_conversation_db(app_handle)?;

                tool_step_id = storage::create_agent_step(
                    &mut db,
                    run_id,
                    "tool_call",
                    Some(&serde_json::to_string(&args)?),
                    Some(
                        &json!({
                            "tool_name": name,
                            "server_name": server_name
                        })
                        .to_string(),
                    ),
                )?;

                storage::create_pending_tool_call(
                    &db,
                    &tool_call_id,
                    run_id,
                    &tool_step_id,
                    &name,
                    &server_name,
                    &serde_json::to_string(&args)?,
                    None,
                )?;

                storage::update_run_status(&db, run_id, "waiting_for_tool", None)?;
            }

            // 15. Check cache before executing MCP tool.

            let canonical_args = serde_json::to_string(&args)?;
            let args_hash = cache_hash(&canonical_args);

            // For tools without external inputs, arguments form the fingerprint.
            // Tools depending on external state need a real input fingerprint.
            let input_fingerprint = args_hash.clone();

            let cache_allowed: bool = is_cachable.unwrap_or(false);

            let cached_result = if cache_allowed {
                let db = open_conversation_db(app_handle)?;

                storage::get_tool_cache(
                    &db,
                    &server_name,
                    &name,
                    &canonical_args,
                    &input_fingerprint,
                )?
            } else {
                None
            };

            let mut attempt_id: Option<String> = None;
            let current_tool_call_name = name.clone();
            let current_tool_call_args = args.clone();

            let (response_body, tool_status, attempt_status, error_text) =
                if let Some(cached) = cached_result {
                    println!("Tool cache HIT: {}", name);

                    match cached.output {
                        Some(output) => {
                            let body: Value = serde_json::from_str(&output)?;

                            (body, "completed", "completed", None)
                        }

                        None => {
                            return Err("Cached output is unavailable".into());
                        }
                    }
                } else {
                    println!("Tool cache MISS: {}", name);

                    let new_attempt_id = uuid::Uuid::new_v4().to_string();

                    {
                        let db = open_conversation_db(app_handle)?;

                        storage::create_tool_call_attempt(
                            &db,
                            &new_attempt_id,
                            &tool_call_id,
                            1,
                            &canonical_args,
                        )?;
                    }

                    attempt_id = Some(new_attempt_id);
                    let tool_result = mcp_manager
                        .execute_tool(&server_name, &name, args.clone())
                        .await;

                    match tool_result {
                        Ok(value) => {
                            let body = match value {
                                Value::Object(_) => value,
                                other => json!({ "content": other }),
                            };

                            // Save successful cacheable results.
                            if cache_allowed {
                                let now = storage::current_timestamp();
                                let output = body.to_string();
                                let size_bytes = output.len() as i64;

                                let entry = ToolCacheEntry {
                                    cache_key: uuid::Uuid::new_v4().to_string(),
                                    server_name: server_name.clone(),
                                    tool_name: name.clone(),
                                    canonical_args: canonical_args.clone(),
                                    args_hash: args_hash.clone(),
                                    input_fingerprint: input_fingerprint.clone(),
                                    tool_version: None,
                                    processor_version: None,
                                    output: Some(output),
                                    output_blob_path: None,
                                    output_hash: None,
                                    created_at: now,
                                    last_accessed_at: now,
                                    expires_at: Some(now + 3600),
                                    size_bytes: size_bytes,
                                };

                                let db = open_conversation_db(app_handle)?;

                                storage::save_tool_cache(&db, &entry)?;
                            }

                            (body, "completed", "completed", None)
                        }

                        Err(error) => {
                            let message = error.to_string();

                            eprintln!("MCP tool execution failed: {}", message);

                            (
                                json!({ "error": message }),
                                "failed",
                                "failed",
                                Some(message),
                            )
                        }
                    }
                };

            println!("MCP tool result: {}", response_body);
            app_handle
                .emit("status-update", format!("Done Executing {name}"))
                .unwrap();

            // 16. Persist tool result immediately.
            {
                let db = open_conversation_db(app_handle)?;

                let result_json = response_body.to_string();

                // Only actual executions have attempts.
                if let Some(attempt_id) = &attempt_id {
                    storage::finish_tool_call_attempt(
                        &db,
                        attempt_id,
                        attempt_status,
                        Some(&result_json),
                        error_text.as_deref(),
                    )?;
                }

                storage::update_pending_tool_call(
                    &db,
                    &tool_call_id,
                    tool_status,
                    Some(&result_json),
                    error_text.as_deref(),
                )?;

                storage::update_agent_step(
                    &db,
                    &tool_step_id,
                    if tool_status == "completed" {
                        "completed"
                    } else {
                        "failed"
                    },
                    Some(&result_json),
                    error_text.as_deref(),
                )?;

                storage::save_message(
                    &db,
                    conversation_id,
                    "tool",
                    &result_json,
                    None,
                    Some(&tool_call_id),
                    Some(&current_tool_call_name),
                    Some(&current_tool_call_args),
                )?;

                storage::update_run_status(&db, run_id, "running", None)?;
            }
            // 17. Append tool result to provider history.
            match provider.as_str() {
                "google" | "gemini" => {
                    contents.push(json!({
                        "role": "user",
                        "parts": [{
                            "function_response": {
                                "name": name,
                                "response": response_body
                            }
                        }]
                    }));
                }

                "ollama" => {
                    ollama_messages.push(json!({
                        "role": "tool",
                        "content": response_body.to_string()
                    }));
                }

                _ => unreachable!(),
            }
        }

        // Next iteration continues with the updated tool history.
    }

    // 18. Maximum iterations reached.
    {
        let db = open_conversation_db(app_handle)?;

        storage::update_run_status(
            &db,
            run_id,
            "failed",
            Some("Agent exceeded maximum tool-call iterations"),
        )?;

        db.execute(
            "
            UPDATE conversations
            SET status = 'interrupted',
                updated_at = ?1
            WHERE id = ?2
              AND active_run_id = ?3
            ",
            rusqlite::params![storage::current_timestamp(), conversation_id, run_id],
        )?;
    }

    Err("Agent exceeded maximum tool-call iterations".into())
}

fn normalize_gemini_history(contents: &[Value]) -> Vec<Value> {
    let mut normalized = Vec::new();

    for message in contents {
        let Some(role) = message.get("role").and_then(Value::as_str) else {
            continue;
        };

        match role {
            "user" | "assistant" | "model" => {
                let gemini_role = if role == "user" { "user" } else { "model" };

                let parts = message
                    .get("parts")
                    .and_then(Value::as_array)
                    .cloned()
                    .or_else(|| {
                        message
                            .get("content")
                            .and_then(Value::as_str)
                            .map(|text| vec![json!({"text": text})])
                    });

                if let Some(parts) = parts {
                    // Remove empty text-only parts.
                    let parts: Vec<Value> = parts
                        .into_iter()
                        .filter(|part| {
                            !part
                                .get("text")
                                .and_then(Value::as_str)
                                .is_some_and(|text| text.trim().is_empty())
                        })
                        .collect();

                    if !parts.is_empty() {
                        normalized.push(json!({
                            "role": gemini_role,
                            "parts": parts
                        }));
                    }
                }
            }

            "tool" => {
                // Your actual persisted tool response is inside parts[0].text.
                let raw = message
                    .get("parts")
                    .and_then(Value::as_array)
                    .and_then(|parts| parts.first())
                    .and_then(|part| part.get("text"))
                    .and_then(Value::as_str)
                    .or_else(|| message.get("content").and_then(Value::as_str));

                if let Some(raw) = raw {
                    let parsed = serde_json::from_str::<Value>(raw).ok();

                    println!("[GEMINI] Parsed tool message: {:?}", parsed);

                    // IMPORTANT:
                    // Your current persisted format contains a serialized
                    // CallToolResult debug representation, not structured JSON.
                    // Don't invent a function name or response structure.
                    if let Some(data) = parsed {
                        if let Some(name) = data
                            .get("tool_name")
                            .or_else(|| data.get("name"))
                            .and_then(Value::as_str)
                        {
                            let result = data
                                .get("content")
                                .or_else(|| data.get("result"))
                                .unwrap_or(&Value::Null);

                            normalized.push(json!({
                                "role": "user",
                                "parts": [{
                                    "functionResponse": {
                                        "name": name,
                                        "response": result
                                    }
                                }]
                            }));
                        } else {
                            println!("[GEMINI] Tool message has no function name. Skipping.");
                        }
                    }
                }
            }

            _ => {}
        }
    }

    normalized
}

/// Convert Gemini-style conversation history into Ollama messages.
///
/// Handles:
/// - User messages
/// - Assistant text
/// - Assistant function calls
/// - Function responses
///
/// Maintains the original conversation order.
fn convert_contents_to_ollama(contents: &[Value]) -> Vec<Value> {
    let mut messages = Vec::new();

    for content in contents {
        let role = content.get("role").and_then(Value::as_str);

        let parts = match content.get("parts").and_then(Value::as_array) {
            Some(parts) => parts,
            None => continue,
        };

        match role {
            // ======================================
            // USER MESSAGES
            // ======================================
            Some("user") => {
                let mut user_text = String::new();

                for part in parts {
                    // Normal user text.
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        user_text.push_str(text);
                    }

                    // Previous Gemini function responses.
                    if let Some(response) = part.get("function_response") {
                        let result = response.get("response").cloned().unwrap_or(Value::Null);

                        messages.push(json!({
                            "role": "tool",
                            "content": result.to_string()
                        }));
                    }
                }

                if !user_text.is_empty() {
                    messages.push(json!({
                        "role": "user",
                        "content": user_text
                    }));
                }
            }

            // ======================================
            // ASSISTANT / MODEL MESSAGES
            // ======================================
            Some("model") => {
                let mut assistant_text = String::new();
                let mut tool_calls = Vec::new();

                for part in parts {
                    // Assistant text.
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        assistant_text.push_str(text);
                    }

                    // Previous Gemini function calls.
                    if let Some(call) = part.get("functionCall") {
                        let name = call.get("name").cloned().unwrap_or(Value::Null);

                        let arguments = call.get("args").cloned().unwrap_or_else(|| json!({}));

                        tool_calls.push(json!({
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": arguments
                            }
                        }));
                    }
                }

                if !assistant_text.is_empty() || !tool_calls.is_empty() {
                    let mut message = json!({
                        "role": "assistant",
                        "content": assistant_text
                    });

                    if !tool_calls.is_empty() {
                        message["tool_calls"] = json!(tool_calls);
                    }

                    messages.push(message);
                }
            }

            _ => continue,
        }
    }

    messages
}
