use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Message {
    pub role: String,
    pub content: String,
}

impl Message {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GenerationRequest {
    pub messages: Vec<Message>,
    pub max_tokens: u32,
    pub temperature: f32,
}

/// A language model backend. The rest of Dracarys only knows this trait, so a
/// backend can be replaced without touching anything else.
#[async_trait]
pub trait DracarysInference: Send + Sync {
    /// Returns the answer text, which is never blank.
    async fn generate(&self, request: GenerationRequest) -> Result<String>;

    fn model_name(&self) -> &str;
}
