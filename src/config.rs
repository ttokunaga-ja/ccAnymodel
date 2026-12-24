//! Paths, providers, keys and the last-used state.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

pub struct Provider {
    pub name: &'static str,
    /// Model for the opus, sonnet and fable tiers and subagents.
    pub model: String,
    /// Model for the haiku tier.
    pub small_model: String,
    pub key_file: PathBuf,
    /// Anthropic-compatible endpoint; Claude Code appends `/v1/messages`.
    /// With a relay, the OpenAI-compatible one the relay sends to.
    pub base_url: String,
    /// Whether requests go through the relay.
    pub relay: bool,
}

pub struct Config {
    pub claude_bin: Option<PathBuf>,
    /// CLAUDE_CONFIG_DIR of the launched Claude Code.
    pub config_dir: PathBuf,
    pub providers: Vec<Provider>,
}

/// name, model, haiku model, base URL, relay
const PROVIDERS: [(&str, &str, &str, &str, bool); 4] = [
    (
        "zai",
        "glm-5.4[1m]",
        "glm-5.3-flash[1m]",
        "https://api.z.ai/api/anthropic",
        false,
    ),
    (
        "openrouter",
        "nex-agi/nex-n2.5-pro:free",
        "nex-agi/nex-n2.5-pro:free",
        "https://openrouter.ai/api",
        false,
    ),
    (
        "refuseless",
        "glm-5.3-abliterated",
        "glm-5.3-abliterated",
        "https://api.refuseless.com",
        false,
    ),
    (
        "openai",
        "gpt-6.2-sol",
        "gpt-6-luna",
        "https://api.openai.com/v1",
        true,
    ),
];

/// Context windows from codex-anymodel's catalogs. It bundles none for Z.ai.
pub fn context_window(model: &str) -> Option<u32> {
    match model {
        // They take 1,050,000, but a request above this costs twice as much.
        m if m.starts_with("gpt-6") => Some(272_000),
        "nex-agi/nex-n2.5-pro:free" | "inclusionai/ling-3.0-flash-vl:free" => Some(262_144),
        "nvidia/nemotron-3-ultra-550b-a55b:free" => Some(1_000_000),
        "glm-5.3-abliterated"
        | "glm-5.3-flash-abliterated"
        | "deepseek-v4.1-flash-abliterated"
        | "deepseek-v4.1-flash-fast"
        | "minimax-m3.1-flash" => Some(1_048_576),
        _ => None,
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    claude_bin: Option<String>,
    config_dir: Option<String>,
    #[serde(default)]
    providers: BTreeMap<String, FileProvider>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileProvider {
    model: Option<String>,
    key_file: Option<String>,
    base_url: Option<String>,
}

pub fn home() -> PathBuf {
    dirs::home_dir().expect("home directory is not available")
}

/// cc-anymodel's own directory: config, keys and state.
pub fn own_dir() -> PathBuf {
    home().join(".config/cc-anymodel")
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None if p == "~" => home(),
        None => PathBuf::from(p),
    }
}

impl Config {
    pub fn load(explicit: Option<&Path>) -> Result<Self> {
        let explicit = explicit.map(Path::to_path_buf).or_else(|| {
            std::env::var_os("CC_ANYMODEL_CONFIG")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        });
        let required = explicit.is_some();
        let path = explicit.unwrap_or_else(|| own_dir().join("config.toml"));
        let file: FileConfig = match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("設定ファイルの形式が不正です: {}", path.display()))?,
            Err(e) if !required && e.kind() == ErrorKind::NotFound => FileConfig::default(),
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("設定ファイルを読めません: {}", path.display()));
            }
        };

        let mut providers: Vec<Provider> = PROVIDERS
            .iter()
            .map(|&(name, model, small_model, base_url, relay)| Provider {
                name,
                model: model.to_owned(),
                small_model: small_model.to_owned(),
                key_file: own_dir().join(format!("{name}.key")),
                base_url: base_url.to_owned(),
                relay,
            })
            .collect();
        for (name, f) in file.providers {
            let Some(p) = providers.iter_mut().find(|p| p.name == name) else {
                bail!(
                    "設定ファイル {} の [providers.{name}] は使えません。書けるのは zai、openrouter、refuseless、openai です",
                    path.display()
                );
            };
            if let Some(model) = f.model {
                p.small_model = model.clone();
                p.model = model;
            }
            if let Some(v) = f.key_file {
                p.key_file = expand(&v);
            }
            if let Some(url) = f.base_url {
                if !allowed_base_url(&url) {
                    bail!(
                        "[providers.{name}] の base_url は https か、ループバックの http にしてください"
                    );
                }
                p.base_url = url;
            }
        }

        let config_dir = file
            .config_dir
            .as_deref()
            .map_or_else(|| home().join(".cc-anymodel"), expand);
        check_config_dir(&config_dir)?;
        Ok(Self {
            claude_bin: file.claude_bin.as_deref().map(expand),
            config_dir,
            providers,
        })
    }

    pub fn provider(&self, name: &str) -> Result<&Provider> {
        self.providers
            .iter()
            .find(|p| p.name == name)
            .with_context(|| {
                format!("提供元 {name} は使えません。-zai などを指定して起動し直してください")
            })
    }

    /// `claude_bin`, or the first executable `claude` on PATH.
    pub fn find_claude(&self) -> Result<PathBuf> {
        let executable = |p: &Path| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        };
        if let Some(bin) = &self.claude_bin {
            if !executable(bin) {
                bail!("claude_bin が実行できません: {}", bin.display());
            }
            return Ok(bin.clone());
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .filter(|d| !d.as_os_str().is_empty())
            .map(|d| d.join("claude"))
            .find(|p| executable(p))
            .context(
                "claude が見つかりません。Claude Code を入れるか（https://code.claude.com/docs/en/setup）、設定の claude_bin で指定してください",
            )
    }
}

fn allowed_base_url(url: &str) -> bool {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    match scheme {
        "https" => true,
        "http" => ["127.0.0.1", "localhost", "[::1]"].iter().any(|host| {
            authority.strip_prefix(host).is_some_and(|port| {
                port.is_empty()
                    || port
                        .strip_prefix(':')
                        .is_some_and(|n| n.parse::<u16>().is_ok())
            })
        }),
        _ => false,
    }
}

/// Claude Code writes into this directory, so it must be apart from the main
/// one: not `~/.claude`, inside it, or a parent of it.
fn check_config_dir(dir: &Path) -> Result<()> {
    // Resolve symlinks as far as the path exists.
    let resolve = |p: &Path| {
        p.ancestors()
            .find_map(|a| Some(a.canonicalize().ok()?.join(p.strip_prefix(a).ok()?)))
            .unwrap_or_else(|| p.to_path_buf())
    };
    let (ours, main) = (resolve(dir), resolve(&home().join(".claude")));
    if !dir.is_absolute()
        || dir.components().any(|c| c == Component::ParentDir)
        || ours.starts_with(&main)
        || main.starts_with(&ours)
    {
        bail!(
            "config_dir は ~/.claude と重ならない絶対パスにしてください: {}",
            dir.display()
        );
    }
    Ok(())
}

/// Says what to allow when a sandbox rejected a write.
pub fn write_context(path: &Path, e: std::io::Error) -> anyhow::Error {
    let hint = if e.kind() == ErrorKind::PermissionDenied {
        "。サンドボックス内なら、このパスへの書き込みを許可してください"
    } else {
        ""
    };
    anyhow::anyhow!("{} に書き込めません（{e}）{hint}", path.display())
}

pub fn create_private_dir(dir: &Path) -> Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| write_context(dir, e))
}

/// Creates a new 0600 file; fails if it exists.
pub fn create_private_file(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(text.as_bytes())
}

/// Checks a key without ever putting it into a message.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty() && !key.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Provider {
    pub fn read_key(&self) -> Result<String> {
        let path = &self.key_file;
        let text = std::fs::read_to_string(path).with_context(|| {
            format!(
                "-{} の API キーを読めません: {}（cc-anymodel init で置き場所を確認できます）",
                self.name,
                path.display()
            )
        })?;
        let mode = path.metadata()?.permissions().mode();
        if mode & 0o077 != 0 {
            eprintln!(
                "cc-anymodel: 警告: キーを他の利用者が読めます。chmod 600 {}",
                path.display()
            );
        }
        let key = text.trim();
        if !is_valid_key(key) {
            bail!(
                "API キーが空か、空白や改行を含んでいます: {}",
                path.display()
            );
        }
        Ok(key.to_owned())
    }
}

/// What was launched last by hand.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub provider: String,
    /// Absent means the provider's default.
    pub model: Option<String>,
}

fn state_path() -> PathBuf {
    own_dir().join("state.json")
}

impl State {
    pub fn load() -> Result<Option<Self>> {
        let path = state_path();
        let context = || {
            format!(
                "前回の内容を読めません: {}（提供元を指定して起動すると作り直します）",
                path.display()
            )
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map(Some).with_context(context),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(context),
        }
    }

    /// Atomic: concurrent launches see the old file or the new one.
    pub fn save(&self) -> Result<()> {
        create_private_dir(&own_dir())?;
        let path = state_path();
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let text = serde_json::to_string(self)?;
        create_private_file(&tmp, &text)
            .and_then(|()| std::fs::rename(&tmp, &path))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                write_context(&path, e)
            })
    }
}
