//! `update` and `version`: this binary against the latest GitHub release.
//! Claude Code itself is never touched.

use crate::config::write_context;
use crate::os;
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

const REPO: &str = "https://github.com/ttokunaga-ja/ccAnymodel";
const ASSET: &str = if cfg!(target_os = "macos") {
    "cc-anymodel-macos"
} else if cfg!(windows) {
    "cc-anymodel-windows-x64.exe"
} else {
    "cc-anymodel-linux-x64"
};
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

type Version = (u64, u64, u64);

/// `-V` prints the version alone and stays offline.
pub fn version() {
    let standing = match latest() {
        Ok(v) if Some(v) > parse(CURRENT) => format!(
            "新しい版 {} があります。cc-anymodel update で更新できます",
            show(v)
        ),
        Ok(_) => "最新です".to_owned(),
        Err(e) => format!("最新の版を確認できませんでした: {e:#}"),
    };
    println!("cc-anymodel {CURRENT}（{standing}）");
}

pub fn run() -> Result<()> {
    let latest = latest()?;
    if Some(latest) <= parse(CURRENT) {
        println!("最新です（{CURRENT}）");
        return Ok(());
    }
    let new_version = show(latest);
    println!("{CURRENT} → {new_version} に更新します");
    let base = format!("{REPO}/releases/download/v{new_version}");
    let sums = String::from_utf8(get(&format!("{base}/SHA256SUMS"))?)?;
    let bytes = get(&format!("{base}/{ASSET}"))?;
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if checksum(&sums, ASSET) != Some(hash.as_str()) {
        bail!("ダウンロードした {ASSET} のハッシュが一致しません。今の版はそのままです");
    }

    let exe = std::env::current_exe()?.canonicalize()?;
    let new = exe.with_file_name(format!(
        ".cc-anymodel.{}.new{}",
        std::process::id(),
        std::env::consts::EXE_SUFFIX
    ));
    let replaced = install(&new, &bytes, &new_version)
        .and_then(|()| self_replace::self_replace(&new).map_err(|e| write_context(&exe, e)));
    let _ = std::fs::remove_file(&new);
    replaced?;
    println!("更新しました: {}", exe.display());
    Ok(())
}

/// Before anything is replaced, the new binary must run here and be the version
/// the release claims, or every update would install it again.
fn install(new: &Path, bytes: &[u8], version: &str) -> Result<()> {
    std::fs::write(new, bytes).map_err(|e| write_context(new, e))?;
    os::make_executable(new)?;
    let out = Command::new(new)
        .arg("-V")
        .output()
        .context(if cfg!(windows) {
            "新しい版を実行できません。スマート アプリ コントロールに止められた可能性があります。今の版はそのままです"
        } else {
            "新しい版を実行できません。今の版はそのままです"
        })?;
    let shown = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || shown.trim() != format!("cc-anymodel {version}") {
        bail!("新しい版の確認に失敗しました。今の版はそのままです");
    }
    Ok(())
}

/// Read from where the release page redirects to: GitHub's API allows only 60
/// requests an hour from one address without a login.
fn latest() -> Result<Version> {
    let to = curl(&[
        "-o",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
        "-w",
        "%{redirect_url}",
        &format!("{REPO}/releases/latest"),
    ])?;
    String::from_utf8_lossy(&to)
        .rsplit_once("/tag/v")
        .and_then(|(_, v)| parse(v.trim()))
        .context("最新のリリースの版を読み取れません")
}

fn get(url: &str) -> Result<Vec<u8>> {
    curl(&["-L", url])
}

fn curl(args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("curl")
        .args(["-fsS", "--max-time", "120"])
        .args(args)
        .output()
        .context("curl を実行できません")?;
    if !out.status.success() {
        bail!(
            "ダウンロードできませんでした（{}）: {}",
            args[args.len() - 1],
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}

fn parse(version: &str) -> Option<Version> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

fn show((major, minor, patch): Version) -> String {
    format!("{major}.{minor}.{patch}")
}

/// The hash listed for `name` in `sha256sum` output.
fn checksum<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then_some(hash)
    })
}
