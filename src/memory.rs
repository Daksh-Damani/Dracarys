use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

const CONVERSATION_FILE: &str = "memory/conversation.json";
const FACTS_FILE: &str = "memory/memories.json";

#[derive(Serialize, Deserialize, Clone)]
pub struct Message {
    pub role: String,
    pub content: String,
}

/// Something the user explicitly asked to keep with `/remember`.
#[derive(Serialize, Deserialize, Clone)]
pub struct Fact {
    pub content: String,
}

/// Everything that persists between sessions.
pub struct Memory {
    pub conversation: Vec<Message>,
    pub facts: Vec<Fact>,
}

impl Memory {
    pub fn load() -> io::Result<Self> {
        let mut memory = Self {
            conversation: read_list(CONVERSATION_FILE)?,
            facts: read_list(FACTS_FILE)?,
        };

        // Older versions stored facts in the conversation file.
        let (old_facts, conversation): (Vec<_>, Vec<_>) = memory
            .conversation
            .into_iter()
            .partition(|message| message.role == "memory");
        memory.conversation = conversation;

        if !old_facts.is_empty() {
            memory
                .facts
                .extend(old_facts.into_iter().map(|message| Fact {
                    content: message.content,
                }));
            memory.save_facts()?;
            memory.save_conversation()?;
        }

        Ok(memory)
    }

    pub fn save_conversation(&self) -> io::Result<()> {
        write_list(CONVERSATION_FILE, &self.conversation)
    }

    pub fn save_facts(&self) -> io::Result<()> {
        write_list(FACTS_FILE, &self.facts)
    }
}

/// Reads a JSON list. A damaged file is moved aside so that the next save
/// cannot overwrite it.
fn read_list<T: DeserializeOwned>(path: &str) -> io::Result<Vec<T>> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    if data.trim_ascii().is_empty() {
        return Ok(Vec::new());
    }

    match serde_json::from_slice(&data) {
        Ok(list) => Ok(list),
        Err(error) => {
            let backup = format!("{path}.corrupt-{}", uuid::Uuid::new_v4());
            fs::rename(path, &backup)?;
            eprintln!("Warning: '{path}' is damaged ({error}). Moved it to '{backup}'.");
            Ok(Vec::new())
        }
    }
}

/// Writes to a temporary file first, so that an interrupted save cannot
/// leave a half-written list behind.
fn write_list<T: Serialize>(path: &str, list: &[T]) -> io::Result<()> {
    if let Some(folder) = Path::new(path).parent() {
        fs::create_dir_all(folder)?;
    }

    let temporary = format!("{path}.tmp");
    fs::write(&temporary, serde_json::to_string_pretty(list)?)?;
    fs::rename(&temporary, path)
}
