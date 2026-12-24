//! `init`, `status` and `uninstall`.

use crate::config::{
    Config, State, create_private_dir, create_private_file, is_valid_key, own_dir, write_context,
};
use crate::launch::isolated;
use crate::relay;
use anyhow::{Context, Result};
use std::io::{IsTerminal, Write};

/// Safe to repeat: creates what is missing and overwrites nothing.
pub fn init(cfg: &Config) -> Result<()> {
    create_private_dir(&own_dir())?;
    create_private_dir(&cfg.config_dir)?;
    println!("設定の場所          : {}", own_dir().display());
    println!("Claude Code の設定先: {}", cfg.config_dir.display());
    println!("API キーは、使う提供元のファイルに 1 行で置きます（chmod 600）:");
    for p in &cfg.providers {
        println!("  -{:<11} {}", p.name, p.key_file.display());
    }
    if std::io::stdin().is_terminal() {
        for p in cfg.providers.iter().filter(|p| !p.key_file.exists()) {
            let prompt = format!("{} の API キー（表示しません。空なら飛ばします）: ", p.name);
            let input = rpassword::prompt_password(prompt)?;
            let key = input.trim();
            if key.is_empty() {
                continue;
            }
            if !is_valid_key(key) {
                println!("空白を含むため保存しませんでした");
                continue;
            }
            if let Some(dir) = p.key_file.parent() {
                create_private_dir(dir)?;
            }
            create_private_file(&p.key_file, &format!("{key}\n"))
                .map_err(|e| write_context(&p.key_file, e))?;
            println!("保存しました: {}", p.key_file.display());
        }
    }
    if let Err(e) = cfg.find_claude() {
        println!("{e:#}");
    }
    println!("起動の例: cc-anymodel -zai");
    Ok(())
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
    println!("提供元（既定のモデル）:");
    for p in &cfg.providers {
        let mut models = p.model.clone();
        if p.small_model != p.model {
            models = format!("{models}（haiku: {}）", p.small_model);
        }
        let key = if p.key_file.is_file() { "✓" } else { "✗" };
        println!("  -{:<11} キー {key}  {models}", p.name);
    }
    println!(
        "中継        : {}",
        if relay::is_installed() {
            "あり"
        } else {
            "なし（-openai を使うには cc-anymodel init -openai）"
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
    std::fs::remove_file(&exe).with_context(|| format!("削除できません: {}", exe.display()))?;
    println!("削除しました");
    Ok(())
}
