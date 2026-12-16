use serde_json::{json, Value};
use tauri::{AppHandle};


use crate::{mcp::manager, providers::{gemini, ollama}};
const SYSTEM_PROMPT: &str = include_str!("system_prompt.md");


pub async fn run(
    mut contents: Vec<Value>,
    api_key: &str,
    model: &str,
    provider: String,
    app_handle: &AppHandle,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {

    const MAX_ITERATIONS: usize = 8;

    let provider = provider.trim().to_lowercase();

    println!("Selected AI provider: {}", provider);
    println!("Selected model: {}", model);

    // 1. Discover MCP tools.
    let mcp_manager = manager::McpManager::global(app_handle)?;
    let mcp_tools = mcp_manager.discover_tools().await?;

    println!("Available MCP tools: {mcp_tools:#?}");

    // 2. Create HTTP client.
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(600))
        .build()?;

    // 3. Prepare provider-specific tool declarations.
    let provider_tools = match provider.as_str() {
        "google" | "gemini" => gemini::convert_tools(&mcp_tools),
        "ollama" => ollama::convert_tools(&mcp_tools),

        _ => {
            return Err(
                format!("Unsupported AI provider: {}", provider).into()
            );
        }
    };

    // 4. Convert conversation history for Ollama.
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

            // ==========================================
            // GEMINI
            // ==========================================
            "google" | "gemini" => {

                let response = gemini::generate(
                    &client,
                    api_key,
                    model,
                    &contents,
                    &provider_tools,
                    SYSTEM_PROMPT,
                    app_handle,
                )
                .await?;

                let calls: Vec<(String, Value)> = response
                    .parts
                    .iter()
                    .filter_map(|part| {
                        let call = part.get("functionCall")?;

                        let name = call
                            .get("name")?
                            .as_str()?
                            .to_string();

                        let args = call
                            .get("args")
                            .cloned()
                            .unwrap_or_else(|| json!({}));

                        Some((name, args))
                    })
                    .collect();

                // Preserve complete Gemini assistant response.
                if !calls.is_empty() {
                    contents.push(json!({
                        "role": "model",
                        "parts": response.parts
                    }));
                }

                (response.text, calls)
            }

            // ==========================================
            // OLLAMA
            // ==========================================
            "ollama" => {

                let response = ollama::generate(
                    &client,
                    "http://localhost:11434",
                    model,
                    &ollama_messages,
                    &provider_tools,
                    SYSTEM_PROMPT,
                    app_handle,
                )
                .await?;

                println!("Ollama thinking: {}", response.thinking);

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

                // Preserve complete assistant message,
                // including tool calls.
                if !calls.is_empty() {
                    ollama_messages.push(response.message.clone());
                }

                (response.text, calls)
            }

            _ => unreachable!(),
        };

        // 6. No tool calls: return final response.
        if tool_calls.is_empty() {

            if response_text.trim().is_empty() {
                return Err(
                    format!(
                        "{} returned an empty response",
                        provider
                    ).into()
                );
            }

            return Ok(response_text);
        }

        println!(
            "Model requested {} tool call(s)",
            tool_calls.len()
        );

        // 7. Execute MCP tools.
        for (name, args) in tool_calls {

            println!("Executing MCP tool: {}", name);
            println!("Arguments: {}", args);

            // Find the MCP server responsible for this tool.
            let result = match mcp_tools
                .iter()
                .find(|tool| tool.name == name)
            {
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
                    eprintln!(
                        "MCP tool execution failed: {}",
                        error
                    );

                    json!({
                        "error": error.to_string()
                    })
                }
            };

            println!("MCP tool result: {}", response_body);

            // 9. Send tool results to the selected provider.
            match provider.as_str() {

                // Gemini tool response.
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

                // Ollama tool response.
                "ollama" => {

                    ollama_messages.push(json!({
                        "role": "tool",
                        "content": response_body.to_string()
                    }));
                }

                _ => unreachable!(),
            }
        }
    }

    Err(
        "Agent exceeded maximum tool-call iterations".into()
    )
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
fn convert_contents_to_ollama(
    contents: &[Value],
) -> Vec<Value> {

    let mut messages = Vec::new();

    for content in contents {

        let role = content
            .get("role")
            .and_then(Value::as_str);

        let parts = match content
            .get("parts")
            .and_then(Value::as_array)
        {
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
                    if let Some(text) =
                        part.get("text").and_then(Value::as_str)
                    {
                        user_text.push_str(text);
                    }

                    // Previous Gemini function responses.
                    if let Some(response) =
                        part.get("function_response")
                    {
                        let result = response
                            .get("response")
                            .cloned()
                            .unwrap_or(Value::Null);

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
                    if let Some(text) =
                        part.get("text").and_then(Value::as_str)
                    {
                        assistant_text.push_str(text);
                    }

                    // Previous Gemini function calls.
                    if let Some(call) =
                        part.get("functionCall")
                    {
                        let name = call
                            .get("name")
                            .cloned()
                            .unwrap_or(Value::Null);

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
                }

                if !assistant_text.is_empty()
                    || !tool_calls.is_empty()
                {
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
