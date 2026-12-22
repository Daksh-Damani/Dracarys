use anyhow::{Context, Result};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::path::PathBuf;

use super::files::{ListFiles, ReadFile};
use super::system::{CurrentTime, SystemInfo};

/// Something the model can ask Dracarys to do.
#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;

    /// Tells the model what the tool does and when to use it.
    fn description(&self) -> &str;

    /// JSON schema of the arguments. By default the tool takes none.
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {}})
    }

    async fn execute(&self, arguments: Value) -> Result<String>;
}

/// The tools the model may use.
pub struct ToolRegistry {
    tools: Vec<Box<dyn Tool>>,
}

impl ToolRegistry {
    /// The built-in tools. They only read, and files only inside `workspace`.
    pub fn built_in(workspace: PathBuf) -> Self {
        Self {
            tools: vec![
                Box::new(CurrentTime),
                Box::new(SystemInfo),
                Box::new(ListFiles::new(workspace.clone())),
                Box::new(ReadFile::new(workspace)),
            ],
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Tool> {
        self.tools.iter().map(|tool| tool.as_ref())
    }

    /// Tool definitions in the format of the chat completions API.
    pub fn definitions(&self) -> Vec<Value> {
        self.iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name(),
                        "description": tool.description(),
                        "parameters": tool.parameters(),
                    }
                })
            })
            .collect()
    }

    /// Runs a tool. Problems are returned as text, so that the model can react.
    pub async fn run(&self, name: &str, arguments: &str) -> String {
        match self.try_run(name, arguments).await {
            Ok(result) => result,
            Err(error) => format!("error: {error:#}"),
        }
    }

    async fn try_run(&self, name: &str, arguments: &str) -> Result<String> {
        let tool = self
            .iter()
            .find(|tool| tool.name() == name)
            .with_context(|| format!("unknown tool '{name}'"))?;

        let arguments = match arguments.trim() {
            "" => json!({}),
            text => serde_json::from_str(text).context("the arguments are not valid JSON")?,
        };

        tool.execute(arguments).await
    }
}
