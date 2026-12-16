use futures_util::StreamExt;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use crate::mcp::types::McpTool;

pub struct OllamaTurn {
    pub message: Value,
    pub text: String,
    pub tool_calls: Vec<Value>,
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

    // Ollama uses system messages instead of Gemini's
    // separate system_instruction field.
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
        .json(&json!({
            "model": model,
            "messages": ollama_messages,
            "tools": tools,
            "stream": true
        }))
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        return Err(
            format!("Ollama HTTP {status}: {body}").into()
        );
    }

    let mut stream = response.bytes_stream();
    let mut buffer = Vec::<u8>::new();

    let mut text = String::new();
    let mut tool_calls = Vec::<Value>::new();
    let mut final_message = Value::Null;

    while let Some(chunk_result) = stream.next().await {
        let chunk = chunk_result?;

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

            let parsed: Value = serde_json::from_slice(&line)?;

            if let Some(content) =
                parsed["message"]["content"].as_str()
            {
                if !content.is_empty() {
                    text.push_str(content);

                    let _ = app_handle.emit(
                        "agent-token",
                        content.to_string()
                    );
                }
            }

            if let Some(calls) =
                parsed["message"]["tool_calls"].as_array()
            {
                for call in calls {
                    tool_calls.push(call.clone());
                }
            }

            if parsed["message"].is_object() {
                // Keep the assistant message, including tool calls.
                final_message = parsed["message"].clone();
            }
        }
    }

    // Process remaining bytes if the stream ends without newline.
    if !buffer.is_empty() {
        let parsed: Value = serde_json::from_slice(&buffer)?;

        if let Some(content) =
            parsed["message"]["content"].as_str()
        {
            if !content.is_empty() {
                text.push_str(content);

                let _ = app_handle.emit(
                    "agent-token",
                    content.to_string()
                );
            }
        }

        if let Some(calls) =
            parsed["message"]["tool_calls"].as_array()
        {
            for call in calls {
                tool_calls.push(call.clone());
            }
        }

        if parsed["message"].is_object() {
            final_message = parsed["message"].clone();
        }
    }

    Ok(OllamaTurn {
        message: final_message,
        text,
        tool_calls,
    })
}
