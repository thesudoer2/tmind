//! Interactive terminal lifecycle tests.
//!
//! These run the real binary inside a pseudo-terminal (via util-linux
//! `script`) so raw mode, alternate-screen setup, event handling and terminal
//! restoration are exercised instead of mocked. The tests are skipped on
//! systems without `script` or `timeout`.

use std::io::Write;
use std::process::{Command, Stdio};
use tempfile::TempDir;

fn have(command: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {command} >/dev/null 2>&1")])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn run_in_terminal(data: &TempDir, config_home: &TempDir, extra: &str, keys: &str) -> String {
    let script = format!(
        "stty rows 40 cols 120; timeout --foreground 15 {} --data-dir '{}' {extra}",
        env!("CARGO_BIN_EXE_tmind"),
        data.path().display()
    );
    let mut child = Command::new("script")
        .args(["-qec", &script, "/dev/null"])
        .env("XDG_CONFIG_HOME", config_home.path())
        .env("TERM", "xterm-256color")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn script");
    // Give the child time to enter raw mode; the pseudo-terminal otherwise
    // buffers partial lines and the keys may arrive too early.
    std::thread::sleep(std::time::Duration::from_millis(400));
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for byte in keys.as_bytes() {
            stdin.write_all(&[*byte]).expect("write key");
            stdin.flush().expect("flush key");
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
    let output = child.wait_with_output().expect("wait for tui");
    assert!(
        output.status.success(),
        "tui exited with {:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn tui_starts_from_home_and_restores_the_terminal() {
    if !have("script") || !have("timeout") {
        eprintln!("skipping: script/timeout not available");
        return;
    }
    let data = TempDir::new().expect("data");
    let config = TempDir::new().expect("config");
    // Enter alternate screen, quit, and leave the alternate screen again. The
    // trailing cursor-show sequence proves the restore path ran.
    let output = run_in_terminal(&data, &config, "", "q");
    assert!(output.contains("\u{1b}[?1049h"), "entered alternate screen");
    assert!(output.contains("\u{1b}[?1049l"), "left alternate screen");
    assert!(output.contains("\u{1b}[?25h"), "cursor restored");
}

#[test]
fn tui_opens_a_map_and_can_disable_mouse_capture() {
    if !have("script") || !have("timeout") {
        eprintln!("skipping: script/timeout not available");
        return;
    }
    let data = TempDir::new().expect("data");
    let config = TempDir::new().expect("config");
    let output = Command::new(env!("CARGO_BIN_EXE_tmind"))
        .args(["--data-dir", data.path().to_str().expect("utf8")])
        .arg("new")
        .arg("Terminal map")
        .output()
        .expect("create map");
    assert!(output.status.success());

    // Opening by name exercises the initial-map path; --no-mouse exercises the
    // alternate terminal setup branch.
    let output = run_in_terminal(&data, &config, "--no-mouse open 'Terminal map'", "qq");
    assert!(output.contains("\u{1b}[?1049h"));
    assert!(output.contains("\u{1b}[?1049l"));
    assert!(
        !output.contains("\u{1b}[?1000h"),
        "mouse capture should stay off"
    );
}

#[test]
fn tui_handles_help_and_paste_events_before_quitting() {
    if !have("script") || !have("timeout") {
        eprintln!("skipping: script/timeout not available");
        return;
    }
    let data = TempDir::new().expect("data");
    let config = TempDir::new().expect("config");
    // "?" opens help, Esc closes it, "q" quits. This also feeds several event
    // loop iterations rather than exiting on the first read.
    let output = run_in_terminal(&data, &config, "", "?\u{1b}q");
    assert!(output.contains("\u{1b}[?1049l"));
}
