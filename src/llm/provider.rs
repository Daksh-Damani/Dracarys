use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Message {
    pub role: String,
    pub content: String,

    /// Tools the model wants to use before it answers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,

    /// In a tool result, the call it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "function_type")]
    pub kind: String,
    pub function: FunctionCall,
}

fn function_type() -> String {
    "function".to_string()
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FunctionCall {
    pub name: String,
    /// JSON text, exactly as the model wrote it.
    #[serde(default)]
    pub arguments: String,
}

impl Message {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    pub fn tool_result(call: &ToolCall, content: String) -> Self {
        Self {
            tool_call_id: Some(call.id.clone()),
            ..Self::new("tool", content)
        }
    }
}

#[derive(Debug, Clone)]
pub struct GenerationRequest {
    pub messages: Vec<Message>,
    /// Definitions of the tools the model may call. Can be empty.
    pub tools: Vec<Value>,
    pub max_tokens: u32,
    pub temperature: f32,
}

/// A language model backend. The rest of Dracarys only knows this trait, so a
/// backend can be replaced without touching anything else.
#[async_trait]
pub trait DracarysInference: Send + Sync {
    /// Returns a message with tool calls, or else with an answer that is not
    /// blank. Tools are only called if the request offers some.
    async fn generate(&self, request: GenerationRequest) -> Result<Message>;

    fn model_name(&self) -> &str;
}
