//! Stands in for the programs cc-anymodel starts, for tests/cli.rs. Which one
//! it is follows from the name it is called by.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::time::Duration;

/// Appended to a copy, this and a version make it a release of cc-anymodel.
const RELEASE: &str = "cc-anymodel release ";

fn main() {
    let me = PathBuf::from(std::env::args_os().next().unwrap());
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match me.file_stem().unwrap().to_str().unwrap() {
        "uv" => uv(&args),
        "python" => python(&me, &args),
        "curl" => curl(&args),
        _ => match release() {
            Some(version) => println!("cc-anymodel {version}"),
            None => claude(&args),
        },
    }
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn release() -> Option<String> {
    let me = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let tail = String::from_utf8_lossy(&me[me.len() - 64..]).into_owned();
    Some(tail.rsplit_once(RELEASE)?.1.to_owned())
}

/// Each item followed by a NUL.
fn record(path: &Path, items: impl Iterator<Item = OsString>) {
    let mut bytes = Vec::new();
    for item in items {
        bytes.extend_from_slice(item.as_encoded_bytes());
        bytes.push(0);
    }
    std::fs::write(path, bytes).unwrap();
}

fn record_env(path: &Path) {
    record(
        path,
        std::env::vars_os().map(|(mut k, v)| {
            k.push("=");
            k.push(v);
            k
        }),
    );
}

/// Records what it was given into $FAKE_REC, then behaves as $FAKE_MODE asks.
fn claude(args: &[OsString]) {
    let rec = var("FAKE_REC").unwrap();
    let mode = std::env::var("FAKE_MODE").unwrap_or_default();
    if mode.is_empty() && args.first().is_some_and(|a| a == "--version") {
        record_env(&rec.join("version-env"));
        println!("9.9.9 (fake)");
        return;
    }
    record(&rec.join("args"), args.iter().cloned());
    record_env(&rec.join("env"));
    let cwd = std::env::current_dir().unwrap();
    std::fs::write(rec.join("cwd"), cwd.to_str().unwrap()).unwrap();
    std::fs::write(rec.join("pid"), std::process::id().to_string()).unwrap();
    match mode.as_str() {
        "cat" => {
            std::io::copy(&mut std::io::stdin(), &mut std::io::stdout()).unwrap();
            std::io::stdout().flush().unwrap();
            eprintln!("to-stderr");
            exit(42);
        }
        "wait" => std::thread::sleep(Duration::from_secs(60)),
        "barrier" => {
            let dir = var("FAKE_BARRIER").unwrap();
            File::create(dir.join(var("FAKE_NAME").unwrap())).unwrap();
            let both = || dir.join("a").exists() && dir.join("b").exists();
            if !(0..200).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                both()
            }) {
                exit(9);
            }
        }
        _ => {}
    }
}

/// Puts itself where the relay's Python would go.
fn uv(args: &[OsString]) {
    let log = var("FAKE_REC").unwrap().join("uv-args");
    let mut log = File::options().append(true).create(true).open(log).unwrap();
    for a in args {
        write!(log, "{} ", a.to_str().unwrap()).unwrap();
    }
    if args[0] == "venv" {
        let (dir, name) = if cfg!(windows) {
            ("venv/Scripts", "python.exe")
        } else {
            ("venv/bin", "python")
        };
        std::fs::create_dir_all(dir).unwrap();
        let to = Path::new(dir).join(name);
        let _ = std::fs::remove_file(&to);
        let me = std::env::current_exe().unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(me, to).unwrap();
        #[cfg(windows)]
        std::fs::copy(me, to).unwrap();
    }
    if var("FAKE_UV_FAILS").is_some() {
        exit(1);
    }
}

/// Records what the relay was given, reports a port and ends as
/// relay/relay.py does: with its parent, or when its input closes.
fn python(me: &Path, args: &[OsString]) {
    // Its environment is cleared, so the way to rec/ is its own place.
    let rec = me.ancestors().map(|d| d.join("rec")).find(|d| d.is_dir());
    let rec = rec.unwrap();
    let mut given = String::new();
    std::io::stdin().lock().read_line(&mut given).unwrap();
    std::fs::write(rec.join("relay-given"), &given).unwrap();
    record(&rec.join("relay-args"), args.iter().cloned());
    record_env(&rec.join("relay-env"));
    std::fs::write(rec.join("relay-pid"), std::process::id().to_string()).unwrap();
    if rec.join("relay-fails").exists() {
        eprintln!("boom from python");
        exit(3);
    }
    println!("45678");
    if given.contains(r#""parent":null"#) {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
    } else {
        #[cfg(unix)]
        while given.contains(&format!(
            r#""parent":{},"#,
            std::os::unix::process::parent_id()
        )) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Serves files from $FAKE_RELEASE by the last part of the URL. `latest` is
/// where the release page redirects to, which `-w` prints.
fn curl(args: &[OsString]) {
    let args: Vec<&str> = args.iter().map(|a| a.to_str().unwrap()).collect();
    let name = args.last().unwrap().rsplit('/').next().unwrap();
    let Ok(bytes) = std::fs::read(var("FAKE_RELEASE").unwrap().join(name)) else {
        eprintln!("404");
        exit(22);
    };
    let to = args.iter().position(|a| *a == "-o").map(|i| args[i + 1]);
    match to.filter(|_| !args.contains(&"-w")) {
        Some(path) => std::fs::write(path, bytes).unwrap(),
        None => std::io::stdout().write_all(&bytes).unwrap(),
    }
}
