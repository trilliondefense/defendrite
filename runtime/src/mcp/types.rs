use serde_json::Value;

#[derive(serde::Serialize, Debug, Clone)]
pub struct McpTool {
    pub server: String,
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub is_cachable : Option<bool>
}
