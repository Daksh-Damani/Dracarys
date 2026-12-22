// Starting of my legendary tool Dracarys [name inspired by GOT have't watched it yet but name is good and i cant think of any good name except boring delulu so here we are ]

mod memory;

use memory::{Fact, Memory, Message};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fs;
use std::io::{self, Write};

const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:8080";
const SYSTEM_PROMPT_PATH: &str = "config/system.txt";

/// Most conversation text sent per request, in characters. This is roughly
/// 2,000 tokens of English, which leaves room for the answer in a 4,096 token
/// context.
const MAX_HISTORY_CHARS: usize = 8_000;

#[derive(Serialize)]
struct ChatRequest {
    messages: Vec<Message>,
    temperature: f32,
    top_p: f32,
    top_k: i32,
    repeat_penalty: f32,
    max_tokens: i32,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    println!("DRACARYS");
    println!("Local AI runtime");
    println!("Backend: llama.cpp");
    println!("Model: Qwen3-4B");
    println!();

    let system_prompt = fs::read_to_string(SYSTEM_PROMPT_PATH).map_err(|e| {
        format!(
            "Failed to load system prompt '{}': {}",
            SYSTEM_PROMPT_PATH, e
        )
    })?;

    let server_url =
        std::env::var("DRACARYS_SERVER_URL").unwrap_or_else(|_| DEFAULT_SERVER_URL.to_string());
    let client = Client::new();

    if let Err(error) = check_health(&client, &server_url).await {
        eprintln!("llama-server is not ready at {server_url}: {error}");
        eprintln!("Start llama-server first.");
        std::process::exit(1);
    }

    println!("Backend: online");
    println!("Type /exit to quit.");
    println!();

    let mut memory = Memory::load()?;

    loop {
        print!("You > ");
        io::stdout().flush()?;

        let mut input = String::new();
        if io::stdin().read_line(&mut input)? == 0 {
            // Input was closed (Ctrl+D, or the end of a pipe).
            println!();
            break;
        }

        let input = input.trim();

        if input.is_empty() {
            continue;
        }

        let (command, argument) = input.split_once(char::is_whitespace).unwrap_or((input, ""));

        match command.to_ascii_lowercase().as_str() {
            "/exit" => break,
            "/memory" => show_facts(&memory.facts),
            "/remember" => remember(&mut memory, argument.trim()),
            "/forget" => {
                memory.facts.clear();
                memory.conversation.clear();
                let saved = memory.save_facts().and(memory.save_conversation());
                report(saved, "Persistent memory cleared.");
            }
            "/clear" => {
                memory.conversation.clear();
                report(memory.save_conversation(), "Current conversation cleared.");
            }
            _ => chat(&client, &server_url, &system_prompt, &mut memory, input).await,
        }
    }

    println!("Dracarys shutting down.");

    Ok(())
}

fn say(text: &str) {
    println!();
    println!("Dracarys > {text}");
    println!();
}

fn report(saved: io::Result<()>, success: &str) {
    match saved {
        Ok(()) => say(success),
        Err(error) => eprintln!("Warning: failed to save memory: {error}"),
    }
}

fn show_facts(facts: &[Fact]) {
    if facts.is_empty() {
        println!("Dracarys > I don't have any saved memories yet.");
        return;
    }

    println!("Dracarys > Here's what I remember:");

    for (i, fact) in facts.iter().enumerate() {
        println!("  {}. {}", i + 1, fact.content);
    }
}

fn remember(memory: &mut Memory, text: &str) {
    if text.is_empty() {
        say("Tell me what you want me to remember.");
        return;
    }

    memory.facts.push(Fact {
        content: text.to_string(),
    });
    report(memory.save_facts(), "I'll remember that.");
}

async fn chat(
    client: &Client,
    server_url: &str,
    system_prompt: &str,
    memory: &mut Memory,
    input: &str,
) {
    memory.conversation.push(Message {
        role: "user".to_string(),
        content: input.to_string(),
    });

    let answer = match ask(client, server_url, build_messages(system_prompt, memory)).await {
        Ok(answer) => answer,
        Err(error) => {
            // Leave no unanswered question behind in the history.
            memory.conversation.pop();
            eprintln!("Request failed: {error}");
            return;
        }
    };

    say(&answer.content);
    memory.conversation.push(answer);

    if let Err(error) = memory.save_conversation() {
        eprintln!("Warning: failed to save memory: {error}");
    }
}

/// Builds one system message (prompt, facts, hints) followed by as many recent
/// messages as fit in `MAX_HISTORY_CHARS`.
fn build_messages(system_prompt: &str, memory: &Memory) -> Vec<Message> {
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

    let mut messages = vec![Message {
        role: "system".to_string(),
        content: system,
    }];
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

async fn check_health(client: &Client, server_url: &str) -> reqwest::Result<()> {
    client
        .get(format!("{server_url}/health"))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

async fn ask(
    client: &Client,
    server_url: &str,
    messages: Vec<Message>,
) -> Result<Message, Box<dyn Error>> {
    let request = ChatRequest {
        messages,
        temperature: 0.9,
        top_p: 0.95,
        top_k: 40,
        repeat_penalty: 1.1,
        max_tokens: 512,
    };

    let response: ChatResponse = client
        .post(format!("{server_url}/v1/chat/completions"))
        .json(&request)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let choice = response.choices.into_iter().next();
    Ok(choice.ok_or("no response from model")?.message)
}
