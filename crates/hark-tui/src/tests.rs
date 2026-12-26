//! What only the whole program in a terminal can show.
#![allow(clippy::disallowed_methods, clippy::panic, clippy::unwrap_used)]
use std::process::Command;

use super::*;

const CRASHES: &str = "HARK_TEST_CRASHES";

/// Run again in a terminal of its own, to crash there.
#[test]
fn a_crash_is_told_once_the_terminal_is_back() {
    if std::env::var_os(CRASHES).is_some() {
        let _restored = Restored::when_dropped();
        enter(&mut io::stdout()).unwrap();
        let _ = thread::spawn(|| panic!("the first, elsewhere")).join();
        panic!("the last of it");
    }
    let program = std::env::current_exe().unwrap();
    let test = "tests::a_crash_is_told_once_the_terminal_is_back";
    let run = format!("'{}' --exact {test} --nocapture", program.display());
    let mut script = Command::new("script");
    if cfg!(target_os = "linux") {
        script.args(["-qec", &run, "/dev/null"]);
    } else {
        script.args(["-q", "/dev/null", "sh", "-c", &run]);
    }
    let did = script
        .env(CRASHES, "1")
        .env("TERM", "xterm-256color")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&did.stdout).into_owned();
    let (screen, after) = said.split_once("\x1b[?1049l").unwrap();
    assert!(
        screen.contains("\x1b[?1049h") && !screen.contains("the last of it"),
        "{said:?}"
    );
    for told in ["/issues", "the first, elsewhere", "the last of it", "tests.rs:"] {
        assert!(after.contains(told), "{told}: {after}");
    }
}
