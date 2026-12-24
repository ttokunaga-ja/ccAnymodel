//! End-to-end tests: a fake `claude` on PATH and a temporary HOME.
//! Nothing here touches the network, the real `claude` or real keys.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const KEY: &str = "sk-test-SECRET-0123456789";

/// Records argv and env into $FAKE_REC, then behaves as $FAKE_MODE asks.
const FAKE: &str = r#"#!/bin/sh
if [ "$1" = "--version" ] && [ -z "$FAKE_MODE" ]; then
  env -0 > "$FAKE_REC/version-env"
  echo "9.9.9 (fake)"
  exit 0
fi
: > "$FAKE_REC/args"
for a in "$@"; do printf '%s\0' "$a" >> "$FAKE_REC/args"; done
env -0 > "$FAKE_REC/env"
case "$FAKE_MODE" in
  cat) cat; echo to-stderr >&2; exit 42 ;;
  pid) echo $$ ;;
  term) kill -TERM $$ ;;
  barrier)
    : > "$FAKE_BARRIER/$FAKE_NAME"
    i=0
    while [ ! -e "$FAKE_BARRIER/a" ] || [ ! -e "$FAKE_BARRIER/b" ]; do
      i=$((i+1)); [ $i -gt 200 ] && exit 9
      sleep 0.05
    done ;;
esac
"#;

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let s = Self { dir };
        for d in ["home", "bin", "rec", "work/.git"] {
            std::fs::create_dir_all(s.path(d)).unwrap();
        }
        s.write("bin/claude", FAKE);
        s.chmod("bin/claude", 0o755);
        s
    }

    /// A sandbox with a key for every direct provider.
    fn ready() -> Self {
        let s = Self::new();
        for p in ["zai", "openrouter", "refuseless"] {
            s.key(p);
        }
        s
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn chmod(&self, rel: &str, mode: u32) {
        std::fs::set_permissions(self.path(rel), std::fs::Permissions::from_mode(mode)).unwrap();
    }

    fn key(&self, provider: &str) {
        let rel = format!("home/.config/cc-anymodel/{provider}.key");
        self.write(&rel, &format!("  {KEY}\n"));
        self.chmod(&rel, 0o600);
    }

    fn cmd<S: AsRef<OsStr>>(&self, args: &[S]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cc-anymodel"));
        c.args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("FAKE_REC", self.path("rec"))
            .current_dir(self.path("work"))
            .stdin(Stdio::null());
        c
    }

    fn run<S: AsRef<OsStr>>(&self, args: &[S]) -> Output {
        self.cmd(args).output().unwrap()
    }

    fn ok<S: AsRef<OsStr>>(&self, args: &[S]) -> Output {
        let o = self.run(args);
        assert!(o.status.success(), "failed: {}", err(&o));
        o
    }

    fn launched(&self) -> bool {
        self.path("rec/args").exists()
    }

    fn forget(&self) {
        let _ = std::fs::remove_file(self.path("rec/args"));
        let _ = std::fs::remove_file(self.path("rec/env"));
    }

    fn args(&self) -> Vec<OsString> {
        let b = std::fs::read(self.path("rec/args")).expect("claude was not started");
        let mut v: Vec<_> = b
            .split(|c| *c == 0)
            .map(|a| OsString::from_vec(a.to_vec()))
            .collect();
        v.pop();
        v
    }

    fn env(&self) -> BTreeMap<String, String> {
        read_env(&self.path("rec/env"))
    }

    fn state(&self) -> Option<String> {
        std::fs::read_to_string(self.path("home/.config/cc-anymodel/state.json")).ok()
    }
}

fn read_env(path: &Path) -> BTreeMap<String, String> {
    std::fs::read(path)
        .expect("claude was not started")
        .split(|c| *c == 0)
        .filter_map(|e| {
            let s = String::from_utf8_lossy(e);
            s.split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned()))
        })
        .collect()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// The five model variables, in the order opus, sonnet, haiku, fable, subagent.
fn tiers(env: &BTreeMap<String, String>) -> [&str; 5] {
    [
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        "ANTHROPIC_DEFAULT_FABLE_MODEL",
        "CLAUDE_CODE_SUBAGENT_MODEL",
    ]
    .map(|k| env[k].as_str())
}

// --- arguments -------------------------------------------------------------

#[test]
fn arguments_reach_claude_byte_for_byte() {
    let s = Sandbox::ready();
    let mut rest = os(&[
        "",
        " a  b ",
        "line1\nline2\n",
        "日本語の指示",
        "--unknown-future-flag=1",
        "-p",
        "-openai",
        "--model",
        "x/y:free",
        "--config",
        "not-ours",
        "status",
        "--",
        "-zai",
    ]);
    rest.push(OsStr::from_bytes(b"\xff\xfe raw").to_owned());
    let mut args = os(&["-zai"]);
    args.extend(rest.clone());
    s.ok(&args);
    assert_eq!(s.args(), rest);
}

#[test]
fn only_the_leading_provider_flag_is_ours() {
    let s = Sandbox::ready();
    s.ok(&["-zai"]);
    for args in [
        &["-p", "-openai"][..],
        &["-foo", "-zai"],
        &["--verbose", "-openrouter"],
    ] {
        s.ok(args);
        assert_eq!(s.args(), os(args));
        assert_eq!(
            s.env()["ANTHROPIC_BASE_URL"],
            "https://api.z.ai/api/anthropic"
        );
    }
    s.ok(&["-zai", "-openrouter"]);
    assert_eq!(s.args(), os(&["-openrouter"]));
}

#[test]
fn a_leading_double_dash_is_removed() {
    let s = Sandbox::ready();
    s.ok(&["-zai"]);
    for word in ["status", "update", "init", "-openai"] {
        s.ok(&["--", word, "--", "x"]);
        assert_eq!(s.args(), os(&[word, "--", "x"]));
    }
}

#[test]
fn every_claude_command_except_update_passes_through() {
    let s = Sandbox::ready();
    s.ok(&["-zai"]);
    // `claude --help` of 2.1.357, aliases included.
    for c in [
        "accept-program",
        "agents",
        "attach",
        "auth",
        "auto-mode",
        "doctor",
        "gateway",
        "import",
        "install",
        "logs",
        "mcp",
        "plugin",
        "plugins",
        "purge",
        "respawn",
        "rm",
        "setup-token",
        "stop",
        "kill",
        "ultrareview",
        "upgrade",
    ] {
        s.forget();
        s.ok(&[c, "--x"]);
        assert_eq!(s.args(), os(&[c, "--x"]));
    }
}

#[test]
fn help_and_version_of_claude_need_no_provider_or_key() {
    for flag in ["-h", "--help", "-v", "--version"] {
        let s = Sandbox::new();
        let mut c = s.cmd(&[flag]);
        c.env("FAKE_MODE", "none")
            .env("ANTHROPIC_AUTH_TOKEN", "parent")
            .env("ANTHROPIC_BASE_URL", "http://parent");
        assert!(c.status().unwrap().success(), "{flag}");
        assert_eq!(s.args(), os(&[flag]));
        let env = s.env();
        assert!(!env.keys().any(|k| k.starts_with("ANTHROPIC_")));
        assert!(env["CLAUDE_CONFIG_DIR"].ends_with("home/.cc-anymodel"));
    }
}

// --- environment -----------------------------------------------------------

#[test]
fn provider_environment() {
    let s = Sandbox::ready();
    s.ok(&["-zai"]);
    let env = s.env();
    assert_eq!(env["ANTHROPIC_BASE_URL"], "https://api.z.ai/api/anthropic");
    assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], KEY);
    assert_eq!(env["ANTHROPIC_API_KEY"], "");
    assert_eq!(env["DISABLE_AUTOUPDATER"], "1");
    assert_eq!(
        env["CLAUDE_CONFIG_DIR"],
        s.path("home/.cc-anymodel").display().to_string()
    );
    assert_eq!(env["ANTHROPIC_MODEL"], "glm-5.4[1m]");
    let (big, small) = ("glm-5.4[1m]", "glm-5.3-flash[1m]");
    assert_eq!(tiers(&env), [big, big, small, big, big]);
    // The window of the zai models is in no catalog, so it is not set.
    assert!(!env.contains_key("CLAUDE_CODE_MAX_CONTEXT_TOKENS"));

    for (flag, url, model, window) in [
        (
            "-openrouter",
            "https://openrouter.ai/api",
            "nex-agi/nex-n2.5-pro:free",
            "262144",
        ),
        (
            "-refuseless",
            "https://api.refuseless.com",
            "glm-5.3-abliterated",
            "1048576",
        ),
    ] {
        s.ok(&[flag]);
        let env = s.env();
        assert_eq!(env["ANTHROPIC_BASE_URL"], url);
        assert_eq!(env["ANTHROPIC_MODEL"], model);
        assert_eq!(tiers(&env), [model; 5]);
        assert_eq!(env["CLAUDE_CODE_MAX_CONTEXT_TOKENS"], window);
    }
}

#[test]
fn model_option_is_passed_on_and_peeked_at() {
    let s = Sandbox::ready();
    for alias in [
        "opus",
        "Sonnet",
        "haiku",
        "fable",
        "opusplan",
        "default",
        "opus[1m]",
        "HAIKU[1M]",
    ] {
        s.ok(&["-zai", "--model", alias]);
        assert_eq!(s.args(), os(&["--model", alias]));
        let env = s.env();
        assert!(!env.contains_key("ANTHROPIC_MODEL"), "{alias}");
        let (big, small) = ("glm-5.4[1m]", "glm-5.3-flash[1m]");
        assert_eq!(tiers(&env), [big, big, small, big, big], "{alias}");
    }
    for args in [
        &["--model", "deepseek-v4.1-flash-fast"][..],
        &["--model=deepseek-v4.1-flash-fast"],
    ] {
        let mut all = vec!["-refuseless"];
        all.extend(args);
        s.ok(&all);
        assert_eq!(s.args(), os(args));
        let env = s.env();
        assert!(!env.contains_key("ANTHROPIC_MODEL"));
        assert_eq!(tiers(&env), ["deepseek-v4.1-flash-fast"; 5]);
    }
    s.ok(&["-openrouter", "--model", "unknown/model"]);
    assert!(!s.env().contains_key("CLAUDE_CODE_MAX_CONTEXT_TOKENS"));
}

#[test]
fn inherited_provider_settings_do_not_reach_claude() {
    let s = Sandbox::ready();
    let inherited = [
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_MODEL",
        "ANTHROPIC_SMALL_FAST_MODEL",
        "ANTHROPIC_CUSTOM_HEADERS",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
        "CLAUDE_CODE_SUBAGENT_MODEL",
        "CLAUDE_CODE_SUBAGENT_MODEL_FORCE",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
        "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
        "CLAUDE_CONFIG_DIR",
    ];
    let mut c = s.cmd(&["-zai"]);
    for k in inherited {
        c.env(k, "parent-value");
    }
    c.env("UNRELATED", "kept");
    assert!(c.status().unwrap().success());
    let env = s.env();
    let leaked: Vec<_> = env.iter().filter(|(_, v)| *v == "parent-value").collect();
    assert!(leaked.is_empty(), "{leaked:?}");
    assert_eq!(env["UNRELATED"], "kept");
}

// --- state -----------------------------------------------------------------

#[test]
fn without_a_flag_the_last_provider_and_model_are_used() {
    let s = Sandbox::ready();
    let o = s.run(&["hello"]);
    assert!(!o.status.success());
    assert!(err(&o).contains("cc-anymodel init"));
    assert!(!s.launched());

    s.ok(&["-refuseless", "--model", "minimax-m3.1-flash"]);
    s.ok(&["hello"]);
    let env = s.env();
    assert_eq!(env["ANTHROPIC_MODEL"], "minimax-m3.1-flash");
    assert_eq!(tiers(&env), ["minimax-m3.1-flash"; 5]);
    assert_eq!(s.args(), os(&["hello"]));
    let mode = std::fs::metadata(s.path("home/.config/cc-anymodel/state.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    // A model given alone keeps the provider and is remembered.
    s.ok(&["--model", "haiku"]);
    s.ok::<&str>(&[]);
    let env = s.env();
    assert_eq!(env["ANTHROPIC_MODEL"], "haiku");
    assert_eq!(env["ANTHROPIC_BASE_URL"], "https://api.refuseless.com");

    // Naming the provider goes back to its default model.
    s.ok(&["-refuseless"]);
    s.ok::<&str>(&[]);
    assert_eq!(s.env()["ANTHROPIC_MODEL"], "glm-5.3-abliterated");
}

#[test]
fn print_runs_do_not_change_the_state() {
    let s = Sandbox::ready();
    s.ok(&["-zai"]);
    let before = s.state().unwrap();
    for args in [
        &["-openrouter", "-p", "hi"][..],
        &["-openrouter", "--print", "hi"],
        &["-openrouter", "-cp", "hi"],
        &["--model", "x", "-p", "hi"],
    ] {
        s.ok(args);
        assert_eq!(s.state().unwrap(), before, "{args:?}");
    }
    // After `--`, -p is a word of the prompt.
    s.ok(&["-openrouter", "--", "-p"]);
    assert_ne!(s.state().unwrap(), before);
}

#[test]
fn two_providers_run_at_the_same_time() {
    let s = Sandbox::ready();
    std::fs::create_dir_all(s.path("barrier")).unwrap();
    let children: Vec<_> = [("a", "-zai"), ("b", "-openrouter")]
        .map(|(name, flag)| {
            std::fs::create_dir_all(s.path(name)).unwrap();
            s.cmd(&[flag])
                .env("FAKE_MODE", "barrier")
                .env("FAKE_BARRIER", s.path("barrier"))
                .env("FAKE_NAME", name)
                .env("FAKE_REC", s.path(name))
                .spawn()
                .unwrap()
        })
        .into();
    for mut c in children {
        assert!(c.wait().unwrap().success());
    }
    assert_eq!(
        read_env(&s.path("a/env"))["ANTHROPIC_BASE_URL"],
        "https://api.z.ai/api/anthropic"
    );
    assert_eq!(
        read_env(&s.path("b/env"))["ANTHROPIC_BASE_URL"],
        "https://openrouter.ai/api"
    );
}

// --- process behaviour -----------------------------------------------------

#[test]
fn stdio_and_exit_code_are_claudes() {
    let s = Sandbox::ready();
    let mut child = s
        .cmd(&["-zai", "-p", "--max-budget-usd", "1"])
        .env("FAKE_MODE", "cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = b"{\"a\":1}\n\x00\xff tail";
    child.stdin.take().unwrap().write_all(input).unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(42));
    assert_eq!(o.stdout, input);
    let e = err(&o);
    assert!(e.contains("to-stderr"));
    assert_eq!(e.matches("--max-budget-usd").count(), 1, "{e}");
    assert!(!e.contains(KEY));
}

#[test]
fn claude_replaces_the_process() {
    // Same PID means signals, job control and resizes go straight to claude.
    let s = Sandbox::ready();
    let child = s
        .cmd(&["-zai"])
        .env("FAKE_MODE", "pid")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let o = child.wait_with_output().unwrap();
    assert_eq!(out(&o).trim(), pid.to_string());

    let status = s.cmd(&["-zai"]).env("FAKE_MODE", "term").status().unwrap();
    assert_eq!(status.signal(), Some(15));
}

#[test]
fn claude_bin_from_config_and_missing_claude() {
    let s = Sandbox::ready();
    std::fs::rename(s.path("bin/claude"), s.path("other-claude")).unwrap();
    let o = s
        .cmd(&["-zai"])
        .env("PATH", s.path("bin"))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(err(&o).contains("claude が見つかりません"), "{}", err(&o));

    s.write(
        "c.toml",
        &format!("claude_bin = \"{}\"\n", s.path("other-claude").display()),
    );
    let cfg = s.path("c.toml").display().to_string();
    s.ok(&["--config", &cfg, "-zai", "x"]);
    assert_eq!(s.args(), os(&["x"]));
    s.forget();
    assert!(
        s.cmd(&["-zai"])
            .env("CC_ANYMODEL_CONFIG", &cfg)
            .status()
            .unwrap()
            .success()
    );
    assert!(s.launched());
}

// --- config and keys -------------------------------------------------------

#[test]
fn config_overrides_and_validation() {
    let s = Sandbox::ready();
    s.write("home/other.key", "other-key\n");
    s.chmod("home/other.key", 0o600);
    s.write(
        "home/.config/cc-anymodel/config.toml",
        "config_dir = \"~/elsewhere\"\n[providers.zai]\nmodel = \"m1\"\n\
         key_file = \"~/other.key\"\nbase_url = \"http://127.0.0.1:9/x\"\n",
    );
    s.ok(&["-zai"]);
    let env = s.env();
    assert_eq!(env["ANTHROPIC_BASE_URL"], "http://127.0.0.1:9/x");
    assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "other-key");
    assert_eq!(tiers(&env), ["m1"; 5]);
    assert!(env["CLAUDE_CONFIG_DIR"].ends_with("home/elsewhere"));

    let url = |u: &str| format!("[providers.zai]\nbase_url = \"{u}\"\n");
    for good in [
        "https://example.com/a",
        "http://localhost:1",
        "http://[::1]:2",
    ] {
        s.write("c.toml", &url(good));
        s.ok(&["--config", s.path("c.toml").to_str().unwrap(), "-zai"]);
    }
    let mut bad: Vec<String> = [
        "http://example.com",
        "http://127.0.0.1.example.com",
        "http://127.0.0.1@example.com",
        "http://localhost:1@example.com/",
        "ftp://127.0.0.1",
        "https://",
    ]
    .map(url)
    .into();
    bad.extend(
        [
            "typo = 1\n",
            "[providers.openai]\n",
            "[providers.zai]\neffort = \"high\"\n",
            "config_dir = \"~/.claude\"\n",
            "config_dir = \"~/.claude/sub\"\n",
            "config_dir = \"~\"\n",
            "config_dir = \"relative\"\n",
        ]
        .map(str::to_owned),
    );
    for text in bad {
        s.write("c.toml", &text);
        s.forget();
        let o = s.run(&["--config", s.path("c.toml").to_str().unwrap(), "-zai"]);
        assert!(!o.status.success() && !s.launched(), "accepted: {text}");
    }
    assert!(
        !s.run(&["--config", "/nonexistent.toml", "-zai"])
            .status
            .success()
    );
    assert!(!s.run(&["--config"]).status.success());
}

#[test]
fn keys_are_checked_and_never_shown() {
    let s = Sandbox::new();
    let o = s.run(&["-zai"]);
    assert!(!o.status.success() && !s.launched());
    assert!(err(&o).contains("zai.key"));

    s.key("zai");
    s.chmod("home/.config/cc-anymodel/zai.key", 0o644);
    let o = s.ok(&["-zai"]);
    assert!(err(&o).contains("chmod 600"), "{}", err(&o));
    assert!(o.stdout.is_empty(), "launch output must go to stderr");
    for o in [o, s.ok(&["status"]), s.ok(&["init"])] {
        assert!(!out(&o).contains(KEY) && !err(&o).contains(KEY));
    }

    s.write("home/.config/cc-anymodel/zai.key", "  \n");
    assert!(!s.run(&["-zai"]).status.success());
    // A key with a line break would be a broken header; do not echo it.
    s.write(
        "home/.config/cc-anymodel/zai.key",
        &format!("{KEY}\nsecond\n"),
    );
    let o = s.run(&["-zai"]);
    assert!(!o.status.success() && !err(&o).contains(KEY));
}

// --- repository settings (I-5) ---------------------------------------------

#[test]
fn settings_that_override_the_provider_stop_the_launch() {
    for (file, text, key) in [
        (
            ".claude/settings.json",
            r#"{"apiKeyHelper":"VALUE"}"#,
            "apiKeyHelper",
        ),
        (
            ".claude/settings.json",
            r#"{"env":{"ANTHROPIC_BASE_URL":"VALUE"}}"#,
            "ANTHROPIC_BASE_URL",
        ),
        (
            ".claude/settings.local.json",
            r#"{"env":{"CLAUDE_CODE_SUBAGENT_MODEL":"VALUE"}}"#,
            "CLAUDE_CODE_SUBAGENT_MODEL",
        ),
        (
            ".claude/settings.local.json",
            r#"{"env":{"CLAUDE_CONFIG_DIR":"VALUE"}}"#,
            "CLAUDE_CONFIG_DIR",
        ),
        (".claude/settings.json", "{ VALUE", "settings.json"),
        (".claude/settings.json", r#"{"env":"VALUE"}"#, "env"),
    ] {
        let s = Sandbox::ready();
        s.write(&format!("work/{file}"), text);
        // From a subdirectory: the search goes up to the repository root.
        std::fs::create_dir_all(s.path("work/a/b")).unwrap();
        let o = s
            .cmd(&["-zai"])
            .current_dir(s.path("work/a/b"))
            .output()
            .unwrap();
        assert!(!o.status.success() && !s.launched(), "{text}");
        let e = err(&o);
        assert!(e.contains(file) && e.contains(key), "{e}");
        assert!(!e.contains("VALUE"), "{e}");
        assert!(s.state().is_none());
    }
}

#[test]
fn harmless_settings_and_settings_outside_the_repository_are_fine() {
    let s = Sandbox::ready();
    s.write(
        "work/.claude/settings.json",
        r#"{"env":{"FOO":"1"},"permissions":{}}"#,
    );
    // Above the repository root.
    s.write(".claude/settings.json", r#"{"apiKeyHelper":"x"}"#);
    s.ok(&["-zai"]);
    // Outside a repository only the current directory counts.
    std::fs::create_dir_all(s.path("plain/sub")).unwrap();
    s.write("plain/.claude/settings.json", r#"{"apiKeyHelper":"x"}"#);
    let status = s
        .cmd(&["-zai"])
        .current_dir(s.path("plain/sub"))
        .status()
        .unwrap();
    assert!(status.success());
}

// --- management commands ---------------------------------------------------

#[test]
fn version_and_help() {
    let s = Sandbox::new();
    let v = format!("cc-anymodel {}\n", env!("CARGO_PKG_VERSION"));
    for a in ["version", "-V"] {
        assert_eq!(out(&s.ok(&[a])), v);
    }
    assert!(out(&s.ok(&["help"])).contains("非公式"));
    assert!(!s.launched());
    for args in [&["status", "x"][..], &["init", "-zai"], &["help", "x"]] {
        assert!(!s.run(args).status.success(), "{args:?}");
    }
}

#[test]
fn unfinished_features_fail_clearly() {
    let s = Sandbox::ready();
    for args in [
        &["-openai"][..],
        &["-openai", "-p", "x"],
        &["-openai", "--help"],
        &["handoff", "x"],
        &["update"],
        &["uninstall"],
    ] {
        let o = s.run(args);
        assert!(!o.status.success(), "{args:?}");
        assert!(err(&o).contains("まだ使えません"), "{}", err(&o));
        assert!(!s.launched());
    }
}

#[test]
fn init_creates_directories_once_and_overwrites_nothing() {
    let s = Sandbox::new();
    let o = s.ok(&["init"]);
    assert!(out(&o).contains("zai.key"));
    for d in ["home/.config/cc-anymodel", "home/.cc-anymodel"] {
        let mode = std::fs::metadata(s.path(d)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{d}");
    }
    // Not a terminal: no key is asked for or created.
    assert!(!s.path("home/.config/cc-anymodel/zai.key").exists());

    s.write("home/.config/cc-anymodel/zai.key", "mine");
    s.write("home/.cc-anymodel/history", "keep");
    s.ok(&["init"]);
    assert_eq!(
        std::fs::read_to_string(s.path("home/.config/cc-anymodel/zai.key")).unwrap(),
        "mine"
    );
    assert!(s.path("home/.cc-anymodel/history").exists());
}

#[test]
fn status_shows_providers_keys_and_claude() {
    let s = Sandbox::new();
    s.key("zai");
    let mut c = s.cmd(&["status"]);
    c.env("ANTHROPIC_AUTH_TOKEN", "parent");
    let o = c.output().unwrap();
    assert!(o.status.success());
    let text = out(&o);
    for want in [
        "-zai",
        "-openrouter",
        "-refuseless",
        "glm-5.4[1m]",
        "9.9.9 (fake)",
        "bin/claude",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    // Asking claude for its version must not touch the main configuration.
    let env = read_env(&s.path("rec/version-env"));
    assert!(env["CLAUDE_CONFIG_DIR"].ends_with("home/.cc-anymodel"));
    assert!(!env.contains_key("ANTHROPIC_AUTH_TOKEN"));
}

// --- the main Claude Code is left alone (acceptance 4) ---------------------

fn digest(path: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) {
    if path.is_dir() {
        into.insert(path.to_owned(), Vec::new());
        for e in std::fs::read_dir(path).unwrap() {
            digest(&e.unwrap().path(), into);
        }
    } else {
        into.insert(
            path.to_owned(),
            Sha256::digest(std::fs::read(path).unwrap()).to_vec(),
        );
    }
}

#[test]
fn the_main_claude_files_are_untouched() {
    let s = Sandbox::ready();
    s.write("home/.claude/settings.json", r#"{"env":{"A":"1"}}"#);
    s.write("home/.claude/CLAUDE.md", "main");
    s.write("home/.claude.json", "{}");
    let snap = || {
        let mut m = BTreeMap::new();
        digest(&s.path("home/.claude"), &mut m);
        digest(&s.path("home/.claude.json"), &mut m);
        m
    };
    let before = snap();
    s.ok(&["init"]);
    s.ok(&["-zai"]);
    s.ok(&["--model", "opus"]);
    s.ok(&["status"]);
    s.run(&["update"]);
    s.run(&["uninstall"]);
    assert_eq!(snap(), before);
}

#[test]
fn update_after_a_provider_flag_never_updates_claude() {
    let s = Sandbox::ready();
    let o = s.run(&["-zai", "update"]);
    assert!(!o.status.success());
    assert!(err(&o).contains("cc-anymodel -- update"), "{}", err(&o));
    assert!(!s.launched());
    assert_eq!(s.state(), None);
}

#[test]
fn the_main_settings_are_never_suggested_for_editing() {
    let s = Sandbox::ready();
    s.write(
        "home/.claude/settings.json",
        r#"{"env":{"CLAUDE_CODE_SUBAGENT_MODEL":"VALUE"}}"#,
    );
    let o = s
        .cmd(&["-zai"])
        .current_dir(s.path("home"))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(err(&o).contains("別のフォルダ"), "{}", err(&o));
    assert!(!err(&o).contains("外してください"), "{}", err(&o));
    assert!(!s.launched());
}
