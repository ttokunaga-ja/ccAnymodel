//! `handoff`: continues a conversation of the main Claude Code on another
//! provider. The main one's files are only read.
//!
//! The session format is not documented; what is relied on here is that each
//! line is a JSON object, that messages form a chain through `parentUuid`, and
//! that titles and the last prompt have lines of their own.

use crate::config::{Config, State, create_private_dir, home, write_context};
use crate::launch;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

struct Session {
    path: PathBuf,
    id: String,
    title: String,
    modified: SystemTime,
}

pub fn run(cfg: &Config, query: &str, provider: Option<&str>) -> Result<()> {
    let name = match provider {
        Some(name) => name.to_owned(),
        None => {
            State::load()?
                .context("引き継ぎ先がありません。-openai などを付けてください")?
                .provider
        }
    };
    let p = cfg.provider(&name)?;
    let session = find(&home().join(".claude/projects"), query)?;
    let tail = Tail::read(&session.path)?;
    let cwd = tail.cwd.context("会話の作業フォルダが分かりません")?;
    if !Path::new(&cwd).is_dir() {
        bail!("会話の作業フォルダがありません: {cwd}");
    }

    println!("引き継ぎ元  : {}", session.title);
    println!("              id {}", session.id);
    println!("作業フォルダ: {cwd}");
    println!("引き継ぎ先  : -{name} / {}", p.model());
    println!(
        "コピー      : {:.1} MB（本体の会話は読むだけで、変更しません）",
        session.path.metadata()?.len() as f64 / 1e6
    );
    if let Some(tokens) = tail.tokens {
        println!("送信する量  : 約 {tokens} トークン（元の会話の直近の入力量）");
    }
    println!("会話の全体が {name} に送られます。");
    print!("続行しますか？ [y/N]: ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !["y", "yes"].contains(&answer.trim().to_lowercase().as_str()) {
        println!("やめました。何も変更していません");
        return Ok(());
    }

    let project = session
        .path
        .parent()
        .and_then(Path::file_name)
        .context("会話の場所が分かりません")?;
    let dir = cfg.config_dir.join("projects").join(project);
    create_private_dir(&dir)?;
    copy(&session.path, &dir.join(format!("{}.jsonl", session.id)))?;
    std::env::set_current_dir(&cwd)?;
    // A fork keeps the copy as it is, so the same handoff can be repeated.
    let args = ["--resume", &session.id, "--fork-session"].map(Into::into);
    launch::run(cfg, Some(&name), &args)
}

/// By ID, else by a part of the title. Several matches are listed, not guessed.
fn find(projects: &Path, query: &str) -> Result<Session> {
    let wanted = query.to_lowercase();
    let mut found = Vec::new();
    for dir in std::fs::read_dir(projects)
        .with_context(|| format!("本体の会話がありません: {}", projects.display()))?
        .flatten()
    {
        for file in std::fs::read_dir(dir.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = file.path();
            if path.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            let id = path.file_stem().unwrap_or_default().to_string_lossy();
            let title = Tail::read(&path)?.title;
            if id == query || title.to_lowercase().contains(&wanted) {
                found.push(Session {
                    id: id.into_owned(),
                    title,
                    modified: file.metadata()?.modified()?,
                    path,
                });
            }
        }
    }
    if let Some(i) = found.iter().position(|s| s.id == query) {
        return Ok(found.swap_remove(i));
    }
    found.sort_by_key(|s| std::cmp::Reverse(s.modified));
    match found.len() {
        0 => bail!("「{query}」に当たる会話が見つかりません"),
        1 => Ok(found.remove(0)),
        n => {
            let list: Vec<String> = found
                .iter()
                .take(10)
                .map(|s| format!("  {}  {}", s.id, s.title))
                .collect();
            bail!(
                "「{query}」に {n} 件が当たります。ID で指定してください（新しい順）\n{}",
                list.join("\n")
            )
        }
    }
}

/// What the end of a session file tells. Files reach hundreds of megabytes,
/// and Claude Code repeats titles as a conversation grows.
struct Tail {
    title: String,
    cwd: Option<String>,
    tokens: Option<u64>,
}

impl Tail {
    fn read(path: &Path) -> Result<Self> {
        const LEN: u64 = 1 << 20;
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(LEN)))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let (mut custom, mut generated, mut prompt) = (None, None, None);
        let (mut cwd, mut tokens) = (None, None);
        for line in bytes.split(|b| *b == b'\n') {
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            let text = |key: &str| v[key].as_str().map(str::to_owned);
            custom = text("customTitle").or(custom);
            generated = text("aiTitle").or(generated);
            prompt = text("lastPrompt").or(prompt);
            cwd = text("cwd").or(cwd);
            let usage = &v["message"]["usage"];
            let sum: u64 = [
                "input_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ]
            .iter()
            .filter_map(|k| usage[k].as_u64())
            .sum();
            if sum > 0 && v["isSidechain"] != true {
                tokens = Some(sum);
            }
        }
        Ok(Self {
            title: custom
                .or(generated)
                .or(prompt.map(|p| p.replace('\n', " ").chars().take(60).collect()))
                .unwrap_or_else(|| "（無題）".to_owned()),
            cwd,
            tokens,
        })
    }
}

/// Attachments that belong to the conversation. The others carry the main
/// instance's CLAUDE.md, system prompt, skills, MCP servers and organization.
const ATTACHMENTS: [&str; 4] = [
    "file",
    "edited_text_file",
    "queued_command",
    "compact_file_reference",
];

/// Copies the messages and titles. Left out: what belongs to the main instance,
/// and thinking, whose signatures only its own provider takes.
fn copy(from: &Path, to: &Path) -> Result<()> {
    let tmp = to.with_extension(format!("{}.tmp", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| write_context(&tmp, e))?;
    let copied = (|| -> Result<()> {
        let mut out = BufWriter::new(file);
        let mut dropped: HashMap<String, Value> = HashMap::new();
        for line in BufReader::new(File::open(from)?).split(b'\n') {
            // The last line may still be in the middle of being written.
            let Ok(mut v) = serde_json::from_slice::<Value>(&line?) else {
                continue;
            };
            if portable(&mut v, &mut dropped) {
                serde_json::to_writer(&mut out, &v)?;
                out.write_all(b"\n")?;
            }
        }
        out.into_inner()?.sync_all()?;
        Ok(())
    })()
    .and_then(|()| std::fs::rename(&tmp, to).map_err(|e| write_context(to, e)));
    if copied.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    copied
}

/// Whether to keep the line, after adapting it. `dropped` maps the lines left
/// out to their parents, so that the chain stays whole.
fn portable(v: &mut Value, dropped: &mut HashMap<String, Value>) -> bool {
    let Some(uuid) = v["uuid"].as_str().map(str::to_owned) else {
        return ["custom-title", "ai-title", "summary"].contains(&v["type"].as_str().unwrap_or(""));
    };
    for key in ["parentUuid", "logicalParentUuid"] {
        if let Some(parent) = v[key].as_str().and_then(|p| dropped.get(p)) {
            v[key] = parent.clone();
        }
    }
    let keep = match v["type"].as_str() {
        Some("user" | "assistant" | "system") => true,
        Some("attachment") => v["attachment"]["type"]
            .as_str()
            .is_some_and(|t| ATTACHMENTS.contains(&t)),
        _ => false,
    };
    if !keep {
        dropped.insert(uuid, v["parentUuid"].clone());
        return false;
    }
    if v["type"] == "assistant"
        && let Some(blocks) = v["message"]["content"].as_array_mut()
    {
        blocks.retain(|b| {
            !["thinking", "redacted_thinking", "fallback"]
                .contains(&b["type"].as_str().unwrap_or(""))
        });
        if blocks.is_empty() {
            dropped.insert(uuid, v["parentUuid"].clone());
            return false;
        }
    }
    true
}
