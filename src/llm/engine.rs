use anyhow::{Result, bail};
use async_trait::async_trait;
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::provider::{DracarysInference, GenerationRequest, Message, ToolCall};

/// Talks to a running llama.cpp `llama-server`.
pub struct LlamaServer {
    client: Client,
    url: String,
    model_name: String,
}

#[derive(Serialize)]
struct ChatRequest {
    messages: Vec<Message>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    temperature: f32,
    top_p: f32,
    top_k: i32,
    repeat_penalty: f32,
    max_tokens: u32,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Answer,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    /// Missing when the model only produced reasoning or tool calls.
    content: Option<String>,
    tool_calls: Option<Vec<ToolCall>>,
}

#[derive(Deserialize)]
struct ModelList {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

impl LlamaServer {
    /// Checks that the server is ready and asks which model it has loaded.
    pub async fn connect(url: &str) -> Result<Self> {
        let client = Client::new();

        client
            .get(format!("{url}/health"))
            .send()
            .await?
            .error_for_status()?;

        // The name is only for display, so not knowing it is fine.
        let model_name = loaded_model(&client, url)
            .await
            .unwrap_or_else(|_| "unknown".to_string());

        Ok(Self {
            client,
            url: url.to_string(),
            model_name,
        })
    }
}

async fn loaded_model(client: &Client, url: &str) -> Result<String> {
    let models: ModelList = client
        .get(format!("{url}/v1/models"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let Some(model) = models.data.first() else {
        bail!("no model loaded");
    };

    // llama-server may report the path of the model file.
    let file = model.id.rsplit(['/', '\\']).next().unwrap_or(&model.id);
    Ok(file.strip_suffix(".gguf").unwrap_or(file).to_string())
}

/// Turns an error status into an error that includes the server's explanation.
async fn check(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }

    let body: Value = response.json().await.unwrap_or_default();
    match body["error"]["message"].as_str() {
        Some(reason) => bail!("the server returned {status}: {reason}"),
        None => bail!("the server returned {status}"),
    }
}

#[async_trait]
impl DracarysInference for LlamaServer {
    async fn generate(&self, request: GenerationRequest) -> Result<Message> {
        let tools_offered = !request.tools.is_empty();
        let body = ChatRequest {
            messages: request.messages,
            tools: request.tools,
            temperature: request.temperature,
            top_p: 0.95,
            top_k: 40,
            repeat_penalty: 1.1,
            max_tokens: request.max_tokens,
        };

        let response = self
            .client
            .post(format!("{}/v1/chat/completions", self.url))
            .json(&body)
            .send()
            .await?;
        let response: ChatResponse = check(response).await?.json().await?;

        let Some(choice) = response.choices.into_iter().next() else {
            bail!("no response from model");
        };

        let calls = choice.message.tool_calls.unwrap_or_default();
        if tools_offered && !calls.is_empty() {
            return Ok(Message {
                tool_calls: calls,
                ..Message::new("assistant", choice.message.content.unwrap_or_default())
            });
        }

        match choice.message.content {
            Some(text) if !text.trim().is_empty() => Ok(Message::new("assistant", text)),
            _ if choice.finish_reason.as_deref() == Some("length") => {
                bail!("the model ran out of tokens before answering")
            }
            _ => bail!("the model returned an empty answer"),
        }
    }

    fn model_name(&self) -> &str {
        &self.model_name
    }
}
