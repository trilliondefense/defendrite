use futures_util::StreamExt;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use crate::mcp::types::McpTool;

pub struct OllamaTurn {
    pub message: Value,
    pub text: String,
    pub tool_calls: Vec<Value>,
    pub thinking: String,
}

/// Convert MCP tools into Ollama function declarations.
pub fn convert_tools(tools: &[McpTool]) -> Value {
    let declarations: Vec<Value> = tools
        .iter()
        .map(|tool| {
            json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.input_schema
                }
            })
        })
        .collect();

    json!(declarations)
}

pub async fn generate(
    client: &reqwest::Client,
    base_url: &str,
    model: &str,
    messages: &[Value],
    tools: &Value,
    system_prompt: &str,
    app_handle: &AppHandle,
) -> Result<OllamaTurn, Box<dyn std::error::Error + Send + Sync>> {

    let url = format!(
        "{}/api/chat",
        base_url.trim_end_matches('/')
    );

    // Build conversation.
    let mut ollama_messages = Vec::new();

    if !system_prompt.is_empty() {
        ollama_messages.push(json!({
            "role": "system",
            "content": system_prompt
        }));
    }

    ollama_messages.extend(messages.iter().cloned());


    let response = client
        .post(&url)
        .header("Accept", "application/x-ndjson")
        .json(&json!({
            "model": model,
            "messages": ollama_messages,
            "tools": tools,
            "stream": true
        }))
        .send()
        .await
        .map_err(|e| {
            eprintln!("[OLLAMA] HTTP REQUEST ERROR: {:#?}", e);
            e
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        return Err(
            format!("Ollama HTTP {status}: {body}").into()
        );
    }

    // Stream state.
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::<u8>::new();

    let mut text = String::new();
    let mut thinking = String::new();

    // Preserve the complete assistant message.
    let mut final_message = json!({
        "role": "assistant",
        "content": "",
        "thinking": "",
        "tool_calls": []
    });

    let mut tool_calls = Vec::<Value>::new();

    // Read stream.
    while let Some(chunk_result) = stream.next().await {
          let chunk = chunk_result.map_err(|e| {
            eprintln!("[OLLAMA] STREAM ERROR: {:#?}", e);
            e
        })?;
        buffer.extend_from_slice(&chunk);

        while let Some(position) =
            buffer.iter().position(|b| *b == b'\n')
        {
            let mut line: Vec<u8> =
                buffer.drain(..=position).collect();

            line.pop();

            if line.last() == Some(&b'\r') {
                line.pop();
            }

            if line.is_empty() {
                continue;
            }

             process_ollama_line(
                &line,
                &mut text,
                &mut thinking,
                &mut tool_calls,
                &mut final_message,
                app_handle,
            )
            .map_err(|e| {
                eprintln!("[OLLAMA] PARSING ERROR: {:#?}", e);
                e
            })?;
        }
    }

    // Process final incomplete line.
    if !buffer.is_empty() {
        process_ollama_line(
            &buffer,
            &mut text,
            &mut thinking,
            &mut tool_calls,
            &mut final_message,
            app_handle,
        )?;
    }


   // Ensure final message contains accumulated content.
    final_message["role"] = json!("assistant");
    final_message["content"] = json!(text);
    final_message["thinking"] = json!(thinking);
    final_message["tool_calls"] = json!(tool_calls);

    // Extract tool calls BEFORE moving final_message.
    let final_tool_calls = final_message["tool_calls"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    Ok(OllamaTurn {
        message: final_message,
        text,
        tool_calls: final_tool_calls,
        thinking,
    })
}

/// Process one NDJSON response line.
fn process_ollama_line(
    line: &[u8],
    text: &mut String,
    thinking: &mut String,
    tool_calls: &mut Vec<Value>,
    final_message: &mut Value,
    app_handle: &AppHandle,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

    let parsed: Value = serde_json::from_slice(line)?;

    let message = &parsed["message"];

    if !message.is_object() {
        return Ok(());
    }

    // Extract generated text.
    if let Some(content) = message["content"].as_str() {
        if !content.is_empty() {
            text.push_str(content);

            let _ = app_handle.emit(
                "agent-token",
                content.to_string()
            );
        }
    }

    // Extract thinking separately.
    if let Some(content) = message["thinking"].as_str() {
        thinking.push_str(content);
    }

    // Extract tool calls.
    if let Some(calls) = message["tool_calls"].as_array() {
        for call in calls {
            tool_calls.push(call.clone());
        }
    }

    // Preserve message metadata.
    if let Some(role) = message["role"].as_str() {
        final_message["role"] = json!(role);
    }

    Ok(())
}
