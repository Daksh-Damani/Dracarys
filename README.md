# Dracarys

Dracarys is a local AI Thingy that I'm building from scratch around a local LLM runtime.

The idea is pretty simple: instead of relying on a hosted AI service for everything, Dracarys should eventually have its own memory, knowledge, tools, and local intelligence while keeping the whole system under my control.

Right now, Dracarys uses **llama.cpp** as the inference backend and **Qwen3-4B** as the model.

This project is still very much a work in progress.

## What it can do right now

* Run completely locally
* Talk to a local GGUF model
* Run on Windows, macOS and Linux
* Use GPU acceleration through CUDA (Windows, Linux) or Metal (macOS)
* Maintain conversation history
* Save conversation history between sessions
* Load a custom system prompt
* Basic memory commands
* Let the model use read-only tools: time, system info and files in `workspace`
* Rust-based application/backend



# What you need

* [Rust](https://rustup.rs), Git and CMake
* A C/C++ compiler:
  * **Windows:** Visual Studio with the C++ workload
  * **macOS:** `xcode-select --install`
  * **Linux (Debian/Ubuntu):** `sudo apt install build-essential cmake git`
* For NVIDIA GPUs on Windows and Linux: the CUDA toolkit

Run all commands below from the project folder.

# Get the llama.cpp source

llama.cpp is a git submodule. After cloning, run:

```bash
git submodule update --init
```

# Build llama.cpp

Windows or Linux with an NVIDIA GPU:

```bash
cmake -S runtime/llama.cpp -B runtime/llama.cpp/build -DGGML_CUDA=ON -DCMAKE_BUILD_TYPE=Release
```

macOS (Metal is on by default), or any system without an NVIDIA GPU:

```bash
cmake -S runtime/llama.cpp -B runtime/llama.cpp/build -DCMAKE_BUILD_TYPE=Release
```

Then build it:

```bash
cmake --build runtime/llama.cpp/build --config Release --target llama-server -j 8
```


# Get a GGUF model

Dracarys needs a GGUF model to actually generate responses.

For development, I'm currently using:

```text
Qwen3-4B-Q4_K_M.gguf
```

Place the model in a `models` folder inside the project folder.


You can find compatible GGUF models on Hugging Face:

https://huggingface.co/models?search=GGUF

Make sure the model is actually a **GGUF language model** compatible with llama.cpp.



---

# Start llama-server

Windows (PowerShell):

```powershell
.\runtime\llama.cpp\build\bin\Release\llama-server.exe `
    -m ".\models\Qwen3-4B-Q4_K_M.gguf" `
    -ngl 99 `
    --jinja `
    --host 127.0.0.1 `
    --port 8080
```

macOS and Linux:

```bash
./runtime/llama.cpp/build/bin/llama-server \
    -m ./models/Qwen3-4B-Q4_K_M.gguf \
    -ngl 99 \
    --jinja \
    --host 127.0.0.1 \
    --port 8080
```

`-ngl 99` puts the model on the GPU. `--jinja` lets the model use tools.



#  Build Dracarys

Open another terminal window.

Build it:

```bash
cargo build --release
```

If everything works, the executable will be:

```text
target/release/dracarys.exe    (Windows)
target/release/dracarys        (macOS and Linux)
```

---

# Configure Dracarys

Before running it, make sure this file exists:

```text
config/system.txt
```

This contains Dracarys' system instructions.


Don't put secrets, API keys, passwords, or other private credentials in this file.

---

# Run Dracarys

Run the executable file and
You should see something similar to:

```text
DRACARYS
Local AI runtime
Backend: llama.cpp

Backend: online
Model: Qwen3-4B-Q4_K_M
Type /exit to quit.

You >
```

Now type something:

```text
You > Hello
```

Dracarys should respond using the local model.

If llama-server runs at another address, set it first:

```powershell
# Windows (PowerShell)
$env:DRACARYS_SERVER_URL = "http://127.0.0.1:9090"
```

```bash
# macOS and Linux
export DRACARYS_SERVER_URL="http://127.0.0.1:9090"
```

---

# Basic commands

Currently available commands include:

```text
/exit
```

Closes Dracarys.

```text
/clear
```

Clears the current conversation, including the saved copy. Remembered facts are kept.

```text
/tools
```

Lists the tools the model can use.

```text
/memory
```

Shows the facts saved with `/remember`.

```text
/forget
```

Clears all remembered facts and the saved conversation.

```text
/remember <text>
```

Explicitly saves something to memory.

Example:

```text
You > /remember My favorite programming language is Rust.
```

---

# Tools

The model decides by itself when to use a tool. Each use is shown as a `[tool]` line.

| Tool | What it does |
|---|---|
| `current_time` | Date, time and weekday |
| `system_info` | Operating system, processor type and CPU threads |
| `list_files` | Lists files in the `workspace` folder |
| `read_file` | Reads a text file in the `workspace` folder |

Put files you want to ask about in `workspace`. It is created on the first start and
ignored by git. Tools cannot change anything, run programs, use the internet, or see
files outside that folder.

To add a tool, implement `Tool` (see `src/tools/system.rs`) and add it to
`ToolRegistry::built_in` in `src/tools/registry.rs`.

Run the tests with:

```bash
cargo test
```

---

# Development

Dracarys is currently being developed as a local-first system.

The current stack is roughly:

```text
Rust
  │
  ├── Dracarys Core   (src/core)
  ├── Model backend   (src/llm)
  ├── Memory          (src/memory.rs)
  ├── Knowledge
  └── Tools           (src/tools)
       │
       ▼
   llama.cpp
       │
       ▼
   Local GGUF Model
```

The long-term goal is to make the model only one part of the system.

The planned architecture includes:

* Persistent long-term memory
* Knowledge retrieval
* Local document understanding
* More tools
* Better context management
* Multiple model support
* Internet access when explicitly enabled
* Multilingual interaction
* Eventually experimenting with our own smaller specialized model

For now, the priority is getting the core system stable before adding too much complexity.

---

# Current status

**Working:**

* [x] Rust application
* [x] llama.cpp backend
* [x] CUDA inference
* [x] macOS and Linux setup instructions
* [x] GGUF model loading
* [x] Chat interface
* [x] System prompt
* [x] Conversation history
* [x] Persistent conversation storage
* [x] Basic memory commands
* [x] Tool system with read-only tools

**Still being built:**

* [ ] Proper long-term memory
* [ ] Memory manager
* [ ] Knowledge/RAG system
* [ ] Better context management
* [ ] Web access
*    [ ] Multilingual improvements
* [ ] Custom model experimentation
* [ ] GUI

---

## A note about the model

Dracarys isn't its model.

Right now Qwen3-4B is being used as the underlying language model because it gives us a good local starting point.

The goal is to build the **Dracarys system around the model** so that the inference engine or model can eventually be replaced without rebuilding everything else.

That's the interesting part of this project.
