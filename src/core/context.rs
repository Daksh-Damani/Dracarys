use crate::llm::Message;
use crate::memory::Memory;

/// Most conversation text sent per request, in characters. This is roughly
/// 2,000 tokens of English, which leaves room for the answer in a 4,096 token
/// context.
const MAX_HISTORY_CHARS: usize = 8_000;

/// Builds one system message (prompt, facts, hints) followed by as many recent
/// messages as fit in `MAX_HISTORY_CHARS`.
pub fn build_messages(system_prompt: &str, memory: &Memory) -> Vec<Message> {
    let mut system = system_prompt.to_string();

    if !memory.facts.is_empty() {
        system.push_str("\n\nThe user asked you to remember:");
        for fact in &memory.facts {
            system.push_str("\n- ");
            system.push_str(&fact.content);
        }
    }

    if is_repeating(&memory.conversation) {
        system.push_str(
            "\n\nAvoid repeating your previous response. Respond naturally and differently.",
        );
    }

    let mut messages = vec![Message::new("system", system)];
    messages.extend_from_slice(recent(&memory.conversation));
    messages
}

/// Whether two of the last three answers in a row were identical.
fn is_repeating(conversation: &[Message]) -> bool {
    let answers: Vec<&str> = conversation
        .iter()
        .rev()
        .filter(|message| message.role == "assistant")
        .take(3)
        .map(|message| message.content.as_str())
        .collect();

    answers.windows(2).any(|pair| pair[0] == pair[1])
}

/// The newest messages that fit, starting with a user message. The latest
/// message is always included.
fn recent(conversation: &[Message]) -> &[Message] {
    let mut start = conversation.len().saturating_sub(1);
    let mut size = 0;

    for (i, message) in conversation.iter().enumerate().rev() {
        size += message.content.chars().count();
        if size > MAX_HISTORY_CHARS {
            break;
        }
        if message.role == "user" {
            start = i;
        }
    }

    &conversation[start..]
}
