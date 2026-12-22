// Starting of my legendary tool Dracarys [name inspired by GOT have't watched it yet but name is good and i cant think of any good name except boring delulu so here we are ]

mod core;
mod llm;
mod memory;
mod tools;

use crate::core::agent::Agent;
use crate::core::events::Event;
use anyhow::{Context, Result};
use llm::{DracarysInference, LlamaServer};
use memory::{Fact, Memory};
use std::io::{self, Write};
use std::path::Path;
use std::{env, fs};
use tools::ToolRegistry;

const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:8080";
const SYSTEM_PROMPT_PATH: &str = "config/system.txt";

/// The only folder whose files the model can see.
const WORKSPACE_PATH: &str = "workspace";

#[tokio::main]
async fn main() -> Result<()> {
    println!("DRACARYS");
    println!("Local AI runtime");
    println!("Backend: llama.cpp");
    println!();

    enter_project_folder()?;
    let system_prompt = fs::read_to_string(SYSTEM_PROMPT_PATH)
        .with_context(|| format!("Failed to load system prompt '{SYSTEM_PROMPT_PATH}'"))?;

    let server_url =
        env::var("DRACARYS_SERVER_URL").unwrap_or_else(|_| DEFAULT_SERVER_URL.to_string());

    let engine = match LlamaServer::connect(&server_url).await {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("llama-server is not ready at {server_url}: {error}");
            eprintln!("Start llama-server first.");
            std::process::exit(1);
        }
    };

    println!("Backend: online");
    println!("Model: {}", engine.model_name());
    println!("Type /exit to quit.");
    println!();

    if let Err(error) = fs::create_dir_all(WORKSPACE_PATH) {
        eprintln!("Warning: failed to create '{WORKSPACE_PATH}': {error}");
    }

    let mut agent = Agent::new(
        Box::new(engine),
        system_prompt,
        Memory::load()?,
        ToolRegistry::built_in(WORKSPACE_PATH.into()),
    );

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
            "/tools" => show_tools(agent.tools()),
            "/memory" => show_facts(agent.facts()),
            "/remember" => match argument.trim() {
                "" => say("Tell me what you want me to remember."),
                text => report(agent.remember(text), "I'll remember that."),
            },
            "/forget" => report(agent.forget(), "Persistent memory cleared."),
            "/clear" => report(agent.clear(), "Current conversation cleared."),
            _ => match agent.reply(input, show_event).await {
                Ok(answer) => {
                    say(&answer);
                    if let Err(error) = agent.save_conversation() {
                        warn_not_saved(&error);
                    }
                }
                Err(error) => eprintln!("Request failed: {error}"),
            },
        }
    }

    println!("Dracarys shutting down.");

    Ok(())
}

/// Moves to the folder that holds `config/`. If that is not the current folder,
/// it is looked for above the executable, which is normally in `target/release`.
/// The executable may have been started through a link, for example one in
/// `/usr/local/bin`.
fn enter_project_folder() -> Result<()> {
    if Path::new(SYSTEM_PROMPT_PATH).exists() {
        return Ok(());
    }

    let program = env::current_exe()?;
    let link_target = program.canonicalize()?;
    if let Some(folder) = program
        .ancestors()
        .chain(link_target.ancestors())
        .find(|folder| folder.join(SYSTEM_PROMPT_PATH).is_file())
    {
        env::set_current_dir(folder)?;
    }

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
        Err(error) => warn_not_saved(&error),
    }
}

fn warn_not_saved(error: &io::Error) {
    eprintln!("Warning: failed to save memory: {error}");
}

fn show_event(event: Event) {
    match event {
        Event::ToolCalled { name, arguments } => println!("  [tool] {name} {arguments}"),
    }
}

fn show_tools(tools: &ToolRegistry) {
    println!("Dracarys > I can use these tools:");

    for tool in tools.iter() {
        println!("  {}: {}", tool.name(), tool.description());
    }

    println!("  Put files for me in the '{WORKSPACE_PATH}' folder.");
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
