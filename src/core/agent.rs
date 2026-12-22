use anyhow::Result;
use serde_json::Value;
use std::io;

use super::context::build_messages;
use super::events::Event;
use crate::llm::{DracarysInference, GenerationRequest, Message};
use crate::memory::{Fact, Memory};
use crate::tools::ToolRegistry;

/// How many times per question the model may ask for tools.
const MAX_TOOL_ROUNDS: usize = 4;

/// Most tool output per question, in characters, to protect the context.
const MAX_TOOL_CHARS: usize = 12_000;

/// Dracarys itself: its instructions, its memory, its tools and
/// the model it thinks with.
pub struct Agent {
    engine: Box<dyn DracarysInference>,
    system_prompt: String,
    memory: Memory,
    tools: ToolRegistry,
}

impl Agent {
    pub fn new(
        engine: Box<dyn DracarysInference>,
        system_prompt: String,
        memory: Memory,
        tools: ToolRegistry,
    ) -> Self {
        Self {
            engine,
            system_prompt,
            memory,
            tools,
        }
    }

    /// Answers `input`. A failed request leaves the conversation unchanged.
    pub async fn reply(&mut self, input: &str, on_event: impl Fn(Event)) -> Result<String> {
        self.memory.conversation.push(Message::new("user", input));

        match self.think(on_event).await {
            Ok(answer) => {
                self.memory.conversation.push(answer.clone());
                Ok(answer.content)
            }
            Err(error) => {
                self.memory.conversation.pop();
                Err(error)
            }
        }
    }

    /// Asks the model, running the tools it calls, until it gives an answer.
    /// Tool results are only kept for the current question.
    async fn think(&self, on_event: impl Fn(Event)) -> Result<Message> {
        let mut messages = build_messages(&self.system_prompt, &self.memory);
        let mut tool_chars = 0;

        for _ in 0..MAX_TOOL_ROUNDS {
            let message = self
                .generate(messages.clone(), self.tools.definitions())
                .await?;
            if message.tool_calls.is_empty() {
                return Ok(message);
            }

            let calls = message.tool_calls.clone();
            messages.push(message);

            for call in &calls {
                let (name, arguments) = (&call.function.name, &call.function.arguments);
                let result = if tool_chars < MAX_TOOL_CHARS {
                    on_event(Event::ToolCalled { name, arguments });
                    self.tools.run(name, arguments).await
                } else {
                    "error: tool output limit reached, answer with what you have".to_string()
                };
                tool_chars += result.chars().count();
                messages.push(Message::tool_result(call, result));
            }
        }

        // Without tools on offer, the model has to answer.
        self.generate(messages, Vec::new()).await
    }

    async fn generate(&self, messages: Vec<Message>, tools: Vec<Value>) -> Result<Message> {
        let request = GenerationRequest {
            messages,
            tools,
            max_tokens: 512,
            temperature: 0.9,
        };
        self.engine.generate(request).await
    }

    pub fn tools(&self) -> &ToolRegistry {
        &self.tools
    }

    pub fn save_conversation(&self) -> io::Result<()> {
        self.memory.save_conversation()
    }

    pub fn facts(&self) -> &[Fact] {
        &self.memory.facts
    }

    pub fn remember(&mut self, text: &str) -> io::Result<()> {
        self.memory.facts.push(Fact {
            content: text.to_string(),
        });
        self.memory.save_facts()
    }

    /// Erases the conversation but keeps the facts.
    pub fn clear(&mut self) -> io::Result<()> {
        self.memory.conversation.clear();
        self.memory.save_conversation()
    }

    /// Erases the facts and the conversation.
    pub fn forget(&mut self) -> io::Result<()> {
        self.memory.facts.clear();
        let facts = self.memory.save_facts();
        facts.and(self.clear())
    }
}
