//! Builds the isolated environment and hands over to `claude`.

use crate::config::{Config, State, create_private_dir, home};
use crate::{os, relay};
use anyhow::{Context, Result, bail};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

/// Inherited variables that choose an endpoint, credential or model.
fn is_inherited(name: &str) -> bool {
    // Windows does not tell upper case from lower case here.
    let upper = name.to_ascii_uppercase();
    let name = if cfg!(windows) { &upper } else { name };
    ["ANTHROPIC_", "CLAUDE_CODE_USE_", "CLAUDE_CODE_OAUTH_"]
        .iter()
        .any(|p| name.starts_with(p))
        || [
            "CLAUDE_CODE_SUBAGENT_MODEL",
            "CLAUDE_CODE_SUBAGENT_MODEL_FORCE",
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
            "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
            "CLAUDE_CODE_ALWAYS_ENABLE_EFFORT",
        ]
        .contains(&name)
}

/// `claude` with cc-anymodel's own config dir and no inherited provider.
pub fn isolated(cfg: &Config, claude: &Path) -> Command {
    let mut cmd = Command::new(claude);
    for (name, _) in std::env::vars_os() {
        if is_inherited(&name.to_string_lossy()) {
            cmd.env_remove(name);
        }
    }
    cmd.env("CLAUDE_CONFIG_DIR", &cfg.config_dir)
        .env("DISABLE_AUTOUPDATER", "1");
    cmd
}

/// Returns only on failure.
pub fn run(cfg: &Config, flag: Option<&str>, args: &[OsString]) -> Result<()> {
    // Words after claude's own `--` are prompt text, not options.
    let options: Vec<&str> = args
        .iter()
        .take_while(|a| *a != "--")
        .filter_map(|a| a.to_str())
        .collect();
    if options
        .iter()
        .any(|a| *a == "--max-budget-usd" || a.starts_with("--max-budget-usd="))
    {
        eprintln!(
            "cc-anymodel: 警告: --max-budget-usd は正しく効かない可能性があります。費用は提供元の管理画面で確認してください"
        );
    }
    let claude = cfg.find_claude()?;
    let mut cmd = isolated(cfg, &claude);
    cmd.args(args);
    // Help and version talk to no provider.
    if !options
        .iter()
        .any(|a| ["-h", "--help", "-v", "--version"].contains(a))
    {
        set_provider(&mut cmd, cfg, flag, &options)?;
    }
    Err(os::hand_over(&mut cmd))
        .with_context(|| format!("claude を起動できません: {}", claude.display()))
}

fn set_provider(
    cmd: &mut Command,
    cfg: &Config,
    flag: Option<&str>,
    options: &[&str],
) -> Result<()> {
    check_settings(&std::env::current_dir()?)?;
    let given = model_option(options);
    let (name, last_model) = match flag {
        Some(name) => (name.to_owned(), None),
        None => {
            let state = State::load()?.context(
                "前回の提供元がありません。cc-anymodel init で準備し、-zai などを指定して起動してください",
            )?;
            (state.provider, state.model)
        }
    };
    let p = cfg.provider(&name)?;
    if p.litellm.is_some()
        && let Some(a) = options
            .iter()
            .find(|a| ["--bg", "--background"].contains(a))
    {
        bail!("{a} は中継を使う提供元では使えません。会話より先に中継が止まるためです");
    }
    let key = p.read_key()?;
    let model = given.map(str::to_owned).or(last_model);

    // A concrete model takes over every tier; an alias picks one of them.
    let [opus, sonnet, haiku, fable, subagent] = match &model {
        Some(m) if alias(m).is_none() => [m.as_str(); 5],
        _ => [p.model(), p.model(), p.small_model(), p.model(), p.model()],
    };
    let effective = match &model {
        None => opus,
        Some(m) => match alias(m).as_deref() {
            None => m,
            Some("sonnet") => sonnet,
            Some("haiku") => haiku,
            Some("fable") => fable,
            Some(_) => opus,
        },
    };
    cmd.env("ANTHROPIC_API_KEY", "")
        .env("ANTHROPIC_DEFAULT_OPUS_MODEL", opus)
        .env("ANTHROPIC_DEFAULT_SONNET_MODEL", sonnet)
        .env("ANTHROPIC_DEFAULT_HAIKU_MODEL", haiku)
        .env("ANTHROPIC_DEFAULT_FABLE_MODEL", fable)
        .env("CLAUDE_CODE_SUBAGENT_MODEL", subagent);
    if given.is_none() {
        cmd.env("ANTHROPIC_MODEL", model.as_deref().unwrap_or(opus));
    }
    if let Some(window) = p.context(effective) {
        cmd.env("CLAUDE_CODE_MAX_CONTEXT_TOKENS", window.to_string());
    }

    create_private_dir(&cfg.config_dir)?;
    let (base_url, token) = if p.litellm.is_some() {
        // The relay is on this machine; a proxy could not reach it.
        for name in ["NO_PROXY", "no_proxy"] {
            let hosts = std::env::var(name).unwrap_or_default();
            let hosts = [hosts.as_str(), "127.0.0.1"];
            cmd.env(name, hosts.join(",").trim_start_matches(','));
        }
        cmd.env("CLAUDE_CODE_ALWAYS_ENABLE_EFFORT", "1");
        let relay = relay::start(p, &key)?;
        (relay.base_url, relay.token)
    } else {
        (p.base_url.clone().unwrap_or_default(), key)
    };
    cmd.env("ANTHROPIC_BASE_URL", base_url)
        .env("ANTHROPIC_AUTH_TOKEN", token);
    if (flag.is_some() || given.is_some()) && !is_print(options) {
        let state = State {
            provider: name,
            model: given.map(str::to_owned),
        };
        // Remembering is a convenience; it must not block the launch.
        if let Err(e) = state.save() {
            eprintln!("cc-anymodel: 警告: 前回の内容を保存できません: {e:#}");
        }
    }
    Ok(())
}

/// The value of the last `--model`, which claude receives as written.
fn model_option<'a>(options: &[&'a str]) -> Option<&'a str> {
    let mut model = None;
    for (i, a) in options.iter().enumerate() {
        if *a == "--model" {
            model = options.get(i + 1).copied();
        } else if let Some(v) = a.strip_prefix("--model=") {
            model = Some(v);
        }
    }
    model.filter(|m| !m.is_empty())
}

/// The lower-case tier name if `model` is one of claude's aliases.
fn alias(model: &str) -> Option<String> {
    let lower = model.to_ascii_lowercase();
    let name = lower.strip_suffix("[1m]").unwrap_or(&lower);
    ["opus", "sonnet", "haiku", "fable", "opusplan", "default"]
        .contains(&name)
        .then(|| name.to_owned())
}

/// `-p`, `--print`, or `p` inside a short cluster such as `-cp`.
fn is_print(options: &[&str]) -> bool {
    options.iter().any(|a| {
        *a == "--print"
            || a.strip_prefix('-')
                .is_some_and(|c| c.chars().all(|c| c.is_ascii_alphabetic()) && c.contains('p'))
    })
}

/// Stops if a project settings file would override the provider (I-5), looking
/// from `cwd` up to the repository root.
fn check_settings(cwd: &Path) -> Result<()> {
    let depth = cwd
        .ancestors()
        // As git has it: a file in worktrees, and an empty directory is nothing.
        .position(|d| d.join(".git").is_file() || d.join(".git/HEAD").exists())
        .unwrap_or(0);
    for dir in cwd.ancestors().take(depth + 1) {
        for name in ["settings.json", "settings.local.json"] {
            check_settings_file(&dir.join(".claude").join(name))?;
        }
    }
    Ok(())
}

/// Messages name the file and the key, never a value.
fn check_settings_file(path: &Path) -> Result<()> {
    let shown = path.display();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(());
        }
        Err(e) => bail!("{shown} を確認できないため起動しません（{e}）"),
    };
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        anyhow::anyhow!(
            "{shown} を解析できないため起動しません（{} 行 {} 列の JSON が不正です）",
            e.line(),
            e.column()
        )
    })?;
    let Some(settings) = json.as_object() else {
        bail!("{shown} が JSON のオブジェクトではないため起動しません");
    };
    // Started in HOME, claude would read the main settings as the project's.
    let is_main = path
        .canonicalize()
        .ok()
        .zip(home().join(".claude").canonicalize().ok())
        .is_some_and(|(p, main)| p.starts_with(main));
    let remedy = if is_main {
        "これは本体の設定なので変更せず、別のフォルダで実行してください"
    } else {
        "この指定を外してください"
    };
    let stop = |key: &str| {
        anyhow::anyhow!("{shown} の {key} が接続先や認証を上書きするため起動しません。{remedy}")
    };
    if settings.contains_key("apiKeyHelper") {
        return Err(stop("apiKeyHelper"));
    }
    let env = match settings.get("env") {
        None => return Ok(()),
        Some(v) => v.as_object().ok_or_else(|| {
            anyhow::anyhow!("{shown} の env がオブジェクトではないため起動しません")
        })?,
    };
    match env.keys().find(|k| {
        is_inherited(k) || ["CLAUDE_CONFIG_DIR", "DISABLE_AUTOUPDATER"].contains(&k.as_str())
    }) {
        Some(k) => Err(stop(&format!("env.{k}"))),
        None => Ok(()),
    }
}
