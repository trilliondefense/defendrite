use serde_json::{json, Value};
use tauri::{AppHandle};


use crate::{mcp::manager, providers::{gemini, ollama}};
const SYSTEM_PROMPT: &str = include_str!("system_prompt.md");

pub async fn run(
    mut contents: Vec<Value>,
    api_key: &str,
    model: &str,
    provider:String,
    app_handle: &AppHandle,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    const MAX_ITERATIONS: usize = 8;


    println!("Selected AI provider: {}", provider);

    // 2. Discover MCP tools.
    let mcp_manager = manager::McpManager::global(app_handle)?;
    let mcp_tools = mcp_manager.discover_tools().await?;

    println!("Available MCP tools: {mcp_tools:#?}");

    // 3. Create HTTP client.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;

    // 4. Prepare provider-specific tool declarations.
    let gemini_tools = if provider == "google" || provider == "gemini" {
        Some(gemini::convert_tools(&mcp_tools))
    } else if provider == "ollama" {
        Some(ollama::convert_tools(&mcp_tools))
    } else {
        return Err(format!("Unsupported AI provider: {}", provider).into());
    };

    // Ollama uses a different conversation format.
    let mut ollama_messages = if provider == "ollama" {
        convert_contents_to_ollama(&contents)
    } else {
        Vec::new()
    };

    // 5. Agent execution loop.
    for iteration in 0..MAX_ITERATIONS {
        println!("Agent iteration: {}", iteration + 1);

        // Normalized tool calls:
        // (tool name, arguments)
        let (response_text, tool_calls) = match provider.as_str() {
            "google" | "gemini" => {
                let response = gemini::generate(
                    &client,
                    api_key,
                    model,
                    &contents,
                    gemini_tools.as_ref().unwrap(),
                    SYSTEM_PROMPT,
                    app_handle,
                )
                .await?;

                let calls: Vec<(String, Value)> = response
                    .parts
                    .iter()
                    .filter_map(|part| {
                        let call = part.get("functionCall")?;

                        let name = call.get("name")?.as_str()?.to_string();

                        let args = call
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| json!({}));

                        Some((name, args))
                    })
                    .collect();

                // Preserve Gemini's complete response.
                if !calls.is_empty() {
                    contents.push(json!({
                        "role": "model",
                        "parts": response.parts
                    }));
                }

                (response.text, calls)
            }

            "ollama" => {
                let response = ollama::generate(
                    &client,
                    "http://localhost:11434",
                    model,
                    &ollama_messages,
                    gemini_tools.as_ref().unwrap(),
                    SYSTEM_PROMPT,
                    app_handle,
                )
                .await?;

                let calls: Vec<(String, Value)> = response
                    .tool_calls
                    .iter()
                    .filter_map(|call| {
                        let function = call.get("function")?;

                        let name = function
                            .get("name")?
                            .as_str()?
                            .to_string();

                        let args = function
                            .get("arguments")
                            .cloned()
                            .unwrap_or_else(|| json!({}));

                        Some((name, args))
                    })
                    .collect();

                // Preserve the complete Ollama assistant message.
                if !calls.is_empty() {
                    ollama_messages.push(response.message);
                }

                (response.text, calls)
            }

            _ => unreachable!(),
        };

        // 6. No tool calls: return final response.
        if tool_calls.is_empty() {
            if response_text.trim().is_empty() {
                return Err(
                    format!("{} returned an empty response", provider).into()
                );
            }

            return Ok(response_text);
        }

        // 7. Execute MCP tool calls.
        for (name, args) in tool_calls {
            println!("Executing MCP tool: {}", name);
            println!("Arguments: {}", args);

            let result = match mcp_tools.iter().find(|tool| tool.name == name) {
                Some(tool) => {
                    mcp_manager
                        .execute_tool(&tool.server, &name, args)
                        .await
                }

                None => Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("Unknown MCP tool: {}", name),
                )
                .into()),
            };

            // 8. Normalize MCP result.
            let response_body = match result {
                Ok(value) => match value {
                    Value::Object(_) => value,
                    other => json!({
                        "content": other
                    }),
                },

                Err(error) => {
                    eprintln!("MCP tool execution failed: {}", error);

                    json!({
                        "error": error.to_string()
                    })
                }
            };

            // 9. Send results using the correct provider format.
            match provider.as_str() {
                "google" | "gemini" => {
                    contents.push(json!({
                        "role": "user",
                        "parts": [
                            {
                                "function_response": {
                                    "name": name,
                                    "response": response_body
                                }
                            }
                        ]
                    }));
                }

                "ollama" => {
                    ollama_messages.push(json!({
                        "role": "tool",
                        "tool_name": name,
                        "content": response_body.to_string()
                    }));
                }

                _ => unreachable!(),
            }
        }
    }

    Err("Agent exceeded maximum tool-call iterations".into())
}


/// Convert Gemini-style conversation history into Ollama messages.
///
/// This allows existing conversation history to be reused when
/// switching providers.
fn convert_contents_to_ollama(contents: &[Value]) -> Vec<Value> {
    let mut messages = Vec::new();

    for content in contents {
        let role = match content.get("role").and_then(Value::as_str) {
            Some("user") => "user",
            Some("model") => "assistant",
            Some(_) | None => continue,
        };

        let parts = match content.get("parts").and_then(Value::as_array) {
            Some(parts) => parts,
            None => continue,
        };

        let mut text = String::new();
        let mut tool_calls = Vec::new();

        for part in parts {
            // Normal text.
            if let Some(part_text) = part.get("text").and_then(Value::as_str) {
                text.push_str(part_text);
            }

            // Previous assistant tool calls.
            if let Some(call) = part.get("functionCall") {
                let name = call.get("name").cloned().unwrap_or(Value::Null);
                let arguments = call
                    .get("args")
                    .cloned()
                    .unwrap_or_else(|| json!({}));

                tool_calls.push(json!({
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": arguments
                    }
                }));
            }

            // Previous tool responses.
            if let Some(response) = part.get("function_response") {
                let name = response
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown_tool");

                let result = response
                    .get("response")
                    .cloned()
                    .unwrap_or(Value::Null);

                messages.push(json!({
                    "role": "tool",
                    "tool_name": name,
                    "content": result.to_string()
                }));
            }
        }

        if !text.is_empty() || !tool_calls.is_empty() {
            let mut message = json!({
                "role": role,
                "content": text
            });

            if !tool_calls.is_empty() {
                message["tool_calls"] = json!(tool_calls);
            }

            messages.push(message);
        }
    }

    messages
}
