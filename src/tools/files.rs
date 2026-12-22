use anyhow::{Context, Result, bail, ensure};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

use super::registry::Tool;

/// Most characters returned by one call, to protect the model's context.
const MAX_CHARS: usize = 4_000;
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// Resolves `path` inside `root`. Links are followed before the check, so
/// neither `..` nor a link can lead outside.
fn resolve(root: &Path, path: &str) -> Result<(PathBuf, PathBuf)> {
    let root = root
        .canonicalize()
        .context("the workspace folder does not exist")?;
    let full = root
        .join(path)
        .canonicalize()
        .with_context(|| format!("cannot find '{path}' in the workspace"))?;
    ensure!(
        full.starts_with(&root),
        "'{path}' is outside the workspace folder"
    );
    Ok((root, full))
}

pub struct ListFiles {
    root: PathBuf,
}

impl ListFiles {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

#[derive(Deserialize)]
struct ListArguments {
    #[serde(default)]
    path: String,
}

#[async_trait]
impl Tool for ListFiles {
    fn name(&self) -> &str {
        "list_files"
    }

    fn description(&self) -> &str {
        "List the user's files in the workspace folder. Names ending in / are folders."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Folder inside the workspace. Leave out for the top folder."
                }
            }
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String> {
        let ListArguments { path } = serde_json::from_value(arguments)?;
        let (root, folder) = resolve(&self.root, &path)?;

        let mut names = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            // Always "/", which `read_file` accepts on every system.
            let mut name = path
                .strip_prefix(&root)?
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if entry.file_type()?.is_dir() {
                name.push('/');
            }
            names.push(name);
        }
        names.sort();

        if names.is_empty() {
            return Ok("The folder is empty.".to_string());
        }

        let list = names.join("\n");
        if list.chars().count() <= MAX_CHARS {
            return Ok(list);
        }
        let shown: String = list.chars().take(MAX_CHARS).collect();
        Ok(format!("{shown}\n[List cut off: {} entries]", names.len()))
    }
}

pub struct ReadFile {
    root: PathBuf,
}

impl ReadFile {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

#[derive(Deserialize)]
struct ReadArguments {
    path: String,
    #[serde(default)]
    offset: usize,
}

#[async_trait]
impl Tool for ReadFile {
    fn name(&self) -> &str {
        "read_file"
    }

    fn description(&self) -> &str {
        "Read a text file from the workspace folder. Long files are returned in parts."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "File inside the workspace, as given by list_files."
                },
                "offset": {
                    "type": "integer",
                    "description": "Character to start from, to continue a long file."
                }
            },
            "required": ["path"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String> {
        let ReadArguments { path, offset } = serde_json::from_value(arguments)?;
        let (_, file) = resolve(&self.root, &path)?;

        // Checked before opening: reading a pipe or device could block forever.
        let metadata = fs::metadata(&file)?;
        ensure!(metadata.is_file(), "'{path}' is not a file");
        ensure!(metadata.len() <= MAX_FILE_BYTES, "'{path}' is too large");

        let bytes = fs::read(&file)?;
        if bytes.contains(&0) {
            bail!("'{path}' is not a text file");
        }

        let text = String::from_utf8_lossy(&bytes);
        let total = text.chars().count();
        if total == 0 {
            return Ok("The file is empty.".to_string());
        }
        ensure!(offset < total, "'{path}' has only {total} characters");

        let part: String = text.chars().skip(offset).take(MAX_CHARS).collect();
        let next = offset + MAX_CHARS;
        if next < total {
            Ok(format!(
                "{part}\n[{total} characters in total. Continue with offset {next}.]"
            ))
        } else {
            Ok(part)
        }
    }
}
