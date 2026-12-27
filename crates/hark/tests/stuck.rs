//! Small files, and ends, that once kept it busy for minutes or for ever.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

#[cfg(unix)]
use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use common::Repo;

/// Far more than any of these takes, and far less than any did.
const LONG: f64 = 20.0;

#[track_caller]
fn soon(what: &str, repo: &Repo, command: &str) {
    let (did, took) = repo.work(&[command]);
    did.fine();
    assert!(took < LONG, "{what} took {took} seconds");
}

#[test]
fn a_body_of_brackets_is_read_at_once() {
    for (what, text) in [
        ("opened", "](".repeat(200_000)),
        ("titled", "](a (".repeat(80_000)),
        ("named", "]:".repeat(200_000)),
        ("angled", "](<".repeat(130_000)),
        ("titled, closed far off", format!("{})", "](a (".repeat(80_000))),
        ("closed far off", format!("{})", "](".repeat(200_000))),
    ] {
        let repo = Repo::new();
        repo.item("T00001", "title: One\nkind: task\nstatus: todo", &format!("\n{text}\n"));
        soon(what, &repo, "check");
    }
}

#[test]
fn a_heading_of_brackets_is_read_at_once() {
    let repo = Repo::new();
    repo.write("design.md", &format!("# {}\n\n## Real\n", "[".repeat(400_000)));
    repo.item(
        "T00001",
        "title: One\nkind: task\nstatus: todo",
        "\n[design](../../../design.md#real)\n",
    );
    soon("check", &repo, "check");
}

/// Each the parent of the next.
#[test]
fn a_very_deep_plan_is_checked() {
    let repo = Repo::new();
    for n in 1..=2500 {
        let parent = if n > 1 {
            format!("\nparent: T{:05X}", n - 1)
        } else {
            String::new()
        };
        repo.item(
            &format!("T{n:05X}"),
            &format!("title: Item {n}\nkind: task\nstatus: todo{parent}"),
            "",
        );
    }
    for command in ["check", "next", "list"] {
        soon(command, &repo, command);
    }
}

#[cfg(unix)]
fn ps(args: &[&str]) -> String {
    String::from_utf8(Command::new("ps").args(args).output().unwrap().stdout).unwrap()
}

/// The hark that `script` started, once it has.
#[cfg(unix)]
fn hark_under(script: &std::process::Child) -> String {
    let under = |parent: &str| -> Vec<String> {
        let all = ps(&["-A", "-o", "pid=,ppid="]);
        let each = all.lines().map(|l| l.split_whitespace().collect::<Vec<_>>());
        each.filter(|l| l.get(1) == Some(&parent))
            .map(|l| l[0].to_owned())
            .collect()
    };
    let start = Instant::now();
    loop {
        let found = under(&script.id().to_string())
            .into_iter()
            .flat_map(|p| [under(&p), vec![p]].concat());
        if let Some(pid) = found
            .into_iter()
            .find(|p| ps(&["-o", "command=", "-p", p]).starts_with(env!("CARGO_BIN_EXE_hark")))
        {
            return pid;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "it never began");
        thread::sleep(Duration::from_millis(50));
    }
}

/// The terminal a TUI under `script` draws on: it answers each time the program asks where the cursor is, as a
/// terminal would and `script` doesn't, and says when something is on the screen.
#[cfg(unix)]
struct Screen {
    seen: std::path::PathBuf,
    keys: std::process::ChildStdin,
    answered: usize,
}

#[cfg(unix)]
impl Screen {
    fn shown(&self) -> String {
        String::from_utf8_lossy(&std::fs::read(&self.seen).unwrap()).into_owned()
    }

    fn answer(&mut self) {
        use std::io::Write;
        let asked = self.shown().matches("\x1b[6n").count();
        while self.answered < asked {
            // Once it has ended, nothing reads this: then what's said of that is for the caller.
            let _ = self.keys.write_all(b"\x1b[1;1R");
            self.answered += 1;
        }
    }

    /// Until it has taken the screen and drawn this on it. Not by the clock: a slow machine only takes longer.
    fn wait_for(&mut self, text: &str) {
        let start = Instant::now();
        loop {
            self.answer();
            let shown = self.shown();
            if shown
                .split_once("\x1b[?1049h")
                .is_some_and(|(_, after)| after.contains(text))
            {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "{text} never shown: {}",
                shown.replace('\x1b', "^[")
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Closed while it waits for a key, which used to leave it running on a whole core, deaf to all but `kill -9`.
#[cfg(unix)]
#[test]
fn the_screen_ends_with_its_terminal() {
    let repo = Repo::new();
    repo.task("T00001");
    ends_with_its_terminal(repo.in_terminal(&["tui"]));
}

/// The same where what started it holds on to the terminal, which is then still one, with nothing at the other end.
#[cfg(unix)]
#[test]
fn the_screen_ends_with_a_terminal_that_something_keeps() {
    let repo = Repo::new();
    repo.task("T00001");
    ends_with_its_terminal(repo.in_kept_terminal(&["tui"]));
}

#[cfg(unix)]
fn ends_with_its_terminal(mut command: Command) {
    let outside = tempfile::tempdir().unwrap();
    let seen = outside.path().join("seen");
    let mut script = command
        .env("TERM", "xterm-256color")
        .stdin(Stdio::piped())
        .stdout(std::fs::File::create(&seen).unwrap())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = hark_under(&script);
    let keys = script.stdin.take().unwrap();
    let mut screen = Screen {
        seen,
        keys,
        answered: 0,
    };
    screen.wait_for("T00001"); // drawn, and so waiting for a key
    assert!(!ps(&["-o", "pid=", "-p", &pid]).trim().is_empty(), "it ended by itself");
    script.kill().unwrap();
    script.wait().unwrap();
    drop(screen);
    let start = Instant::now();
    while !ps(&["-o", "pid=", "-p", &pid]).trim().is_empty() {
        if start.elapsed() > Duration::from_secs(30) {
            Command::new("kill").args(["-9", &pid]).status().unwrap();
            panic!("still running 30 seconds after its terminal closed");
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Told to stop after it had saved a change, it put the terminal back: the save's way of holding off a
/// signal used to end it then, at once, leaving the terminal on the other screen and taking keys one by one.
#[cfg(unix)]
#[test]
fn stopped_after_a_save_it_puts_the_terminal_back() {
    use std::io::Write;
    let repo = Repo::new();
    let item = repo.task("T00001");
    let before = repo.read(&item);
    let outside = tempfile::tempdir().unwrap();
    let seen = outside.path().join("seen");
    let mut script = repo
        .in_terminal(&["tui"])
        .env("TERM", "xterm-256color")
        .stdin(Stdio::piped())
        .stdout(std::fs::File::create(&seen).unwrap())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = hark_under(&script);
    let keys = script.stdin.take().unwrap();
    let mut screen = Screen {
        seen,
        keys,
        answered: 0,
    };
    screen.wait_for("T00001");
    let start = Instant::now();
    for key in ["3", ":", "1", "\r", "s", "\x1b[B", "\r"].iter().cycle() {
        if repo.read(&item) != before {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "it never saved");
        thread::sleep(Duration::from_millis(300));
        screen.answer();
        if screen.keys.write_all(key.as_bytes()).is_err() {
            panic!("it ended: {}", screen.shown().replace('\x1b', "^["));
        }
    }
    thread::sleep(Duration::from_millis(500));
    Command::new("kill").args(["-TERM", &pid]).status().unwrap();
    let start = Instant::now();
    while !ps(&["-o", "pid=", "-p", &pid]).trim().is_empty() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "still running a minute after it was told to stop"
        );
        thread::sleep(Duration::from_millis(100));
    }
    let seen = screen.shown();
    drop(screen);
    let _ = script.wait();
    let entered = seen.rfind("\x1b[?1049h").expect("it never took the screen");
    assert!(
        seen.get(entered..).unwrap_or_default().contains("\x1b[?1049l"),
        "it left the terminal on the other screen"
    );
}

/// Each private mode that was set and not taken back, by its number: the other screen, the mouse, pasting. All but the
/// cursor, which has to be shown at the end.
#[cfg(unix)]
fn still_set(shown: &str) -> Vec<String> {
    let mut set = std::collections::BTreeMap::new();
    for after in shown.split("\x1b[?").skip(1) {
        let end = after
            .find(|c: char| !c.is_ascii_digit() && c != ';')
            .unwrap_or(after.len());
        let (modes, how) = after.split_at(end);
        for mode in modes.split(';') {
            match how.chars().next() {
                Some('h') => drop(set.insert(mode.to_owned(), true)),
                Some('l') => drop(set.insert(mode.to_owned(), false)),
                _ => {}
            }
        }
    }
    assert!(set.contains_key("1049"), "it never took the screen");
    if set.remove("25") == Some(false) {
        set.insert("25, the cursor, hidden".to_owned(), true);
    }
    set.into_iter().filter(|(_, on)| *on).map(|(mode, _)| mode).collect()
}

/// Quit, or gone to the user's own editor and back, it leaves the terminal as it was.
#[cfg(unix)]
#[test]
fn the_terminal_is_as_it_was_after_an_editor_and_after_quitting() {
    use std::{io::Write, os::unix::fs::PermissionsExt};
    let repo = Repo::new();
    let item = repo.task("T00001");
    let outside = tempfile::tempdir().unwrap();
    let (seen, editor) = (outside.path().join("seen"), outside.path().join("editor"));
    // It has the terminal as a program started from the shell would.
    let notes = outside.path().join("in-editor");
    std::fs::write(
        &editor,
        format!(
            "#!/bin/sh\nstty -a > '{}'\necho 'Added outside.' >> \"$1\"\n",
            notes.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut script = repo
        .in_noted_terminal(&["tui"])
        .env("TERM", "xterm-256color")
        .env("VISUAL", &editor)
        .stdin(Stdio::piped())
        .stdout(std::fs::File::create(&seen).unwrap())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut screen = Screen {
        seen,
        keys: script.stdin.take().unwrap(),
        answered: 0,
    };
    screen.wait_for("T00001");
    // The outline, on its one item, and out to the editor.
    screen.keys.write_all(b"3").unwrap();
    thread::sleep(Duration::from_millis(500));
    screen.keys.write_all(b"E").unwrap();
    let start = Instant::now();
    let taken = |screen: &Screen| screen.shown().matches("\x1b[?1049h").count();
    while taken(&screen) < 2 || !repo.read(&item).contains("Added outside.") {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "it never came back from the editor"
        );
        screen.answer();
        thread::sleep(Duration::from_millis(50));
    }
    let shown = screen.shown();
    let (before, _) = shown.rsplit_once("\x1b[?1049h").unwrap();
    assert_eq!(still_set(before), Vec::<String>::new(), "while the editor had it");
    // It's drawn again, what hasn't changed too, and takes keys.
    let start = Instant::now();
    while !screen
        .shown()
        .rsplit_once("\x1b[?1049h")
        .unwrap()
        .1
        .contains("Decisions")
    {
        assert!(start.elapsed() < Duration::from_secs(60), "it wasn't drawn again");
        screen.answer();
        thread::sleep(Duration::from_millis(50));
    }
    screen.keys.write_all(b"q").unwrap();
    let start = Instant::now();
    while script.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "it didn't quit");
        screen.answer();
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(still_set(&screen.shown()), Vec::<String>::new(), "after quitting");
    let settings = |place: &std::path::Path| std::fs::read_to_string(place).unwrap();
    let before = settings(&repo.path("before"));
    assert!(before.contains(" echo") && before.contains(" icanon"), "{before}");
    assert_eq!(settings(&notes), before, "in the editor");
    assert_eq!(settings(&repo.path("after")), before, "after quitting");
}
