//! `init`, `status` and `uninstall`.

use crate::config::{
    Config, DEFAULT, Provider, State, create_private_dir, create_private_file, file_path,
    is_valid_key, new_file, own_dir, preset, write_context,
};
use crate::launch::isolated;
use crate::relay;
use anyhow::{Context, Result, bail};
use std::io::{IsTerminal, Write};
use std::path::Path;

/// Creates the config file, or adds the named presets to it, then asks for
/// missing keys and installs the relay if a provider needs it. Safe to repeat:
/// nothing that exists is overwritten.
pub fn init(explicit: Option<&Path>, names: &[&str]) -> Result<()> {
    let (path, _) = file_path(explicit);
    for name in names {
        if preset(name).is_none() {
            bail!(
                "-{name} の用意はありません。{} に [providers.{name}] を書いてください（書き方はファイルの先頭にあります）",
                path.display()
            );
        }
    }
    create_private_dir(&own_dir())?;
    if path.exists() {
        let cfg = Config::load(explicit)?;
        let mut text = std::fs::read_to_string(&path)?;
        for name in names {
            if cfg.providers.iter().any(|p| p.name == *name) {
                println!("-{name} は設定にあります");
                continue;
            }
            text = format!(
                "{}\n\n{}",
                text.trim_end(),
                preset(name).unwrap_or_default()
            );
            std::fs::write(&path, &text).map_err(|e| write_context(&path, e))?;
            println!("-{name} を設定に追加しました");
        }
    } else {
        let names = if names.is_empty() { &DEFAULT } else { names };
        create_private_file(&path, &new_file(names)).map_err(|e| write_context(&path, e))?;
        println!("設定を作りました");
    }

    let cfg = Config::load(explicit)?;
    create_private_dir(&cfg.config_dir)?;
    println!("提供元とモデルの設定: {}", path.display());
    println!("Claude Code の設定先: {}", cfg.config_dir.display());
    if std::io::stdin().is_terminal() {
        for p in cfg.providers.iter().filter(|p| !p.key_file().exists()) {
            ask_key(p)?;
        }
    }
    println!(
        "API キー（使うものだけ、ファイルに 1 行で置{}）:",
        if cfg!(windows) {
            "く"
        } else {
            "いて chmod 600"
        }
    );
    for p in &cfg.providers {
        println!(
            "  -{:<11} {} {}",
            p.name,
            key_mark(p),
            p.key_file().display()
        );
    }
    if let Err(e) = cfg.find_claude() {
        println!("{e:#}");
    }
    if cfg.providers.iter().any(|p| p.litellm.is_some()) {
        relay::install()?;
    }
    for p in &cfg.providers {
        println!("起動: cc-anymodel -{}", p.name);
    }
    Ok(())
}

fn ask_key(p: &Provider) -> Result<()> {
    let prompt = format!("{} の API キー（表示しません。空なら飛ばします）: ", p.name);
    let input = rpassword::prompt_password(prompt)?;
    let key = input.trim();
    if key.is_empty() {
        return Ok(());
    }
    if !is_valid_key(key) {
        println!("空白を含むため保存しませんでした");
        return Ok(());
    }
    let path = p.key_file();
    if let Some(dir) = path.parent() {
        create_private_dir(dir)?;
    }
    create_private_file(&path, &format!("{key}\n")).map_err(|e| write_context(&path, e))?;
    println!("保存しました: {}", path.display());
    Ok(())
}

fn key_mark(p: &Provider) -> &'static str {
    if p.key_file().is_file() { "✓" } else { "✗" }
}

pub fn status(cfg: &Config) -> Result<()> {
    match State::load() {
        Ok(Some(s)) => println!(
            "前回        : -{} / {}",
            s.provider,
            s.model.as_deref().unwrap_or("既定のモデル")
        ),
        Ok(None) => println!("前回        : なし"),
        Err(e) => println!("前回        : {e:#}"),
    }
    println!("提供元とモデル（先頭が既定）:");
    for p in &cfg.providers {
        let models: Vec<&str> = p.models.iter().map(|m| m.name.as_str()).collect();
        println!(
            "  -{:<11} キー {}  {}",
            p.name,
            key_mark(p),
            models.join(", ")
        );
    }
    println!("設定        : {}", cfg.path.display());
    println!(
        "中継        : {}",
        if relay::is_installed() {
            "あり"
        } else {
            "なし（cc-anymodel init で入ります）"
        }
    );
    match cfg.find_claude() {
        Ok(claude) => {
            let version = isolated(cfg, &claude)
                .arg("--version")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
            println!(
                "claude      : {}（{}）",
                claude.display(),
                version.as_deref().unwrap_or("版を確認できません")
            );
        }
        Err(e) => println!("claude      : {e:#}"),
    }
    println!("設定先      : {}", cfg.config_dir.display());
    Ok(())
}

/// Removes this binary and the relay it installed, after asking. Settings,
/// keys and conversations stay.
pub fn uninstall(cfg: &Config) -> Result<()> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let relay = relay::dir();
    println!("削除するもの:\n  {}", exe.display());
    if relay.exists() {
        println!("  {}（中継）", relay.display());
    }
    println!(
        "残すもの:\n  {}（設定と API キー）\n  {}（会話と Claude Code の設定）",
        own_dir().display(),
        cfg.config_dir.display()
    );
    println!("claude と ~/.claude には触れません。動いている cc-anymodel は先に終了してください");
    print!("削除しますか？ [y/N]: ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !["y", "yes"].contains(&answer.trim().to_lowercase().as_str()) {
        println!("やめました。何も変更していません");
        return Ok(());
    }
    if relay.exists() {
        std::fs::remove_dir_all(&relay)
            .with_context(|| format!("削除できません: {}", relay.display()))?;
        // Ours too, once nothing else is in it.
        let _ = relay.parent().map(std::fs::remove_dir);
    }
    self_replace::self_delete().with_context(|| format!("削除できません: {}", exe.display()))?;
    println!("削除しました");
    Ok(())
}
