//! cc-anymodel — run Claude Code on another model provider.
//!
//! Unofficial. Not affiliated with or endorsed by Anthropic.

mod config;
mod handoff;
mod launch;
mod os;
mod relay;
mod setup;
mod update;

use anyhow::{Context, Result, bail};
use config::{Config, preset, provider_flag};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
cc-anymodel — Claude Code を別の提供元のモデルで動かす非公式 CLI

使い方:
  cc-anymodel [--config <PATH>] [-<提供元>] [claude の引数...]
  cc-anymodel init [-<提供元>...]    設定を作る。最初は OpenAI（GPT）と Gemini。名前を付けるとその提供元を足す
                                     （openai, gemini, zai, openrouter, refuseless）。中継の導入に uv を使う
  cc-anymodel handoff <会話名/ID> [-<提供元>]
                                     本体の Claude Code の会話を写し、別の提供元で続ける（確認あり）
  cc-anymodel status                 提供元、モデル、キーの有無、claude の場所と版を表示する
  cc-anymodel version                cc-anymodel の版と、最新かどうかを表示する（-V は版だけ）
  cc-anymodel update                 cc-anymodel だけを最新の版に更新する
  cc-anymodel uninstall              cc-anymodel と中継を削除する（確認あり。設定と会話は残す）
  cc-anymodel help                   この説明を表示する
  cc-anymodel -- <引数...>           すべて claude に渡す（例: cc-anymodel -- status）

例: cc-anymodel -openai / cc-anymodel -gemini --model gemini-4-neon

提供元を省くと、前回と同じ提供元とモデルを使います（-p の実行は前回の内容を変えません）。
提供元とモデルは ~/.config/cc-anymodel/config.toml で決めます。
--help と --version は claude に渡ります。";

fn main() -> ExitCode {
    // Rust ignores SIGPIPE, which makes `println!` panic when piped into `head`.
    #[cfg(unix)]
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
        Some("init") => {
            let names = args[1..].iter().map(|a| provider_word(a));
            let names: Option<Vec<&str>> = names.collect();
            let names = names.context("init に書けるのは -zai のような提供元の指定だけです")?;
            setup::init(config.as_deref(), &names)
        }
        Some("handoff") => {
            let (flags, words): (Vec<&OsString>, Vec<&OsString>) =
                args[1..].iter().partition(|a| provider_word(a).is_some());
            let query: Vec<_> = words.iter().map(|w| w.to_string_lossy()).collect();
            if query.is_empty() || flags.len() > 1 {
                bail!("使い方: cc-anymodel handoff <会話名/ID> [-<提供元>]");
            }
            let flag = flags.first().and_then(|a| provider_word(a));
            handoff::run(&load()?, &query.join(" "), flag)
        }
        Some(c @ ("status" | "version" | "-V" | "update" | "uninstall" | "help")) => {
            if args.len() > 1 {
                bail!(
                    "{c} に引数は指定できません。claude に渡すには cc-anymodel -- {c} ... とします"
                );
            }
            match c {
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
        Some(word)
            if provider_flag(word).is_some_and(|name| {
                preset(name).is_some()
                    || load().is_ok_and(|c| c.providers.iter().any(|p| p.name == name))
            }) =>
        {
            args.remove(0);
            // `update` is ours; behind a provider flag it must not update claude.
            if args.first().is_some_and(|a| a == "update") {
                bail!(
                    "update は提供元の指定と一緒に使えません。Claude Code 本体を更新するには claude update か cc-anymodel -- update を実行してください"
                );
            }
            launch::run(&load()?, provider_flag(word), &args)
        }
        other => {
            if other == Some("--") {
                args.remove(0);
            }
            launch::run(&load()?, None, &args)
        }
    }
}

/// The provider named by an argument such as `-zai`.
fn provider_word(arg: &OsString) -> Option<&str> {
    provider_flag(arg.to_str()?)
}
