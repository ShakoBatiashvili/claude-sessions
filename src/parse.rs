//! Reads Claude Code session transcripts (JSONL). The format is internal to
//! Claude Code, so everything here is lenient: unknown records, odd field types
//! and broken lines are skipped instead of failing the file.

use memchr::memmem;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;
use serde_json::value::RawValue;
use std::io::{self, BufRead};

/// Lines bigger than this are only parsed when they could hold a prompt or a title.
pub const BIG_LINE: usize = 256 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Prompt {
    pub ts: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    pub custom_title: Option<String>,
    pub ai_title: Option<String>,
    pub last_prompt: Option<String>,
    pub first_ts: Option<String>,
    pub last_ts: Option<String>,
    pub cwd: Option<String>,
    pub branch: Option<String>,
    pub entrypoint: Option<String>,
    pub first_uuid: Option<String>,
    pub prompts: Vec<Prompt>,
    /// Bytes of complete (newline-terminated) lines read.
    pub consumed: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rec<'a> {
    #[serde(rename = "type", default)]
    ty: Option<Value>,
    #[serde(default)]
    timestamp: Option<Value>,
    #[serde(default)]
    custom_title: Option<Value>,
    #[serde(default)]
    ai_title: Option<Value>,
    #[serde(default)]
    last_prompt: Option<Value>,
    #[serde(default)]
    cwd: Option<Value>,
    #[serde(default)]
    git_branch: Option<Value>,
    #[serde(default)]
    entrypoint: Option<Value>,
    #[serde(default)]
    uuid: Option<Value>,
    #[serde(default)]
    is_meta: Option<Value>,
    #[serde(default)]
    is_sidechain: Option<Value>,
    #[serde(default)]
    is_compact_summary: Option<Value>,
    #[serde(default)]
    tool_use_result: Option<IgnoredAny>,
    #[serde(default)]
    origin: Option<Value>,
    #[serde(default, borrow)]
    message: Option<&'a RawValue>,
}

fn s(v: &Option<Value>) -> Option<&str> {
    v.as_ref().and_then(|v| v.as_str())
}

fn nonempty(v: &Option<Value>) -> Option<String> {
    s(v).map(str::trim)
        .filter(|x| !x.is_empty())
        .map(String::from)
}

fn truthy(v: &Option<Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

const TITLE_MARKERS: [&[u8]; 3] = [
    br#""type":"custom-title""#,
    br#""type":"ai-title""#,
    br#""type":"last-prompt""#,
];

impl Parsed {
    pub fn feed_line(&mut self, line: &[u8]) {
        if line.is_empty() {
            return;
        }
        if line.len() > BIG_LINE {
            let userish = memmem::find(line, br#""type":"user""#).is_some()
                && memmem::find(line, br#""toolUseResult":"#).is_none();
            let titled = TITLE_MARKERS
                .iter()
                .any(|m| memmem::find(line, m).is_some());
            if !userish && !titled {
                return;
            }
        }
        let rec: Rec = match serde_json::from_slice(line) {
            Ok(r) => r,
            Err(_) => return,
        };
        if let Some(ts) = s(&rec.timestamp) {
            if self.first_ts.is_none() {
                self.first_ts = Some(ts.to_string());
            }
            self.last_ts = Some(ts.to_string());
        }
        match s(&rec.ty) {
            Some("custom-title") => {
                if let Some(t) = nonempty(&rec.custom_title) {
                    self.custom_title = Some(t);
                }
            }
            Some("ai-title") => {
                if let Some(t) = nonempty(&rec.ai_title) {
                    self.ai_title = Some(t);
                }
            }
            Some("last-prompt") => {
                if let Some(t) = nonempty(&rec.last_prompt) {
                    self.last_prompt = Some(t);
                }
            }
            Some("user") => self.user(&rec),
            _ => {}
        }
    }

    fn user(&mut self, rec: &Rec) {
        if self.first_uuid.is_none() {
            self.first_uuid = nonempty(&rec.uuid);
        }
        if self.cwd.is_none() {
            self.cwd = nonempty(&rec.cwd);
        }
        if let Some(b) = nonempty(&rec.git_branch) {
            self.branch = Some(b);
        }
        if self.entrypoint.is_none() {
            self.entrypoint = nonempty(&rec.entrypoint);
        }
        if let Some(text) = prompt_text(rec) {
            self.prompts.push(Prompt {
                ts: s(&rec.timestamp).map(String::from),
                text,
            });
        }
    }
}

fn prompt_text(rec: &Rec) -> Option<String> {
    if truthy(&rec.is_meta)
        || truthy(&rec.is_sidechain)
        || truthy(&rec.is_compact_summary)
        || rec.tool_use_result.is_some()
    {
        return None;
    }
    if let Some(Value::Object(o)) = &rec.origin
        && let Some(kind) = o.get("kind").and_then(|k| k.as_str())
        && kind != "human"
    {
        return None;
    }
    let msg: Value = serde_json::from_str(rec.message?.get()).ok()?;
    let text = match msg.get("content")? {
        Value::String(t) => t.clone(),
        Value::Array(blocks) => {
            let ty = |b: &Value| b.get("type").and_then(|t| t.as_str()).map(String::from);
            if blocks
                .iter()
                .any(|b| ty(b).as_deref() == Some("tool_result"))
            {
                return None;
            }
            blocks
                .iter()
                .filter(|b| ty(b).as_deref() == Some("text"))
                .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => return None,
    };
    clean_prompt(&text)
}

const WRAPPERS: [&str; 13] = [
    "This session is being continued from a previous conversation",
    "<task-notification>",
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<local-command-caveat>",
    "<bash-input>",
    "<bash-stdout>",
    "<bash-stderr>",
    "<system-reminder>",
    "<user-prompt-submit-hook>",
    "<command-stdout>",
    "[Request interrupted",
    "Caveat:",
];

fn between<'a>(t: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = t.find(open)? + open.len();
    let end = t[start..].find(close)? + start;
    Some(&t[start..end])
}

/// Turns a raw user message into the text you typed, or None when it is
/// something Claude Code injected (command output, notifications, ...).
pub fn clean_prompt(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if t.starts_with("<command-name>") || t.starts_with("<command-message>") {
        let name = between(t, "<command-name>", "</command-name>")?.trim();
        if name.is_empty() {
            return None;
        }
        let name = if name.starts_with('/') {
            name.to_string()
        } else {
            format!("/{name}")
        };
        let args = between(t, "<command-args>", "</command-args>")
            .unwrap_or("")
            .trim();
        return Some(if args.is_empty() {
            name
        } else {
            format!("{name} {args}")
        });
    }
    if WRAPPERS.iter().any(|w| t.starts_with(w)) {
        return None;
    }
    Some(t.to_string())
}

/// Parses every complete line from the reader. A trailing line without a
/// newline is left for the next pass (Claude may still be writing it).
pub fn parse_reader<R: BufRead>(mut r: R) -> io::Result<Parsed> {
    let mut p = Parsed::default();
    let mut buf = Vec::with_capacity(64 * 1024);
    loop {
        buf.clear();
        let n = r.read_until(b'\n', &mut buf)?;
        if n == 0 || buf.last() != Some(&b'\n') {
            break;
        }
        p.consumed += n as u64;
        let mut line = &buf[..buf.len() - 1];
        if line.last() == Some(&b'\r') {
            line = &line[..line.len() - 1];
        }
        p.feed_line(line);
    }
    Ok(p)
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
