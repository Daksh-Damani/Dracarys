use anyhow::Result;
use std::io;

use super::context::build_messages;
use crate::llm::{DracarysInference, GenerationRequest, Message};
use crate::memory::{Fact, Memory};

/// Dracarys itself: its instructions, its memory and the model it thinks with.
pub struct Agent {
    engine: Box<dyn DracarysInference>,
    system_prompt: String,
    memory: Memory,
}

impl Agent {
    pub fn new(engine: Box<dyn DracarysInference>, system_prompt: String, memory: Memory) -> Self {
        Self {
            engine,
            system_prompt,
            memory,
        }
    }

    /// Answers `input`. A failed request leaves the conversation unchanged.
    pub async fn reply(&mut self, input: &str) -> Result<String> {
        self.memory.conversation.push(Message::new("user", input));

        let request = GenerationRequest {
            messages: build_messages(&self.system_prompt, &self.memory),
            max_tokens: 512,
            temperature: 0.9,
        };

        match self.engine.generate(request).await {
            Ok(answer) => {
                self.memory
                    .conversation
                    .push(Message::new("assistant", answer.as_str()));
                Ok(answer)
            }
            Err(error) => {
                self.memory.conversation.pop();
                Err(error)
            }
        }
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
