//! The relay between Claude Code and other APIs: LiteLLM in an environment of its
//! own, installed on request and run once per launch.

use crate::config::{Provider, create_private_dir, home, write_context};
use crate::os;
use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// The lock is written last, so its presence marks a finished installation.
const LOCK: &str = "requirements.txt";
const FILES: [(&str, &str); 2] = [
    ("relay.py", include_str!("../relay/relay.py")),
    (LOCK, include_str!("../relay/requirements.txt")),
];
const PYTHON: &str = if cfg!(windows) {
    "venv/Scripts/python.exe"
} else {
    "venv/bin/python"
};
/// The first start on a machine also compiles the Python files.
const START_TIMEOUT: Duration = Duration::from_secs(90);

/// All the relay gets from the caller's environment.
const PASSED: [&str; 20] = [
    "HOME",
    "PATH",
    "TMPDIR",
    "LANG",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    // Windows
    "SYSTEMROOT",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
];

pub struct Relay {
    pub base_url: String,
    pub token: String,
}

pub fn dir() -> PathBuf {
    let data = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map_or_else(|| home().join("AppData/Local"), PathBuf::from)
    } else {
        home().join(".local/share")
    };
    data.join("cc-anymodel").join("relay")
}

/// Whether the files are the ones this version was built with.
pub fn is_installed() -> bool {
    let dir = dir();
    dir.join(PYTHON).exists()
        && FILES
            .iter()
            .all(|(name, text)| std::fs::read_to_string(dir.join(name)).is_ok_and(|t| t == *text))
}

pub fn install() -> Result<()> {
    let dir = dir();
    if is_installed() {
        println!("中継              : 導入済み（{}）", dir.display());
        return Ok(());
    }
    println!(
        "中継（LiteLLM）を入れています。約 700 MB 使います: {}",
        dir.display()
    );
    create_private_dir(&dir)?;
    let _ = std::fs::remove_file(dir.join(LOCK));
    let pending = format!("{LOCK}.new");
    for (name, text) in FILES {
        let path = dir.join(if name == LOCK { &pending } else { name });
        std::fs::write(&path, text).map_err(|e| write_context(&path, e))?;
    }
    uv(
        &dir,
        &["venv", "--quiet", "--clear", "--python", "3.13", "venv"],
    )?;
    uv(
        &dir,
        &[
            "pip",
            "sync",
            "--quiet",
            "--require-hashes",
            "--python",
            PYTHON,
            &pending,
        ],
    )?;
    std::fs::rename(dir.join(&pending), dir.join(LOCK))?;
    println!("中継を入れました");
    Ok(())
}

/// Runs inside `dir`, so that no project's uv settings apply.
fn uv(dir: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("uv").args(args).current_dir(dir).status().context(
        "中継（LiteLLM）を入れるには uv が必要です（https://docs.astral.sh/uv/getting-started/installation/）",
    )?;
    if !status.success() {
        bail!(
            "中継を入れられませんでした（uv {} が失敗しました）{BLOCKED}",
            args[0]
        );
    }
    Ok(())
}

const BLOCKED: &str = if cfg!(windows) {
    "。スマート アプリ コントロールがオンの Windows では動かせません。WSL の中で cc-anymodel を使ってください"
} else {
    ""
};

/// Starts a relay that ends together with this process: by its ID on Unix, where
/// it goes on to become `claude`, and with the relay's input on Windows.
pub fn start(p: &Provider, key: &str) -> Result<Relay> {
    if !is_installed() {
        bail!(
            "-{} に必要な中継がないか、この版と合っていません。cc-anymodel init を実行してください",
            p.name
        );
    }
    let dir = dir();
    let token = token()?;
    let log_path = dir.join("relay.log");
    // Emptied first: Windows cannot do that to a file opened for appending.
    let log = os::private_file()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
        .and_then(|_| os::private_file().append(true).open(&log_path))
        .map_err(|e| write_context(&log_path, e))?;
    let mut cmd = Command::new(dir.join(PYTHON));
    cmd.arg("-I")
        .arg(dir.join("relay.py"))
        .env_clear()
        .envs(
            PASSED
                .iter()
                .filter_map(|k| Some((k, std::env::var_os(k)?))),
        )
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(log);
    os::detach_from_terminal(&mut cmd);
    let mut child = cmd
        .spawn()
        .with_context(|| format!("中継を起動できません{BLOCKED}"))?;

    let given = serde_json::json!({
        "routes": [{
            "model": "*",
            "provider": p.litellm,
            "params": p.litellm_params,
            "upstream": p.base_url,
            "key": key,
        }],
        "token": token,
        "parent": cfg!(unix).then(std::process::id),
    });
    // A relay that is already gone is reported below, with its log.
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let _ = writeln!(stdin, "{given}");
    if cfg!(windows) {
        // Left open until this process ends.
        std::mem::forget(stdin);
    }
    let stdout = child.stdout.take().expect("stdout is piped");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send(line.trim().parse::<u16>().ok());
    });
    let Some(port) = rx.recv_timeout(START_TIMEOUT).ok().flatten() else {
        let _ = child.kill();
        let _ = child.wait();
        let log = std::fs::read_to_string(&log_path).unwrap_or_default();
        let lines: Vec<&str> = log.lines().collect();
        bail!(
            "中継が起動しませんでした{BLOCKED}（記録: {}）\n{}",
            log_path.display(),
            lines[lines.len().saturating_sub(5)..].join("\n")
        );
    };
    Ok(Relay {
        base_url: format!("http://127.0.0.1:{port}"),
        token,
    })
}

/// A secret for this launch only.
fn token() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).context("乱数を用意できません")?;
    Ok(bytes
        .iter()
        .fold("sk-".to_owned(), |s, b| format!("{s}{b:02x}")))
}
