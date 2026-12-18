
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct CompactionBatch {
    pub messages: Vec<Value>,
    pub remaining: Vec<Value>,
    pub compacted_count: usize,
}

/// Determine whether a Gemini message contains function calls.
fn has_gemini_function_call(message: &Value) -> bool {
    message
        .get("parts")
        .and_then(Value::as_array)
        .map(|parts| {
            parts.iter().any(|part| {
                part.get("functionCall").is_some()
            })
        })
        .unwrap_or(false)
}

/// Determine whether a Gemini message contains function responses.
fn has_gemini_function_response(message: &Value) -> bool {
    message
        .get("parts")
        .and_then(Value::as_array)
        .map(|parts| {
            parts.iter().any(|part| {
                part.get("function_response").is_some()
                    || part.get("functionResponse").is_some()
            })
        })
        .unwrap_or(false)
}

/// Detect whether a message contains Ollama tool calls.
fn has_ollama_tool_call(message: &Value) -> bool {
    message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| !calls.is_empty())
        .unwrap_or(false)
}

/// Select older messages for compaction.
///
/// `keep_recent` specifies the minimum number of trailing
/// messages to preserve.
///
/// Tool interactions are treated conservatively:
/// if the selected boundary cuts through a tool interaction,
/// the boundary is moved backwards.
pub fn select_compaction_window(
    messages: &[Value],
    keep_recent: usize,
) -> Option<CompactionBatch> {
    if messages.len() <= keep_recent {
        return None;
    }

    let mut split = messages.len() - keep_recent;

    // Never split immediately between a tool call and
    // its associated response.
    loop {
        if split == 0 {
            return None;
        }

        let previous = &messages[split - 1];
        let next = &messages[split];

        let gemini_boundary =
            has_gemini_function_call(previous)
                || has_gemini_function_response(next);

        let ollama_boundary =
            has_ollama_tool_call(previous)
                || next.get("role")
                    .and_then(Value::as_str)
                    == Some("tool");

        if gemini_boundary || ollama_boundary {
            split -= 1;
            continue;
        }

        break;
    }

    if split == 0 {
        return None;
    }

    let compacted = messages[..split].to_vec();
    let remaining = messages[split..].to_vec();

    Some(CompactionBatch {
        compacted_count: compacted.len(),
        messages: compacted,
        remaining,
    })
}

/// Construct a summary prompt.
pub fn build_summary_prompt(
    previous_summary: &str,
    messages: &[Value],
    max_tokens: usize,
) -> String {
    let conversation = serde_json::to_string_pretty(messages)
        .unwrap_or_else(|_| messages.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"));

    format!(
        r#"
You are maintaining persistent working memory for an AI agent.

Your task is to summarize the previous conversation while
preserving all information necessary to continue the work.

IMPORTANT:
- Never invent facts.
- Never claim unfinished work is completed.
- Preserve user requirements and constraints.
- Preserve important decisions and their reasoning.
- Preserve file paths, function names, identifiers and values.
- Preserve important tool results.
- Preserve outstanding tasks and unresolved errors.
- Distinguish verified facts from assumptions.
- Remove irrelevant repetition and conversational filler.

Prefer structured sections:

## User Requirements
## Project Context
## Decisions
## Files and Changes
## Tool Results
## Outstanding Tasks
## Important Constraints

Previous summary:
{}

Conversation to summarize:
{}

Maximum summary length: {} tokens.

Return only the updated summary.
"#,
        previous_summary,
        conversation,
        max_tokens
    )
}

/// Create a compact representation for inserting into
/// the next model request.
pub fn build_context_message(summary: &str) -> Value {
    json!({
        "role": "user",
        "content": format!(
            "[Conversation context summary]\n\n{}",
            summary
        )
    })
}
