//! A repository with a plan, and the program, for the tests that run it whole.
#![allow(
    clippy::disallowed_methods,
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use tempfile::TempDir;

/// What the hooks say when a trailer's change couldn't be put in the commit.
const UNAMENDED: &str = "amending the commit failed";

pub struct Repo {
    pub dir: TempDir,
}

/// What a command did: how it exited, and all it said on one line.
#[derive(Debug)]
pub struct Did {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Did {
    pub fn fine(self) -> Did {
        assert_eq!(self.code, 0, "{self:?}");
        self
    }

    pub fn refused(self) -> Did {
        assert_eq!(self.code, 1, "{self:?}");
        self
    }
}

impl From<Output> for Did {
    fn from(done: Output) -> Did {
        let text = |data: Vec<u8>| String::from_utf8_lossy(&data).into_owned();
        let did = Did {
            code: done.status.code().unwrap_or(-1),
            out: text(done.stdout),
            err: text(done.stderr),
        };
        // Git takes no notice of how a hook ends once the commit, merge, or rebase is made.
        assert!(!did.err.contains("panicked at"), "{did:?}");
        did
    }
}

impl Repo {
    pub fn new() -> Repo {
        let repo = Repo {
            dir: TempDir::new().unwrap(),
        };
        fs::create_dir_all(repo.plan().join("tasks")).unwrap();
        // So that a test knows what a new item's file is called.
        fs::write(repo.plan().join("config.yml"), "random_length: 0\n").unwrap();
        fs::write(
            repo.dir.path().join("gitconfig"),
            "[user]\n\tname = Ana\n\temail = ana@example.com\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        repo
    }

    /// With git, and everything committed.
    pub fn with_git() -> Repo {
        let repo = Repo::new();
        repo.git(&["init", "-q"]);
        fs::write(repo.path(".gitignore"), "gitconfig\n").unwrap();
        repo
    }

    pub fn plan(&self) -> PathBuf {
        self.path(".plan")
    }

    pub fn path(&self, place: &str) -> PathBuf {
        self.dir.path().join(place)
    }

    pub fn write(&self, place: &str, text: &str) {
        let path = self.path(place);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn read(&self, place: &str) -> String {
        fs::read_to_string(self.path(place)).unwrap()
    }

    /// An item: `T00003`, its frontmatter after the id, and its body after the heading.
    pub fn item(&self, id: &str, front: &str, body: &str) -> String {
        let title = front
            .lines()
            .find_map(|l| l.strip_prefix("title: "))
            .unwrap_or_default();
        let number = u64::from_str_radix(id.rsplit(['T', '-']).next().unwrap(), 16).unwrap();
        let bucket = format!("{:03X}", number >> 8);
        let place = format!(".plan/tasks/{bucket}/{id}-x.md");
        self.write(
            &place,
            &format!("---\nid: {id}\n{front}\n---\n\n# {id}: {title}\n{body}"),
        );
        place
    }

    pub fn task(&self, id: &str) -> String {
        self.item(id, &format!("title: Item {id}\nkind: task\nstatus: todo"), "")
    }

    /// An item as `new` makes it in a clone that doesn't know of the others here, so that its id can be taken.
    pub fn made(&self, id: &str, title: &str, more: &str) -> String {
        let name = format!("{id}-{}.md", title.to_lowercase().replace(' ', "-"));
        let place = format!(".plan/tasks/000/{name}");
        let kind = if more.contains("kind:") { "" } else { "kind: task\n" };
        self.write(
            &place,
            &format!("---\nid: {id}\ntitle: {title}\n{kind}status: todo\n{more}---\n\n# {id}: {title}\n"),
        );
        place
    }

    pub fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        // Not what whoever runs the tests has: what git says, and what opens an item, go by these. Their time zone is
        // left, as a test asks the clock what day it is too, and has to get the same answer.
        command.env("LC_ALL", "C");
        for name in ["LANG", "LANGUAGE", "EDITOR", "VISUAL", "PAGER"] {
            command.env_remove(name);
        }
        for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("GIT_") || n.starts_with("HARK_")) {
            command.env_remove(name);
        }
        command
            .current_dir(self.dir.path())
            .env("HARK_CONFIG", "")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("HOME", self.dir.path())
            .env_remove("XDG_CONFIG_HOME")
            .stdin(Stdio::null());
        command
    }

    pub fn hark(&self, args: &[&str]) -> Command {
        let mut command = self.command(env!("CARGO_BIN_EXE_hark"));
        command.args(args);
        command
    }

    /// The same in a terminal of its own, of the size that COLUMNS and LINES say, else 200 columns and 50 rows: one
    /// that `script` makes has no size, and a screen drawn on it is nothing. Bash, which `script` runs it with on
    /// Linux, sets COLUMNS to the terminal's width after `stty`, so the two have to agree.
    pub fn in_terminal(&self, args: &[&str]) -> Command {
        // exec, so that what runs under `script` is hark itself.
        self.under_script("exec", args, "")
    }

    /// The same, started by a shell that takes no notice when the terminal goes, and so keeps it from being taken
    /// away: as `login` does in macOS's `screen`.
    pub fn in_kept_terminal(&self, args: &[&str]) -> Command {
        self.under_script("trap '' HUP;", args, "")
    }

    /// The same, noting how the terminal was set in `before`, and once hark has ended, in `after`.
    pub fn in_noted_terminal(&self, args: &[&str]) -> Command {
        self.under_script("stty -a > before;", args, "code=$?; stty -a > after; (exit $code);")
    }

    fn under_script(&self, how: &str, args: &[&str], then: &str) -> Command {
        let mut command = self.command("script");
        let hark = env!("CARGO_BIN_EXE_hark");
        let quoted = |word: &&str| format!("'{}'", word.replace('\'', r"'\''"));
        let words: Vec<String> = [&[hark], args].concat().iter().map(quoted).collect();
        // Something after it, or a shell may run the last command in its own place.
        let line = format!(
            "stty rows \"${{LINES:-50}}\" cols \"${{COLUMNS:-200}}\" && {how} {}; {then} exit $?",
            words.join(" ")
        );
        if cfg!(target_os = "linux") {
            command.args(["-q", "-e", "-c", &line, "/dev/null"]);
        } else {
            command.args(["-q", "/dev/null", "sh", "-c", &line]);
        }
        command
    }

    pub fn run(&self, args: &[&str]) -> Did {
        self.hark(args).output().unwrap().into()
    }

    /// How long the processor was at it, which other work on the machine doesn't change as it does the clock.
    pub fn work(&self, args: &[&str]) -> (Did, f64) {
        let mut shell = self.command("sh");
        shell
            .args([
                "-c",
                "\"$0\" \"$@\"; code=$?; times > times; exit $code",
                env!("CARGO_BIN_EXE_hark"),
            ])
            .args(args);
        let did = shell.output().unwrap().into();
        let seconds = |t: &str| {
            t.trim_end_matches('s')
                .split_once('m')
                .map(|(m, s)| m.parse::<f64>().unwrap() * 60.0 + s.parse::<f64>().unwrap())
        };
        (
            did,
            self.read("times")
                .lines()
                .nth(1)
                .unwrap()
                .split(' ')
                .map(|t| seconds(t).unwrap())
                .sum(),
        )
    }

    pub fn given(&self, args: &[&str], text: &str) -> Did {
        let mut running = self
            .hark(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // One that's refused may be gone before it reads any.
        match running.stdin.take().unwrap().write_all(text.as_bytes()) {
            Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => panic!("{e}"),
            _ => {}
        }
        running.wait_with_output().unwrap().into()
    }

    pub fn git(&self, args: &[&str]) -> Did {
        let did: Did = self.command("git").args(args).output().unwrap().into();
        assert_eq!(did.code, 0, "git {args:?}: {did:?}");
        assert!(!did.err.contains(UNAMENDED), "git {args:?}: {did:?}");
        did
    }

    pub fn commit(&self, message: &str) -> Did {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message])
    }

    /// Every file in the plan, and what it holds.
    pub fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn under(directory: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            for entry in fs::read_dir(directory).unwrap().map(|e| e.unwrap().path()) {
                if entry.is_dir() {
                    under(&entry, out)
                } else {
                    out.push((entry.clone(), fs::read(&entry).unwrap()))
                }
            }
        }
        let mut out = Vec::new();
        under(&self.plan(), &mut out);
        out.sort();
        out
    }
}
