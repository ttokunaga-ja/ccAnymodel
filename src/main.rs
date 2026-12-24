//! cc-anymodel — run Claude Code on another model provider.
//!
//! Unofficial. Not affiliated with or endorsed by Anthropic.

mod config;
mod launch;
mod relay;
mod setup;
mod update;

use anyhow::{Result, bail};
use config::Config;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
cc-anymodel — Claude Code を別の提供元のモデルで動かす非公式 CLI

使い方:
  cc-anymodel [--config <PATH>] [-zai | -openrouter | -refuseless | -openai] [claude の引数...]
  cc-anymodel init           設定の場所を作り、API キーの置き場所を案内する
  cc-anymodel init -openai   加えて、-openai に必要な中継（LiteLLM）を入れる。uv が必要
  cc-anymodel status         提供元、既定モデル、キーの有無、claude の場所と版を表示する
  cc-anymodel version        cc-anymodel の版と、最新かどうかを表示する（-V は版だけ）
  cc-anymodel update         cc-anymodel だけを最新の版に更新する
  cc-anymodel uninstall      cc-anymodel と中継を削除する（確認あり。設定と会話は残す）
  cc-anymodel help           この説明を表示する
  cc-anymodel -- <引数...>   すべて claude に渡す（例: cc-anymodel -- status）

提供元を省くと、前回と同じ提供元とモデルを使います（-p の実行は前回の内容を変えません）。
--help と --version は claude に渡ります。
handoff はまだ使えません。";

fn main() -> ExitCode {
    // Rust ignores SIGPIPE, which makes `println!` panic when piped into `head`.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    match run(std::env::args_os().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cc-anymodel: エラー: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Only the leading words are ours; the rest is handed to claude untouched.
fn run(mut args: Vec<OsString>) -> Result<()> {
    let mut config = None;
    if args.first().is_some_and(|a| a == "--config") {
        if args.len() < 2 {
            bail!("--config にはファイルを指定してください");
        }
        config = args.drain(..2).nth(1).map(PathBuf::from);
    }
    let load = || Config::load(config.as_deref());
    let first = args.first().and_then(|a| a.to_str()).map(str::to_owned);
    match first.as_deref() {
        Some("init") if args.len() == 2 && args[1] == "-openai" => {
            setup::init(&load()?)?;
            relay::install()
        }
        Some(c @ ("init" | "status" | "version" | "-V" | "update" | "uninstall" | "help")) => {
            if args.len() > 1 {
                bail!(
                    "{c} に引数は指定できません。claude に渡すには cc-anymodel -- {c} ... とします"
                );
            }
            match c {
                "init" => setup::init(&load()?),
                "status" => setup::status(&load()?),
                "help" => {
                    println!("{HELP}");
                    Ok(())
                }
                "update" => update::run(),
                "uninstall" => setup::uninstall(&load()?),
                "version" => {
                    update::version();
                    Ok(())
                }
                _ => {
                    println!("cc-anymodel {}", update::CURRENT);
                    Ok(())
                }
            }
        }
        Some("handoff") => {
            bail!("handoff はまだ使えません")
        }
        Some(flag @ ("-zai" | "-openrouter" | "-refuseless" | "-openai")) => {
            args.remove(0);
            // `update` is ours; behind a provider flag it must not update claude.
            if args.first().is_some_and(|a| a == "update") {
                bail!(
                    "update は提供元の指定と一緒に使えません。Claude Code 本体を更新するには claude update か cc-anymodel -- update を実行してください"
                );
            }
            launch::run(&load()?, Some(&flag[1..]), &args)
        }
        other => {
            if other == Some("--") {
                args.remove(0);
            }
            launch::run(&load()?, None, &args)
        }
    }
}
