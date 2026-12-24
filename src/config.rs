//! Paths, providers, keys and the last-used state. Providers and models are
//! data in the config file; the code knows none of them.

use crate::os;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    #[serde(skip)]
    pub name: String,
    /// LiteLLM's name for the provider. Set: requests go through the relay.
    pub litellm: Option<String>,
    /// Anthropic-compatible endpoint; Claude Code appends `/v1/messages`.
    /// With a relay, where it sends to instead of LiteLLM's default.
    pub base_url: Option<String>,
    /// The first is the default, for the opus, sonnet and fable tiers and
    /// subagents.
    pub models: Vec<Model>,
    /// Model for the haiku tier.
    pub small_model: Option<String>,
    key_file: Option<String>,
    #[serde(default)]
    pub litellm_params: toml::Table,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub name: String,
    pub context: Option<u32>,
}

pub struct Config {
    pub path: PathBuf,
    pub claude_bin: Option<PathBuf>,
    /// CLAUDE_CONFIG_DIR of the launched Claude Code.
    pub config_dir: PathBuf,
    pub providers: Vec<Provider>,
}

/// Ready-made entries for the config file.
const PRESETS: [(&str, &str); 5] = [
    ("openai", include_str!("../presets/openai.toml")),
    ("gemini", include_str!("../presets/gemini.toml")),
    ("zai", include_str!("../presets/zai.toml")),
    ("openrouter", include_str!("../presets/openrouter.toml")),
    ("refuseless", include_str!("../presets/refuseless.toml")),
];
const HEADER: &str = include_str!("../presets/header.toml");
/// What `init` sets up, and what applies while there is no config file.
pub const DEFAULT: [&str; 2] = ["openai", "gemini"];

pub fn preset(name: &str) -> Option<&'static str> {
    PRESETS.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

/// A new config file with these presets.
pub fn new_file(presets: &[&str]) -> String {
    std::iter::once(HEADER)
        .chain(presets.iter().filter_map(|n| preset(n)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `-zai` → `zai`. Shorter words are claude's own flags, such as `-p`.
pub fn provider_flag(arg: &str) -> Option<&str> {
    arg.strip_prefix('-').filter(|n| is_provider_name(n))
}

fn is_provider_name(name: &str) -> bool {
    name.len() >= 3
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    claude_bin: Option<String>,
    config_dir: Option<String>,
    #[serde(default)]
    providers: BTreeMap<String, Provider>,
}

pub fn home() -> PathBuf {
    std::env::home_dir().expect("home directory is not available")
}

/// cc-anymodel's own directory: config, keys and state.
pub fn own_dir() -> PathBuf {
    home().join(".config").join("cc-anymodel")
}

fn expand(p: &str) -> PathBuf {
    let rest = p.strip_prefix("~/");
    match rest.or_else(|| p.strip_prefix("~\\").filter(|_| cfg!(windows))) {
        Some(rest) => home().join(rest),
        None if p == "~" => home(),
        None => PathBuf::from(p),
    }
}

/// The config file, and whether the user named it.
pub fn file_path(explicit: Option<&Path>) -> (PathBuf, bool) {
    let named = explicit.map(Path::to_path_buf).or_else(|| {
        std::env::var_os("CC_ANYMODEL_CONFIG")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    });
    let required = named.is_some();
    (
        named.unwrap_or_else(|| own_dir().join("config.toml")),
        required,
    )
}

impl Config {
    pub fn load(explicit: Option<&Path>) -> Result<Self> {
        let (path, required) = file_path(explicit);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if !required && e.kind() == ErrorKind::NotFound => new_file(&DEFAULT),
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("設定ファイルを読めません: {}", path.display()));
            }
        };
        let file: FileConfig = toml::from_str(&text)
            .with_context(|| format!("設定ファイルの形式が不正です: {}", path.display()))?;
        let mut providers = Vec::new();
        for (name, mut p) in file.providers {
            let wrong = if !is_provider_name(&name) {
                "の名前は、小文字で始まる 3 文字以上の英小文字・数字・-・_ にしてください"
            } else if p.models.is_empty() {
                "の models にモデルを 1 つ以上書いてください"
            } else if p.litellm.is_none() && p.base_url.is_none() {
                "には litellm か base_url が必要です"
            } else if p.litellm.is_none() && !p.litellm_params.is_empty() {
                "の litellm_params は litellm と一緒に使います"
            } else if p.base_url.as_deref().is_some_and(|u| !allowed_base_url(u)) {
                "の base_url は https か、ループバックの http にしてください"
            } else {
                p.name = name;
                providers.push(p);
                continue;
            };
            bail!("{} の [providers.{name}] {wrong}", path.display());
        }

        let config_dir = file
            .config_dir
            .as_deref()
            .map_or_else(|| home().join(".cc-anymodel"), expand);
        check_config_dir(&config_dir)?;
        Ok(Self {
            path,
            claude_bin: file.claude_bin.as_deref().map(expand),
            config_dir,
            providers,
        })
    }

    pub fn provider(&self, name: &str) -> Result<&Provider> {
        self.providers
            .iter()
            .find(|p| p.name == name)
            .with_context(|| match preset(name) {
                Some(_) => format!(
                    "-{name} はまだ設定にありません。cc-anymodel init -{name} で追加できます"
                ),
                None => format!(
                    "-{name} は使えません。{} に [providers.{name}] を書くと使えます",
                    self.path.display()
                ),
            })
    }

    /// `claude_bin`, or the first executable `claude` on PATH.
    pub fn find_claude(&self) -> Result<PathBuf> {
        if let Some(bin) = &self.claude_bin {
            if !os::is_executable(bin) {
                bail!("claude_bin が実行できません: {}", bin.display());
            }
            return Ok(bin.clone());
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .filter(|d| !d.as_os_str().is_empty())
            .map(|d| d.join(format!("claude{}", std::env::consts::EXE_SUFFIX)))
            .find(|p| os::is_executable(p))
            .context(if cfg!(windows) {
                // Through a .cmd, arguments and the end of claude are cmd.exe's.
                "claude.exe が見つかりません。Claude Code を npm 以外の方法で入れるか（https://code.claude.com/docs/en/setup）、設定の claude_bin で指定してください"
            } else {
                "claude が見つかりません。Claude Code を入れるか（https://code.claude.com/docs/en/setup）、設定の claude_bin で指定してください"
            })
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
    os::private_dir()
        .recursive(true)
        .create(dir)
        .map_err(|e| write_context(dir, e))
}

/// Creates a new file for this user alone; fails if it exists.
pub fn create_private_file(path: &Path, text: &str) -> std::io::Result<()> {
    os::private_file()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(text.as_bytes())
}

/// Checks a key without ever putting it into a message.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty() && !key.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Provider {
    pub fn model(&self) -> &str {
        &self.models[0].name
    }

    pub fn small_model(&self) -> &str {
        self.small_model.as_deref().unwrap_or(self.model())
    }

    pub fn context(&self, model: &str) -> Option<u32> {
        self.models.iter().find(|m| m.name == model)?.context
    }

    pub fn key_file(&self) -> PathBuf {
        self.key_file
            .as_deref()
            .map_or_else(|| own_dir().join(format!("{}.key", self.name)), expand)
    }

    pub fn read_key(&self) -> Result<String> {
        let path = &self.key_file();
        let text = std::fs::read_to_string(path).with_context(|| {
            format!(
                "-{} の API キーを読めません: {}（cc-anymodel init で置き場所を確認できます）",
                self.name,
                path.display()
            )
        })?;
        if os::others_can_read(path) {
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
