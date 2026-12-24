//! End-to-end tests: a fake `claude` (examples/fake.rs) on PATH and a temporary HOME.
//! Nothing here touches the network, the real `claude` or real keys.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const KEY: &str = "sk-test-SECRET-0123456789";

/// A program's file name.
fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let s = Self { dir };
        for d in ["home", "bin", "rec"] {
            std::fs::create_dir_all(s.path(d)).unwrap();
        }
        s.write("work/.git/HEAD", "ref: refs/heads/main\n");
        s.fake("claude");
        s
    }

    /// A sandbox set up for every direct provider, with keys.
    fn ready() -> Self {
        let s = Self::new();
        s.ok(&["init", "-zai", "-openrouter", "-refuseless"]);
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

    /// Puts examples/fake.rs into bin/ under this name.
    fn fake(&self, name: &str) {
        let fake = Path::new(env!("CARGO_BIN_EXE_cc-anymodel"))
            .with_file_name("examples")
            .join(exe("fake"));
        let to = self.path("bin").join(exe(name));
        #[cfg(unix)]
        std::os::unix::fs::symlink(fake, to).unwrap();
        #[cfg(windows)]
        std::fs::copy(fake, to).unwrap();
    }

    #[cfg(windows)]
    fn executable(&self, rel: &str, content: &[u8]) {
        std::fs::create_dir_all(self.path(rel).parent().unwrap()).unwrap();
        std::fs::write(self.path(rel), content).unwrap();
    }

    /// Written by a child process: if a test thread held the file open for
    /// writing while another one forks, Linux would refuse to run it (ETXTBSY).
    #[cfg(unix)]
    fn executable(&self, rel: &str, content: &[u8]) {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let mut child = Command::new("/bin/sh")
            .args(["-c", r#"cat > "$0" && chmod 755 "$0""#])
            .arg(p)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(content).unwrap();
        assert!(child.wait().unwrap().success());
    }

    /// Windows has no such permissions.
    fn chmod(&self, rel: &str, mode: u32) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(self.path(rel), mode).unwrap();
        }
        let _ = (rel, mode);
    }

    fn assert_mode(&self, rel: &str, mode: u32) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let is = std::fs::metadata(self.path(rel)).unwrap().permissions();
            assert_eq!(is.mode() & 0o777, mode, "{rel}");
        }
        let _ = (rel, mode);
    }

    fn key(&self, provider: &str) {
        let rel = format!("home/.config/cc-anymodel/{provider}.key");
        self.write(&rel, &format!("  {KEY}\n"));
        self.chmod(&rel, 0o600);
    }

    fn cmd<S: AsRef<OsStr>>(&self, args: &[S]) -> Command {
        let mut c = self.command(env!("CARGO_BIN_EXE_cc-anymodel"));
        c.args(args)
            .current_dir(self.path("work"))
            .stdin(Stdio::null());
        c
    }

    /// Any program, in the sandbox's environment alone.
    fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut c = Command::new(program);
        c.env_clear()
            .env("HOME", self.path("home"))
            .env("FAKE_REC", self.path("rec"))
            .env("FAKE_RELEASE", self.path("release"));
        let mut path = vec![self.path("bin")];
        if cfg!(windows) {
            let system = std::env::var_os("SystemRoot").unwrap();
            path.push(Path::new(&system).join("System32"));
            c.env("USERPROFILE", self.path("home"))
                .env("LOCALAPPDATA", self.path("home/AppData/Local"))
                .env("TEMP", self.path("rec"))
                .env("TMP", self.path("rec"))
                .env("SystemRoot", system);
        } else {
            path.extend(["/usr/bin", "/bin"].map(PathBuf::from));
        }
        c.env("PATH", std::env::join_paths(path).unwrap());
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
        for file in ["args", "env", "pid"] {
            let _ = std::fs::remove_file(self.path("rec").join(file));
        }
    }

    fn recorded(&self, file: &str) -> String {
        std::fs::read_to_string(self.path("rec").join(file)).unwrap()
    }

    fn args(&self) -> Vec<OsString> {
        let b = std::fs::read(self.path("rec/args")).expect("claude was not started");
        let mut v: Vec<_> = b
            .split(|c| *c == 0)
            // Recorded by `as_encoded_bytes`, and split at NULs only.
            .map(|a| unsafe { OsString::from_encoded_bytes_unchecked(a.to_vec()) })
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
    #[cfg(unix)]
    rest.push(std::os::unix::ffi::OsStringExt::from_vec(
        b"\xff\xfe raw".to_vec(),
    ));
    #[cfg(windows)]
    rest.push(std::os::windows::ffi::OsStringExt::from_wide(&[
        0xd800, 0x20, 0x5c, 0x22, 0x5c,
    ]));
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
        assert!(Path::new(&env["CLAUDE_CONFIG_DIR"]).ends_with("home/.cc-anymodel"));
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
        Path::new(&env["CLAUDE_CONFIG_DIR"]),
        s.path("home/.cc-anymodel")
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
    s.assert_mode("home/.config/cc-anymodel/state.json", 0o600);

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
#[cfg(unix)]
fn claude_replaces_the_process() {
    // Same PID means signals, job control and resizes go straight to claude.
    let s = Sandbox::ready();
    let child = s.cmd(&["-zai"]).spawn().unwrap();
    let pid = child.id();
    assert!(child.wait_with_output().unwrap().status.success());
    assert_eq!(s.recorded("pid"), pid.to_string());
}

/// Kills cc-anymodel while claude runs, and returns the IDs of both.
fn kill_while_running(s: &Sandbox, flag: &str) -> [String; 2] {
    s.forget();
    let mut child = s
        .cmd(&[flag, "-p", "x"])
        .env("FAKE_MODE", "wait")
        .spawn()
        .unwrap();
    // The last file claude writes.
    assert!(soon(|| s.path("rec/pid").exists()));
    std::thread::sleep(std::time::Duration::from_millis(200));
    let pids = [child.id().to_string(), s.recorded("pid")];
    assert!(alive(&pids[1]));
    child.kill().unwrap();
    child.wait().unwrap();
    pids
}

#[test]
fn killing_it_kills_claude() {
    let s = Sandbox::ready();
    for pid in kill_while_running(&s, "-zai") {
        assert!(soon(|| !alive(&pid)));
    }
}

#[test]
fn claude_bin_from_config_and_missing_claude() {
    let s = Sandbox::ready();
    let zai = include_str!("../presets/zai.toml");
    let other = s.path(&exe("other-claude"));
    std::fs::rename(s.path("bin").join(exe("claude")), &other).unwrap();
    let o = s
        .cmd(&["-zai"])
        .env("PATH", s.path("bin"))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(err(&o).contains("が見つかりません"), "{}", err(&o));

    s.write(
        "c.toml",
        &format!("claude_bin = '{}'\n{zai}", other.display()),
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
        "config_dir = \"~/elsewhere\"\n[providers.zai]\nmodels = [{ name = \"m1\" }]\n\
         key_file = \"~/other.key\"\nbase_url = \"http://127.0.0.1:9/x\"\n",
    );
    s.ok(&["-zai"]);
    let env = s.env();
    assert_eq!(env["ANTHROPIC_BASE_URL"], "http://127.0.0.1:9/x");
    assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "other-key");
    assert_eq!(tiers(&env), ["m1"; 5]);
    assert!(Path::new(&env["CLAUDE_CONFIG_DIR"]).ends_with("home/elsewhere"));

    let url =
        |u: &str| format!("[providers.zai]\nmodels = [{{ name = \"m\" }}]\nbase_url = \"{u}\"\n");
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
            "[providers.zai]\nmodels = [{ name = \"m\" }]\n",
            "[providers.zai]\nmodels = []\nbase_url = \"https://a\"\n",
            "[providers.zai]\nmodels = [{ name = \"m\" }]\nbase_url = \"https://a\"\ntypo = 1\n",
            "[providers.p]\nmodels = [{ name = \"m\" }]\nbase_url = \"https://a\"\n",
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
    s.ok(&["init", "-zai"]);
    let o = s.run(&["-zai"]);
    assert!(!o.status.success() && !s.launched());
    assert!(err(&o).contains("zai.key"));

    s.key("zai");
    s.chmod("home/.config/cc-anymodel/zai.key", 0o644);
    let o = s.ok(&["-zai"]);
    assert_eq!(err(&o).contains("chmod 600"), cfg!(unix), "{}", err(&o));
    assert!(o.stdout.is_empty(), "launch output must go to stderr");
    for o in [o, s.ok(&["status"]), s.ok(&["init", "-zai"])] {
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
        let e = err(&o).replace('\\', "/");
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
    // Outside a repository only the current directory counts. Like git, an
    // empty .git directory does not make one.
    std::fs::create_dir_all(s.path("plain/sub")).unwrap();
    std::fs::create_dir_all(s.path("plain/.git")).unwrap();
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
    assert_eq!(out(&s.ok(&["-V"])), v);
    assert!(out(&s.ok(&["help"])).contains("非公式"));
    assert!(!s.launched());
    for args in [
        &["status", "x"][..],
        &["init", "zai"],
        &["init", "-nosuch"],
        &["help", "x"],
        &["update", "--help"],
        &["uninstall", "-y"],
    ] {
        assert!(!s.run(args).status.success(), "{args:?}");
    }
}

#[test]
fn init_creates_directories_once_and_overwrites_nothing() {
    let s = Sandbox::new();
    let o = s.ok(&["init", "-zai"]);
    assert!(out(&o).contains("zai.key"));
    for d in ["home/.config/cc-anymodel", "home/.cc-anymodel"] {
        s.assert_mode(d, 0o700);
    }
    // Not a terminal: no key is asked for or created.
    assert!(!s.path("home/.config/cc-anymodel/zai.key").exists());

    s.write("home/.config/cc-anymodel/zai.key", "mine");
    s.write("home/.cc-anymodel/history", "keep");
    s.ok(&["init", "-zai"]);
    assert_eq!(
        std::fs::read_to_string(s.path("home/.config/cc-anymodel/zai.key")).unwrap(),
        "mine"
    );
    assert!(s.path("home/.cc-anymodel/history").exists());
}

#[test]
fn status_shows_providers_keys_and_claude() {
    let s = Sandbox::ready();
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
        s.path("bin").join(exe("claude")).to_str().unwrap(),
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    // Asking claude for its version must not touch the main configuration.
    let env = read_env(&s.path("rec/version-env"));
    assert!(Path::new(&env["CLAUDE_CONFIG_DIR"]).ends_with("home/.cc-anymodel"));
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
    s.ok(&["init", "-zai"]);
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

// --- -openai and its relay --------------------------------------------------

const RELAY: &str = if cfg!(windows) {
    "home/AppData/Local/cc-anymodel/relay"
} else {
    "home/.local/share/cc-anymodel/relay"
};

const CONFIG: &str = "home/.config/cc-anymodel/config.toml";

/// With a `uv` that puts the fake relay where the real one would go.
fn with_uv() -> Sandbox {
    let s = Sandbox::new();
    s.fake("uv");
    s
}

/// Set up for every direct provider and OpenAI.
fn with_relay() -> Sandbox {
    let s = with_uv();
    let o = s.run(&["init", "-openai", "-zai", "-openrouter", "-refuseless"]);
    assert!(o.status.success(), "{}", err(&o));
    for p in ["openai", "zai", "openrouter", "refuseless"] {
        s.key(p);
    }
    s
}

fn relay_given(s: &Sandbox) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(s.path("rec/relay-given")).unwrap()).unwrap()
}

fn alive(pid: &str) -> bool {
    if cfg!(windows) {
        let filter = format!("PID eq {pid}");
        let o = Command::new("tasklist")
            .args(["/NH", "/FI", &filter])
            .output()
            .unwrap();
        out(&o).split_whitespace().any(|w| w == pid)
    } else {
        Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }
}

/// Whether it becomes true within some seconds.
fn soon(mut check: impl FnMut() -> bool) -> bool {
    (0..200).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        check()
    })
}

#[test]
fn openai_goes_through_the_relay_and_claude_never_sees_the_key() {
    let s = with_relay();
    let o = s
        .cmd(&["-openai", "-p", "x"])
        .env("OPENAI_API_KEY", "parent-key")
        .env("LITELLM_LOG", "DEBUG")
        .env("NO_PROXY", "example.com")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let env = s.env();
    assert_eq!(env["ANTHROPIC_BASE_URL"], "http://127.0.0.1:45678");
    assert_eq!(env["ANTHROPIC_DEFAULT_SONNET_MODEL"], "gpt-6.2-sol");
    assert_eq!(env["ANTHROPIC_DEFAULT_HAIKU_MODEL"], "gpt-6-luna");
    assert_eq!(env["CLAUDE_CODE_MAX_CONTEXT_TOKENS"], "272000");
    assert_eq!(env["CLAUDE_CODE_ALWAYS_ENABLE_EFFORT"], "1");
    assert_eq!(env["NO_PROXY"], "example.com,127.0.0.1");
    assert!(!env.values().any(|v| v.contains(KEY)));

    let given: serde_json::Value =
        serde_json::from_slice(&std::fs::read(s.path("rec/relay-given")).unwrap()).unwrap();
    let route = &given["routes"][0];
    assert_eq!(route["key"], KEY);
    assert_eq!(route["model"], "*");
    assert_eq!(route["provider"], "openai");
    assert_eq!(route["params"]["store"], false);
    assert!(route["upstream"].is_null());
    assert_eq!(given["token"], env["ANTHROPIC_AUTH_TOKEN"].as_str());
    assert!(env["ANTHROPIC_AUTH_TOKEN"].len() >= 32);
    // The key is in neither argv nor the environment, which `ps` can show.
    assert!(
        !String::from_utf8_lossy(&std::fs::read(s.path("rec/relay-args")).unwrap()).contains(KEY)
    );
    let relay_env = read_env(&s.path("rec/relay-env"));
    assert!(!relay_env.values().any(|v| v.contains(KEY)));
    assert!(!relay_env.contains_key("OPENAI_API_KEY") && !relay_env.contains_key("LITELLM_LOG"));

    let first = env["ANTHROPIC_AUTH_TOKEN"].clone();
    s.ok(&["-openai", "-p", "x"]);
    assert_ne!(
        first,
        s.env()["ANTHROPIC_AUTH_TOKEN"],
        "one token per launch"
    );
}

#[test]
fn the_relay_stops_when_claude_exits_or_is_killed() {
    let s = with_relay();
    s.ok(&["-openai", "-p", "x"]);
    let pid = s.recorded("relay-pid");
    assert!(soon(|| !alive(&pid)), "relay {pid} outlived claude");

    let mut pids = kill_while_running(&s, "-openai").to_vec();
    pids.push(s.recorded("relay-pid"));
    for pid in pids {
        assert!(soon(|| !alive(&pid)), "{pid} outlived cc-anymodel");
    }
}

#[test]
fn a_relay_that_fails_to_start_stops_the_launch_with_its_reason() {
    let s = with_relay();
    s.write("rec/relay-fails", "");
    let o = s.run(&["-openai", "-p", "x"]);
    assert!(!o.status.success());
    assert!(err(&o).contains("boom from python"), "{}", err(&o));
    assert!(!s.launched());
}

#[test]
fn openai_without_an_up_to_date_relay_points_to_init() {
    let s = Sandbox::new();
    s.key("openai");
    let o = s.run(&["-openai"]);
    assert!(!o.status.success());
    assert!(err(&o).contains("cc-anymodel init"), "{}", err(&o));

    let s = with_relay();
    s.write(&format!("{RELAY}/requirements.txt"), "older\n");
    let o = s.run(&["-openai"]);
    assert!(err(&o).contains("cc-anymodel init"), "{}", err(&o));
    assert!(!s.launched());
}

#[test]
fn background_sessions_are_refused_with_the_relay_only() {
    let s = with_relay();
    for a in ["--bg", "--background"] {
        let o = s.run(&["-openai", a, "x"]);
        assert!(!o.status.success());
        assert!(err(&o).contains(a), "{}", err(&o));
        assert!(!s.launched());
    }
    s.ok(&["-zai", "--bg", "x"]);
}

#[test]
fn the_relay_is_installed_from_pinned_hashes_only_when_asked() {
    let s = with_relay();
    let args = s.recorded("uv-args");
    assert!(args.contains("--require-hashes"), "{args}");
    let lock = std::fs::read_to_string(s.path(&format!("{RELAY}/requirements.txt"))).unwrap();
    assert!(lock.contains("litellm==") && lock.contains("--hash=sha256:"));

    // For direct providers nothing is installed and uv is not needed.
    let s = Sandbox::ready();
    assert!(!s.path(RELAY).exists());
    let o = s.run(&["init", "-openai"]);
    assert!(!o.status.success());
    assert!(err(&o).contains("uv"), "{}", err(&o));
}

#[test]
fn a_failed_relay_install_is_not_taken_for_a_finished_one() {
    let s = with_relay();
    s.write(&format!("{RELAY}/requirements.txt"), "older\n");
    let o = s
        .cmd(&["init", "-openai"])
        .env("FAKE_UV_FAILS", "1")
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(!s.run(&["-openai", "-p", "x"]).status.success());
    assert!(!s.launched());
}

// --- providers as data ------------------------------------------------------

#[test]
fn a_first_init_sets_up_gpt_and_gemini() {
    let s = with_uv();
    let o = s.run(&["init"]);
    assert!(o.status.success(), "{}", err(&o));
    let config = std::fs::read_to_string(s.path(CONFIG)).unwrap();
    assert!(config.contains("[providers.openai]") && config.contains("[providers.gemini]"));
    assert!(!config.contains("[providers.zai]\n"));

    s.key("gemini");
    s.ok(&["-gemini", "-p", "x"]);
    let env = s.env();
    assert_eq!(env["ANTHROPIC_DEFAULT_OPUS_MODEL"], "gemini-4-carbon");
    assert_eq!(env["ANTHROPIC_DEFAULT_HAIKU_MODEL"], "gemini-4-hydrogen");
    assert_eq!(env["CLAUDE_CODE_MAX_CONTEXT_TOKENS"], "1048576");
    assert_eq!(relay_given(&s)["routes"][0]["provider"], "gemini");

    // Another preset is added; the user's own changes stay.
    s.write(CONFIG, &config.replace("gemini-4-carbon", "gemini-mine"));
    s.ok(&["init", "-zai"]);
    s.ok(&["init", "-zai"]);
    let config = std::fs::read_to_string(s.path(CONFIG)).unwrap();
    assert!(config.contains("gemini-mine"));
    assert_eq!(config.matches("[providers.zai]\n").count(), 1);
}

#[test]
fn any_litellm_provider_works_from_the_config_alone() {
    let s = with_uv();
    assert!(s.run(&["init"]).status.success());
    s.write(
        CONFIG,
        "[providers.my-azure]\nlitellm = \"azure\"\nbase_url = \"https://x.example\"\n\
         models = [{ name = \"big\", context = 5000 }, { name = \"other\", context = 7000 }]\n\
         litellm_params = { api_version = \"v9\" }\n",
    );
    s.key("my-azure");
    s.ok(&["-my-azure", "-p", "x"]);
    assert_eq!(tiers(&s.env()), ["big"; 5]);
    let given = &relay_given(&s)["routes"][0];
    assert_eq!(given["provider"], "azure");
    assert_eq!(given["upstream"], "https://x.example");
    assert_eq!(given["params"]["api_version"], "v9");
    s.ok(&["-my-azure", "--model", "other", "-p", "x"]);
    assert_eq!(s.env()["CLAUDE_CODE_MAX_CONTEXT_TOKENS"], "7000");

    // Known but not set up: say how. Unknown: it is claude's to judge.
    s.forget();
    let o = s.run(&["-zai"]);
    assert!(err(&o).contains("cc-anymodel init -zai"), "{}", err(&o));
    assert!(!s.launched());
}

#[test]
fn every_preset_is_valid() {
    let s = with_uv();
    let all = ["-openai", "-gemini", "-zai", "-openrouter", "-refuseless"];
    let mut args = vec!["init"];
    args.extend(all);
    let o = s.run(&args);
    assert!(o.status.success(), "{}", err(&o));
    for flag in all {
        s.key(&flag[1..]);
        s.ok(&[flag, "-p", "x"]);
        let env = s.env();
        assert_eq!(
            env["ANTHROPIC_BASE_URL"].starts_with("http://127.0.0.1:"),
            ["-openai", "-gemini"].contains(&flag)
        );
    }
}

// --- handoff -----------------------------------------------------------------

const ID: &str = "11111111-2222-4333-8444-555555555555";

fn with_conversation(s: &Sandbox) -> String {
    let cwd = s.path("work");
    let cwd = cwd.to_str().unwrap();
    let lines = [
        serde_json::json!({"type":"bridge-session","sessionId":ID,"secret":"BRIDGE"}),
        serde_json::json!({"type":"user","uuid":"u1","parentUuid":null,"cwd":cwd,
            "message":{"role":"user","content":"hello"}}),
        serde_json::json!({"type":"attachment","uuid":"x1","parentUuid":"u1","cwd":cwd,
            "attachment":{"type":"instructions","files":["MAIN-CLAUDE-MD"]}}),
        serde_json::json!({"type":"assistant","uuid":"a1","parentUuid":"x1","cwd":cwd,
            "message":{"role":"assistant","content":[{"type":"thinking","thinking":"t","signature":"SIG"}],
            "usage":{"input_tokens":5,"cache_read_input_tokens":1000}}}),
        serde_json::json!({"type":"assistant","uuid":"a2","parentUuid":"a1","cwd":cwd,
            "message":{"role":"assistant","content":[{"type":"text","text":"answer"}]}}),
        serde_json::json!({"type":"custom-title","customTitle":"Login screen fix","sessionId":ID}),
    ];
    let mut text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    text.push_str("{\"type\":\"user\",\"uuid\":\"half");
    s.write(&format!("home/.claude/projects/-work/{ID}.jsonl"), &text);
    text
}

fn with_input(s: &Sandbox, args: &[&str], input: &str) -> Output {
    let mut child = s
        .cmd(args)
        .current_dir(s.path("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

#[test]
fn handoff_copies_what_another_provider_can_read_and_resumes_it() {
    let s = Sandbox::ready();
    let original = with_conversation(&s);
    let copy = format!("home/.cc-anymodel/projects/-work/{ID}.jsonl");

    let o = with_input(&s, &["handoff", "login", "screen", "-zai"], "n\n");
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("Login screen fix") && out(&o).contains("1005"));
    assert!(!s.launched() && !s.path(&copy).exists());

    for query in ["login screen", ID] {
        s.forget();
        let o = with_input(&s, &["handoff", query, "-zai"], "y\n");
        assert!(o.status.success(), "{}", err(&o));
        assert_eq!(s.args(), ["--resume", ID, "--fork-session"]);
        let env = s.env();
        assert!(env["ANTHROPIC_BASE_URL"].contains("z.ai"));
        assert_eq!(
            Path::new(&s.recorded("cwd")).canonicalize().unwrap(),
            s.path("work").canonicalize().unwrap()
        );
    }
    let copied = std::fs::read_to_string(s.path(&copy)).unwrap();
    let lines: Vec<serde_json::Value> = copied
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3, "{copied}");
    assert_eq!(lines[1]["uuid"], "a2");
    assert_eq!(lines[1]["parentUuid"], "u1", "the chain skips the thinking");
    assert!(
        ["SIG", "BRIDGE", "MAIN-CLAUDE-MD"]
            .iter()
            .all(|t| !copied.contains(t))
    );
    // The main conversation is as it was.
    let main = s.path(&format!("home/.claude/projects/-work/{ID}.jsonl"));
    assert_eq!(std::fs::read_to_string(main).unwrap(), original);
}

#[test]
fn handoff_does_not_guess() {
    let s = Sandbox::ready();
    let text = with_conversation(&s);
    s.write(
        "home/.claude/projects/-work/99999999-2222-4333-8444-555555555555.jsonl",
        &text,
    );
    let o = with_input(&s, &["handoff", "login", "-zai"], "y\n");
    assert!(!o.status.success());
    assert!(err(&o).contains(ID) && err(&o).contains("99999999-"));
    for args in [
        &["handoff", "no such chat", "-zai"][..],
        &["handoff", "-zai"],
        &["handoff", "login"],
        &["handoff", "login", "-zai", "-openrouter"],
    ] {
        assert!(!with_input(&s, args, "y\n").status.success(), "{args:?}");
    }
    assert!(!s.launched());
}

// --- install, update, uninstall --------------------------------------------

const BIN: &str = if cfg!(windows) {
    "home/.local/bin/cc-anymodel.exe"
} else {
    "home/.local/bin/cc-anymodel"
};
const ASSET: &str = if cfg!(target_os = "macos") {
    "cc-anymodel-macos"
} else if cfg!(windows) {
    "cc-anymodel-windows-x64.exe"
} else {
    "cc-anymodel-linux-x64"
};

/// A fake release `tag` whose binary says it is `version`.
fn with_release(s: &Sandbox, tag: &str, version: &str) {
    s.fake("curl");
    s.write(
        "release/latest",
        &format!("https://github.com/x/y/releases/tag/{tag}"),
    );
    let binary = if cfg!(windows) {
        let mut fake = std::fs::read(s.path("bin/curl.exe")).unwrap();
        fake.extend(format!("{:>64}", format!("cc-anymodel release {version}")).bytes());
        fake
    } else {
        format!("#!/bin/sh\necho cc-anymodel {version}\n").into_bytes()
    };
    std::fs::write(s.path("release").join(ASSET), &binary).unwrap();
    let hash: String = Sha256::digest(&binary)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    s.write("release/SHA256SUMS", &format!("{hash}  {ASSET}\n"));
}

/// Runs a copy in the sandbox, because the command replaces or removes itself.
fn installed(s: &Sandbox, args: &[&str], stdin: &str) -> Output {
    if !s.path(BIN).exists() {
        s.executable(
            BIN,
            &std::fs::read(env!("CARGO_BIN_EXE_cc-anymodel")).unwrap(),
        );
    }
    // Windows looks for curl beside the program first, and on PATH last.
    let curl = s.path("bin/curl.exe");
    if curl.exists() {
        std::fs::copy(curl, s.path(BIN).with_file_name("curl.exe")).unwrap();
    }
    let mut child = s
        .command(s.path(BIN))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

/// Whether nothing but the program is left, which takes Windows a moment.
fn is_alone(s: &Sandbox) -> bool {
    soon(|| {
        let dir = std::fs::read_dir(s.path("home/.local/bin")).unwrap();
        dir.filter(|e| e.as_ref().unwrap().file_name() != "curl.exe")
            .count()
            == 1
    })
}

#[test]
fn update_replaces_only_itself_with_a_verified_release() {
    let s = Sandbox::ready();
    with_release(&s, "v99.0.0", "99.0.0");
    let claude = std::fs::read(s.path("bin").join(exe("claude"))).unwrap();
    assert!(out(&installed(&s, &["version"], "")).contains("新しい版 99.0.0"));
    let o = installed(&s, &["update"], "");
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&installed(&s, &["-V"], "")), "cc-anymodel 99.0.0\n");
    assert_eq!(
        std::fs::read(s.path("bin").join(exe("claude"))).unwrap(),
        claude
    );
    assert!(!s.launched());
    assert!(is_alone(&s), "a temporary file is left");
}

#[test]
fn a_bad_or_unneeded_release_changes_nothing() {
    let current = env!("CARGO_PKG_VERSION");
    let check = |s: &Sandbox, ok: bool| {
        let o = installed(s, &["update"], "");
        assert_eq!(o.status.success(), ok, "{}{}", out(&o), err(&o));
        let same = std::fs::read(s.path(BIN)).unwrap()
            == std::fs::read(env!("CARGO_BIN_EXE_cc-anymodel")).unwrap();
        assert!(same, "the binary was replaced");
        assert!(is_alone(s));
    };
    let s = Sandbox::ready();
    with_release(&s, &format!("v{current}"), current);
    check(&s, true);
    assert!(out(&installed(&s, &["version"], "")).contains("最新です"));

    // It claims another version than it is.
    let s = Sandbox::ready();
    with_release(&s, "v99.0.0", "98.0.0");
    check(&s, false);

    let s = Sandbox::ready();
    with_release(&s, "v99.0.0", "99.0.0");
    s.write(
        "release/SHA256SUMS",
        &format!("{}  {ASSET}\n", "0".repeat(64)),
    );
    check(&s, false);

    // Offline: `version` still tells the version.
    std::fs::remove_file(s.path("release/latest")).unwrap();
    check(&s, false);
    let o = installed(&s, &["version"], "");
    assert!(o.status.success() && out(&o).contains(current));
}

#[test]
fn uninstall_asks_and_keeps_settings_and_conversations() {
    let s = with_relay();
    s.write("home/.cc-anymodel/history", "keep");
    s.write("home/.claude/settings.json", "{}");
    for answer in ["", "n\n"] {
        assert!(installed(&s, &["uninstall"], answer).status.success());
        assert!(s.path(BIN).exists() && s.path(RELAY).exists());
    }
    let o = installed(&s, &["uninstall"], "y\n");
    assert!(o.status.success(), "{}", err(&o));
    assert!(soon(|| !s.path(BIN).exists()));
    assert!(!out(&o).contains(r"\\?\"), "{}", out(&o));
    assert!(!s.path(RELAY).parent().unwrap().exists());
    for kept in [
        "home/.config/cc-anymodel/zai.key",
        "home/.cc-anymodel/history",
        "home/.claude/settings.json",
        &format!("bin/{}", exe("claude")),
    ] {
        assert!(s.path(kept).exists(), "{kept}");
    }
}

#[test]
fn install_script_verifies_the_hash_and_needs_claude() {
    let run = |s: &Sandbox| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut c = if cfg!(windows) {
            let system = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32");
            let mut c = s.command(system.join("WindowsPowerShell/v1.0/powershell.exe"));
            let script = root.join("install.ps1");
            // Without it, PowerShell does not take an .exe for a command.
            c.env("PATHEXT", ".EXE");
            c.args(["-NoProfile", "-Command"]).arg(format!(
                "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
                 [IO.File]::ReadAllText('{}') | iex",
                script.display()
            ));
            // With its folder already on PATH, the user's own is left alone.
            let bin = s.path("home").join(".local").join("bin");
            c.env(
                "PATH",
                std::env::join_paths([s.path("bin"), system, bin]).unwrap(),
            );
            c
        } else {
            let mut c = s.command("sh");
            c.arg(root.join("install.sh")).env("TMPDIR", s.path("rec"));
            c
        };
        c.output().unwrap()
    };
    let s = Sandbox::new();
    with_release(&s, "v99.0.0", "99.0.0");
    let o = run(&s);
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("cc-anymodel 99.0.0"));
    assert!(s.path(BIN).exists());

    let s = Sandbox::new();
    with_release(&s, "v99.0.0", "99.0.0");
    s.write(
        "release/SHA256SUMS",
        &format!("{}  {ASSET}\n", "0".repeat(64)),
    );
    assert!(!run(&s).status.success());
    assert!(!s.path(BIN).exists());

    let s = Sandbox::new();
    with_release(&s, "v99.0.0", "99.0.0");
    std::fs::remove_file(s.path("bin").join(exe("claude"))).unwrap();
    let o = run(&s);
    assert!(!o.status.success() && err(&o).contains("Claude Code"));
    assert!(!s.path(BIN).exists());
}

/// Runs the real `claude` through the real LiteLLM to a fake OpenAI, and
/// returns its output and the requests that arrived.
fn through_the_real_relay(fake_args: &[&str]) -> (Output, Vec<serde_json::Value>) {
    let s = Sandbox::ready();
    s.key("openai");
    // Windows finds the relay through this variable; elsewhere a link will do.
    let data = std::env::var_os(if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    })
    .unwrap();
    let relay = Path::new(&data).join(if cfg!(windows) {
        "cc-anymodel/relay"
    } else {
        ".local/share/cc-anymodel/relay"
    });
    #[cfg(unix)]
    {
        std::fs::create_dir_all(s.path(RELAY).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&relay, s.path(RELAY)).unwrap();
    }
    let log = s.path("rec/upstream");
    let python = if cfg!(windows) {
        "venv/Scripts/python.exe"
    } else {
        "venv/bin/python"
    };
    let mut upstream = Command::new(relay.join(python))
        .args([
            "-I",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_openai.py"),
        ])
        .arg(&log)
        .args(fake_args)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut port = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(upstream.stdout.take().unwrap()),
        &mut port,
    )
    .unwrap();
    s.write(
        "home/.config/cc-anymodel/config.toml",
        &format!(
            "{}base_url = \"http://127.0.0.1:{}/v1\"\n",
            include_str!("../presets/openai.toml"),
            port.trim()
        ),
    );
    let mut c = s.cmd(&[
        "-openai",
        "-p",
        "go",
        "--effort",
        "low",
        "--dangerously-skip-permissions",
    ]);
    c.env("PATH", std::env::var_os("PATH").unwrap());
    if cfg!(windows) {
        c.env("LOCALAPPDATA", data);
    }
    let o = c.output().unwrap();
    upstream.kill().unwrap();
    upstream.wait().unwrap();
    let calls = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    (o, calls)
}

// The next two need `claude` and `cc-anymodel init`:
// `cargo test -- --ignored`

#[test]
#[ignore = "needs claude and the installed relay"]
fn real_claude_runs_a_tool_through_the_real_relay() {
    let (o, calls) = through_the_real_relay(&[]);
    assert!(out(&o).contains("RELAY_OK"), "{}{}", out(&o), err(&o));
    assert_eq!(calls.len(), 2);
    for c in &calls {
        assert_eq!(c["path"], "/v1/responses");
        assert_eq!(c["authorization"], format!("Bearer {KEY}"));
        assert_eq!(c["body"]["store"], false);
        assert_eq!(c["body"]["reasoning"]["effort"], "low");
        assert!(c["body"].get("user").is_none());
    }
    let second = calls[1]["body"]["input"].to_string();
    assert!(
        second.contains("ENC-REASONING"),
        "reasoning is carried over"
    );
    // The tool searched its own environment for the key.
    assert!(second.contains("KEYS=0 TOOL_RAN"), "{second}");
}

#[test]
#[ignore = "needs claude and the installed relay"]
fn used_up_credit_is_reported_without_retrying() {
    let (o, calls) = through_the_real_relay(&["out-of-credit"]);
    assert!(!o.status.success());
    assert!(
        out(&o).contains("used all of your credits"),
        "{}{}",
        out(&o),
        err(&o)
    );
    assert_eq!(calls.len(), 1);
}
