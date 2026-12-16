use futures_util::StreamExt;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::mcp::types::McpTool;

pub struct GeminiTurn {
    pub parts: Vec<Value>,
    pub text: String,
    pub thinking: String,
}

pub fn convert_tools(tools: &[McpTool]) -> Value {
    let declarations: Vec<Value> = tools
        .iter()
        .map(|tool| {
            let mut schema = tool.input_schema.clone();

            clean_gemini_schema(&mut schema);

            json!({
                "name": tool.name,
                "description": tool.description,
                "parameters": schema
            })
        })
        .collect();

    json!([
        {
            "function_declarations": declarations
        }
    ])
}

fn clean_gemini_schema(value: &mut Value) {
    if let Some(obj) = value.as_object_mut() {
        obj.remove("$schema");
        obj.remove("$defs");
        obj.remove("definitions");
        obj.remove("$comment");

        if let Some(properties) = obj.get_mut("properties") {
            if let Some(prop_obj) = properties.as_object_mut() {
                for (_, prop_value) in prop_obj.iter_mut() {
                    clean_gemini_schema(prop_value);
                }
            }
        }

        if let Some(items) = obj.get_mut("items") {
            clean_gemini_schema(items);
        }
    }
}

pub async fn generate(
    client: &reqwest::Client,
    api_key: &str,
    model: &str,
    contents: &[Value],
    tools: &Value,
    system_prompt: &str,
    app_handle: &AppHandle,
) -> Result<GeminiTurn, Box<dyn std::error::Error + Send + Sync>> {

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse"
    );

    let response = client
        .post(url)
        .header("x-goog-api-key", api_key)
        .header("Accept", "text/event-stream")
        .json(&json!({
            "contents": contents,
            "tools": tools,
            "system_instruction": {
                "parts": [
                    {
                        "text": system_prompt
                    }
                ]
            },
            "generationConfig": {
                "thinkingConfig": {
                    "includeThoughts": true,
                    "thinkingLevel": "MEDIUM"
                }
            }
        }))
        .send()
        .await?;


    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        eprintln!("[GEMINI] HTTP ERROR: {}", body);

        return Err(format!("Gemini HTTP {status}: {body}").into());
    }

    let mut stream = response.bytes_stream();
    let mut buffer = Vec::<u8>::new();

    let mut parts = Vec::new();
    let mut text = String::new();
    let mut thinking = String::new();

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

            process_sse_line(
                &line,
                &mut parts,
                &mut text,
                &mut thinking,
                app_handle,
            )?;
        }
    }

    // Process final line without newline.
    if !buffer.is_empty() {
        process_sse_line(
            &buffer,
            &mut parts,
            &mut text,
            &mut thinking,
            app_handle,
        )?;
    }


    // Handle thinking-only responses.
    if text.trim().is_empty() && !thinking.trim().is_empty() {
        println!(
            "[GEMINI] WARNING: Model returned thinking without a final answer."
        );
    }

    println!("===================================\n");

    Ok(GeminiTurn {
        parts,
        text,
        thinking,
    })
}

fn process_sse_line(
    line: &[u8],
    parts: &mut Vec<Value>,
    text: &mut String,
    thinking: &mut String,
    app_handle: &AppHandle,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

    let line = String::from_utf8_lossy(line);

    let Some(data) = line.strip_prefix("data:") else {
        return Ok(());
    };

    let data = data.trim();

    if data.is_empty() || data == "[DONE]" {
        return Ok(());
    }

    let parsed: Value = serde_json::from_str(data)?;

    let Some(event_parts) =
        parsed["candidates"][0]["content"]["parts"].as_array()
    else {
        return Ok(());
    };

    for part in event_parts {
        parts.push(part.clone());


        if let Some(generated_text) = part["text"].as_str() {

            if part["thought"].as_bool() == Some(true) {

                thinking.push_str(generated_text);

            } else if !generated_text.is_empty() {

                text.push_str(generated_text);

                let _ = app_handle.emit(
                    "agent-token",
                    generated_text.to_string()
                );
            }
        }

        // if let Some(signature) =
        //     part["thoughtSignature"].as_str()
        // {
        //     println!(
        //         "[GEMINI] Thought signature received: {} chars",
        //         signature.len()
        //     );
        // }
    }

    Ok(())
}
