//! Drives the real binary against a small in-process stand-in for llama-server.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

struct MockServer {
    url: String,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl MockServer {
    /// Answers each chat request with the next `(status, body)`, then with "ok".
    fn start(replies: Vec<(u16, String)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);

        thread::spawn(move || {
            let mut replies = replies.into_iter();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    let header = header.to_ascii_lowercase();
                    if let Some(value) = header.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();

                let (status, reply) = if request_line.contains("/health") {
                    (200, "{}".to_string())
                } else if request_line.contains("/v1/models") {
                    let id = r"E:\models\Test-Model-Q4.gguf";
                    (200, json!({"data": [{"id": id}]}).to_string())
                } else {
                    seen.lock()
                        .unwrap()
                        .push(serde_json::from_slice(&body).unwrap());
                    replies.next().unwrap_or_else(|| (200, answer("ok")))
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });

        Self { url, requests }
    }

    fn messages(&self, request: usize) -> Vec<Value> {
        self.requests.lock().unwrap()[request]["messages"]
            .as_array()
            .unwrap()
            .clone()
    }
}

fn answer(text: &str) -> String {
    json!({"choices": [{"message": {"role": "assistant", "content": text}}]}).to_string()
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("dracarys-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("config")).unwrap();
        fs::write(dir.join("config/system.txt"), "SYSTEM PROMPT").unwrap();
        Self(dir)
    }

    fn write_conversation(&self, text: &str) {
        fs::create_dir_all(self.0.join("memory")).unwrap();
        fs::write(self.0.join("memory/conversation.json"), text).unwrap();
    }

    fn write_file(&self, name: &str, text: &str) {
        let path = self.0.join("workspace").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn conversation(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.0.join("memory/conversation.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    /// Runs one session with `input` on stdin; panics if it does not end by itself.
    fn run(&self, url: &str, input: &str) -> Output {
        self.run_program(env!("CARGO_BIN_EXE_dracarys").as_ref(), &self.0, url, input)
    }

    fn run_program(&self, program: &Path, folder: &Path, url: &str, input: &str) -> Output {
        let out = self.0.join("stdout.txt");
        let err = self.0.join("stderr.txt");
        let mut child = Command::new(program)
            .current_dir(folder)
            .env("DRACARYS_SERVER_URL", url)
            .stdin(Stdio::piped())
            .stdout(fs::File::create(&out).unwrap())
            .stderr(fs::File::create(&err).unwrap())
            .spawn()
            .unwrap();
        // The program may exit before reading everything.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());

        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() > deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("dracarys did not exit");
            }
            thread::sleep(Duration::from_millis(10));
        };
        Output {
            success: status.success(),
            stdout: fs::read_to_string(out).unwrap(),
            stderr: fs::read_to_string(err).unwrap(),
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Output {
    success: bool,
    stdout: String,
    stderr: String,
}

fn contents(messages: &[Value]) -> Vec<&str> {
    messages
        .iter()
        .map(|m| m["content"].as_str().unwrap())
        .collect()
}

#[test]
fn remembered_fact_is_listed_after_chatting_and_restarting() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    ws.run(&server.url, "/remember I like Rust\nhello\n/exit\n");
    let out = ws.run(&server.url, "/memory\n/exit\n");
    assert!(out.stdout.contains("1. I like Rust"), "{}", out.stdout);
}

#[test]
fn remembered_fact_is_sent_to_the_model_in_the_system_message() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    ws.run(&server.url, "/remember I like Rust\nhello\n/exit\n");
    let messages = server.messages(0);
    assert_eq!(messages[0]["role"], "system");
    let system = messages[0]["content"].as_str().unwrap();
    assert!(system.starts_with("SYSTEM PROMPT"), "{system}");
    assert!(system.contains("I like Rust"), "{system}");
}

#[test]
fn fact_saved_by_an_older_version_is_recovered() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    ws.write_conversation(r#"[{"role":"memory","content":"old fact"}]"#);
    let out = ws.run(&server.url, "/memory\nhello\n/exit\n");
    assert!(out.stdout.contains("1. old fact"), "{}", out.stdout);
    assert!(server.messages(0).iter().all(|m| m["role"] != "memory"));
}

#[test]
fn remember_without_text_is_not_sent_to_the_model() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    let out = ws.run(&server.url, "/remember\n/exit\n");
    assert!(out.stdout.contains("Tell me what"), "{}", out.stdout);
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn forget_erases_facts_and_conversation() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    ws.run(&server.url, "/remember secret fact\nhello\n/exit\n");
    ws.run(&server.url, "/forget\n/exit\n");
    let out = ws.run(&server.url, "/memory\n/exit\n");
    assert!(
        out.stdout.contains("don't have any saved memories"),
        "{}",
        out.stdout
    );
    assert!(ws.conversation().is_empty());
}

#[test]
fn clear_survives_a_restart_and_keeps_facts() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    ws.run(&server.url, "/remember kept fact\nfirst\n/clear\n/exit\n");
    let out = ws.run(&server.url, "/memory\nsecond\n/exit\n");
    assert!(!contents(&server.messages(1)).contains(&"first"));
    assert!(out.stdout.contains("1. kept fact"), "{}", out.stdout);
}

#[test]
fn unreachable_server_at_startup_gives_a_helpful_message() {
    // Bind then drop, so that nothing listens on the port.
    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let out = Workspace::new().run(&format!("http://{address}"), "/exit\n");
    assert!(!out.success);
    assert!(
        out.stderr.contains("Start llama-server first"),
        "{}",
        out.stderr
    );
}

#[test]
fn failed_requests_do_not_end_the_session_or_enter_history() {
    let server = MockServer::start(vec![
        (500, "{}".into()),
        (200, "not json".into()),
        (200, r#"{"choices":[]}"#.into()),
    ]);
    let ws = Workspace::new();
    let out = ws.run(&server.url, "bad1\nbad2\nbad3\ngood\n/exit\n");
    assert!(out.success, "{}", out.stderr);
    assert_eq!(contents(&server.messages(3)), ["SYSTEM PROMPT", "good"]);
    assert_eq!(contents(&ws.conversation()), ["good", "ok"]);
}

#[test]
fn long_history_is_trimmed_for_the_model_but_kept_on_disk() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    let mut old = Vec::new();
    for i in 0..50 {
        old.push(json!({"role": "user", "content": format!("q{i} {}", "x".repeat(500))}));
        old.push(json!({"role": "assistant", "content": format!("a{i} {}", "y".repeat(500))}));
    }
    ws.write_conversation(&Value::from(old).to_string());
    ws.run(&server.url, "newest\n/exit\n");

    let messages = server.messages(0);
    let size: usize = contents(&messages).iter().map(|c| c.len()).sum();
    assert!(size <= 8_500, "sent {size} characters");
    assert!(messages.len() > 4, "recent turns should still be sent");
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages.last().unwrap()["content"], "newest");
    assert_eq!(ws.conversation().len(), 102);
}

#[test]
fn damaged_conversation_file_is_backed_up() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    ws.write_conversation("[{\"role\": \"user\", trunca");
    let out = ws.run(&server.url, "hello\n/exit\n");
    assert!(out.stderr.contains("damaged"), "{}", out.stderr);
    let backup = fs::read_dir(ws.0.join("memory"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.to_string_lossy().contains(".corrupt-"))
        .expect("a backup file");
    assert!(fs::read_to_string(backup).unwrap().contains("trunca"));
}

#[test]
fn closed_input_ends_the_session() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    assert!(ws.run(&server.url, "").success);
}

#[test]
fn repetition_hint_is_not_accumulated_as_extra_system_messages() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    ws.run(&server.url, "one\ntwo\nthree\nfour\n/exit\n");
    let messages = server.messages(3);
    let systems = messages.iter().filter(|m| m["role"] == "system").count();
    assert_eq!(systems, 1);
    assert!(
        messages[0]["content"]
            .as_str()
            .unwrap()
            .contains("Avoid repeating")
    );
}

#[test]
fn shows_the_model_the_server_has_loaded() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    let out = ws.run(&server.url, "/exit\n");
    assert!(
        out.stdout.contains("Model: Test-Model-Q4\n"),
        "{}",
        out.stdout
    );
}

#[test]
fn started_from_the_build_folder_it_uses_the_project_files() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    let folder = ws.0.join("target/release");
    fs::create_dir_all(&folder).unwrap();
    let program = folder.join(format!("dracarys{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_dracarys"), &program).unwrap();

    let out = ws.run_program(&program, &folder, &server.url, "hello\n/exit\n");
    assert!(out.success, "{}", out.stderr);
    assert_eq!(contents(&ws.conversation()), ["hello", "ok"]);
}

#[test]
fn empty_answers_are_reported_and_not_saved() {
    let thinking_only = json!({"choices": [{
        "finish_reason": "length",
        "message": {"role": "assistant", "content": null, "reasoning_content": "hmm"}
    }]});
    let server = MockServer::start(vec![(200, thinking_only.to_string()), (200, answer("  "))]);
    let ws = Workspace::new();
    let out = ws.run(&server.url, "one\ntwo\nthree\n/exit\n");
    assert!(out.stderr.contains("ran out of tokens"), "{}", out.stderr);
    assert!(out.stderr.contains("empty answer"), "{}", out.stderr);
    assert_eq!(contents(&ws.conversation()), ["three", "ok"]);
}

#[test]
fn a_failed_save_is_not_reported_as_success() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    // A folder in place of the temporary file makes saving facts fail.
    fs::create_dir_all(ws.0.join("memory/memories.json.tmp")).unwrap();
    let out = ws.run(&server.url, "/remember a fact\n/exit\n");
    assert!(
        out.stderr.contains("failed to save memory"),
        "{}",
        out.stderr
    );
    assert!(!out.stdout.contains("I'll remember that"), "{}", out.stdout);
}

/// A reply in which the model asks for tools, given as `(name, arguments)`.
fn tool_calls(calls: &[(&str, Value)]) -> (u16, String) {
    let calls: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(i, (name, arguments))| {
            json!({
                "id": format!("call-{i}"),
                "type": "function",
                "function": {"name": name, "arguments": arguments.to_string()}
            })
        })
        .collect();
    let message = json!({"role": "assistant", "content": null, "tool_calls": calls});
    let reply = json!({"choices": [{"finish_reason": "tool_calls", "message": message}]});
    (200, reply.to_string())
}

/// Lets the model call one tool and returns the result it was given.
fn tool_result(ws: &Workspace, name: &str, arguments: Value) -> String {
    let server = MockServer::start(vec![tool_calls(&[(name, arguments)])]);
    let out = ws.run(&server.url, "go\n/exit\n");
    assert!(out.success, "{}", out.stderr);
    let messages = server.messages(1);
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "tool");
    last["content"].as_str().unwrap().to_string()
}

#[test]
fn tool_results_go_back_to_the_model_but_not_into_the_saved_conversation() {
    let ws = Workspace::new();
    ws.write_file("a.txt", "alpha");
    ws.write_file("b.txt", "beta");
    let server = MockServer::start(vec![
        tool_calls(&[
            ("read_file", json!({"path": "a.txt"})),
            ("read_file", json!({"path": "b.txt"})),
        ]),
        (200, answer("done")),
    ]);
    let out = ws.run(&server.url, "read both\n/exit\n");

    let messages = server.messages(1);
    let [.., request, first, second] = messages.as_slice() else {
        panic!("too few messages");
    };
    assert_eq!(request["tool_calls"][1]["id"], "call-1");
    assert_eq!(first["tool_call_id"], "call-0");
    assert_eq!(first["content"], "alpha");
    assert_eq!(second["tool_call_id"], "call-1");
    assert_eq!(second["content"], "beta");
    assert!(out.stdout.contains("read_file"), "{}", out.stdout);
    assert_eq!(contents(&ws.conversation()), ["read both", "done"]);
}

#[test]
fn tools_are_offered_to_the_model_and_listed_for_the_user() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    let out = ws.run(&server.url, "/tools\nhello\n/exit\n");
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    for name in ["current_time", "system_info", "list_files", "read_file"] {
        assert!(out.stdout.contains(name), "{}", out.stdout);
        let offered = requests[0]["tools"].as_array().unwrap();
        assert!(offered.iter().any(|t| t["function"]["name"] == name));
    }
}

#[test]
fn files_outside_the_workspace_cannot_be_read_or_listed() {
    let ws = Workspace::new();
    ws.write_file("inside.txt", "fine");
    let absolute = ws.0.join("config/system.txt");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&absolute, ws.0.join("workspace/link.txt")).unwrap();

    for path in [
        "../config/system.txt",
        absolute.to_str().unwrap(),
        "link.txt",
    ] {
        let result = tool_result(&ws, "read_file", json!({"path": path}));
        assert!(result.starts_with("error:"), "{path}: {result}");
        assert!(!result.contains("SYSTEM PROMPT"), "{path}: {result}");
    }
    let result = tool_result(&ws, "list_files", json!({"path": ".."}));
    assert!(result.starts_with("error:"), "{result}");
}

#[test]
fn files_are_listed_with_folders_marked() {
    let ws = Workspace::new();
    ws.write_file("b.txt", "");
    ws.write_file("notes/a.txt", "");
    assert_eq!(tool_result(&ws, "list_files", json!({})), "b.txt\nnotes/");
    let result = tool_result(&ws, "list_files", json!({"path": "notes"}));
    assert_eq!(result, "notes/a.txt");
}

#[test]
fn long_files_are_read_in_parts() {
    let ws = Workspace::new();
    ws.write_file("long.txt", &format!("{}END", "é".repeat(5_000)));
    let first = tool_result(&ws, "read_file", json!({"path": "long.txt"}));
    assert!(first.chars().count() < 4_200, "{}", first.chars().count());
    assert!(first.contains("offset 4000"), "{first}");
    let rest = json!({"path": "long.txt", "offset": 4000});
    let second = tool_result(&ws, "read_file", rest);
    assert!(second.ends_with("éEND"), "{second}");
}

#[test]
fn binary_files_are_refused() {
    let ws = Workspace::new();
    ws.write_file("image.png", "PNG\0data");
    let result = tool_result(&ws, "read_file", json!({"path": "image.png"}));
    assert!(result.starts_with("error:"), "{result}");
}

#[test]
fn time_and_system_tools_report_this_computer() {
    let ws = Workspace::new();
    let year = chrono::Local::now().format("%Y").to_string();
    assert!(tool_result(&ws, "current_time", json!({})).contains(&year));
    assert!(tool_result(&ws, "system_info", json!({})).contains(std::env::consts::OS));
}

#[test]
fn bad_tool_calls_are_explained_to_the_model() {
    let ws = Workspace::new();
    let result = tool_result(&ws, "launch_missiles", json!({}));
    assert!(result.starts_with("error: unknown tool"), "{result}");
    let result = tool_result(&ws, "read_file", json!({"file": "a.txt"}));
    assert!(result.contains("path"), "{result}");
}

#[test]
fn a_model_that_keeps_calling_tools_is_made_to_answer() {
    let call = || tool_calls(&[("current_time", json!({}))]);
    let server = MockServer::start(vec![call(), call(), call(), call()]);
    let ws = Workspace::new();
    ws.run(&server.url, "loop\n/exit\n");
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(requests[3].get("tools").is_some());
    assert!(requests[4].get("tools").is_none());
    assert_eq!(contents(&ws.conversation()), ["loop", "ok"]);
}

#[test]
fn the_reason_given_by_the_server_is_shown() {
    let error = json!({"error": {"message": "tools param requires --jinja flag"}});
    let server = MockServer::start(vec![(500, error.to_string())]);
    let out = Workspace::new().run(&server.url, "hello\n/exit\n");
    assert!(out.stderr.contains("requires --jinja"), "{}", out.stderr);
}

#[cfg(unix)]
#[test]
fn started_through_a_link_it_uses_the_project_files() {
    let (server, ws) = (MockServer::start(vec![]), Workspace::new());
    let program = ws.0.join("target/release/dracarys");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_dracarys"), &program).unwrap();

    // Like /usr/local/bin/dracarys: a link in an unrelated folder.
    let elsewhere = Workspace::new();
    fs::remove_dir_all(elsewhere.0.join("config")).unwrap();
    let link = elsewhere.0.join("dracarys");
    std::os::unix::fs::symlink(&program, &link).unwrap();

    let out = ws.run_program(&link, &elsewhere.0, &server.url, "hello\n/exit\n");
    assert!(out.success, "{}", out.stderr);
    assert_eq!(contents(&ws.conversation()), ["hello", "ok"]);
}
