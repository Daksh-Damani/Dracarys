use anyhow::Result;
use async_trait::async_trait;
use serde_json::Value;
use std::env::consts::{ARCH, OS};
use std::thread;

use super::registry::Tool;

pub struct CurrentTime;

#[async_trait]
impl Tool for CurrentTime {
    fn name(&self) -> &str {
        "current_time"
    }

    fn description(&self) -> &str {
        "Get the current local date, time and weekday."
    }

    async fn execute(&self, _arguments: Value) -> Result<String> {
        let now = chrono::Local::now();
        Ok(now.format("%A, %Y-%m-%d %H:%M:%S (UTC%:z)").to_string())
    }
}

pub struct SystemInfo;

#[async_trait]
impl Tool for SystemInfo {
    fn name(&self) -> &str {
        "system_info"
    }

    fn description(&self) -> &str {
        "Get the operating system, processor type and CPU thread count of this computer."
    }

    async fn execute(&self, _arguments: Value) -> Result<String> {
        let threads = thread::available_parallelism()?;
        Ok(format!(
            "OS: {OS}\nProcessor: {ARCH}\nCPU threads: {threads}"
        ))
    }
}
