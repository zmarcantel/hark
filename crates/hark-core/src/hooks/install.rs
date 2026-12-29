//! Putting hark's part in a repository's git hooks, and taking it out.

use std::{
    borrow::Cow,
    env, fs,
    path::{Path, PathBuf},
};

use super::{HookError, Result, check_place, is_link, read_text, write_text};
use crate::{
    NAME,
    format::docs::resolved,
    format::place::{ARCHIVE, TASKS},
    git,
    people::PEOPLE_FILE,
    storage::files,
    storage::platform,
    teams::TEAMS_FILE,
};
use strum::{EnumString, IntoStaticStr, VariantArray, VariantNames};

const BLOCK_START: &str = concat!("# >>> ", crate::name!(), " >>>");
const BLOCK_END: &str = concat!("# <<< ", crate::name!(), " <<<");
const SHEBANG: &str = "#!/bin/sh";

/// Which version wrote a part, so that an older one, as another copy on the same machine may be, doesn't take it for out
/// of date.
const BY: &str = concat!("# ", crate::name!(), " ");
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A git hook hark has a part in, by its file's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, IntoStaticStr, EnumString, VariantArray, VariantNames)]
#[strum(serialize_all = "kebab-case")]
enum Kind {
    PrepareCommitMsg,
    CommitMsg,
    PostCommit,
    PostMerge,
    PostRewrite,
    PostCheckout,
    PrePush,
}

words!(Kind: ALL);

impl Kind {
    fn name(self) -> &'static str {
        self.word()
    }

    /// What it runs, in shell, with the program in `$hark_bin`.
    fn call(self) -> String {
        // After git changes many files at once, bring the plan's store up to date in the background, so
        // the next command finds it so: detached, quiet, and gone from git's way at once.
        const INDEX: &str = r#"(nohup "$hark_bin" index --quiet >/dev/null 2>&1 &)"#;
        match self {
            // 127 is the shell's "not found". Like the program missing, that's no reason to refuse the
            // commit. A message without a trailer, with nothing of the plan staged, has nothing to
            // check: say so here, without starting anything. Its first line is never one, though
            // `fix: typo` looks it; but one with an id is told of.
            //
            // Before that, note what the commit is made on, by the process that makes it. It's how post-commit knows
            // which one it's for, when others are made in the same working tree.
            Kind::CommitMsg => format!(
                r#"{{ read -r hark_dir; read -r hark_on; }} <<END
$(git rev-parse --git-dir HEAD 2>/dev/null)
END
hark_note=$hark_dir/hark-commit.$PPID
case "$hark_on" in ""|HEAD) rm -f "$hark_note" ;; *) echo "$hark_on" > "$hark_note" ;; esac
if sed 1d "$1" | grep -qE '^[A-Za-z][A-Za-z0-9-]*[[:space:]]*:' ||
   sed 1q "$1" | grep -qE '^[A-Za-z][A-Za-z0-9-]*[[:space:]]*:.*[A-Za-z]-?[0-9]' ||
   git diff --cached --name-only | grep -qF '{plan}/'; then
"$hark_bin" hooks commit-msg "$1" || {{
  hark_status=$?
  [ "$hark_status" -eq 127 ] || {{ rm -f "$hark_note"; exit "$hark_status"; }}
  echo '{NAME}: could not start, so this commit was not checked' >&2
}}
fi"#,
                plan = super::PLAN_DIR
            ),
            // Commits a rebase replays already carry their plan changes; skip them. A cherry-pick can bring
            // an item whose id is taken, and git runs nothing else for it. Nor is anything started for one with
            // neither a trailer, a revert nor a second parent. Which commit
            // it's for is what git's own log says was made on the one that commit-msg noted. Someone else's may be the
            // last by now.
            Kind::PostCommit => {
                r#"{ read -r hark_dir; read -r hark_rebase; read -r hark_pick; read -r hark_log; } <<END
$(git rev-parse --git-dir --git-path rebase-merge --git-path CHERRY_PICK_HEAD --git-path logs/HEAD)
END
hark_note=$hark_dir/hark-commit.$PPID
hark_said=$(git log -1 --format="commit %H parents %P%n%B")
if [ -f "$hark_note" ]; then
  read -r hark_on < "$hark_note"
  rm -f "$hark_note"
  case "$hark_said" in *" parents $hark_on"*) ;; *)
    hark_commit=$(sed -n "s/^$hark_on \([0-9a-f]*\) .*/\1/p" "$hark_log" 2>/dev/null | tail -n 1)
    [ -z "$hark_commit" ] || hark_said=$(git log -1 --format="commit %H parents %P%n%B" "$hark_commit") ;;
  esac
fi
if [ -d "$hark_rebase" ]; then :
elif [ -f "$hark_pick" ]; then
"$hark_bin" hooks post-commit
elif printf '%s\n' "$hark_said" | sed 2d |
   grep -qE '^commit [^ ]+ parents [^ ]+ |^[A-Za-z][A-Za-z0-9-]*[[:space:]]*:|^This reverts commit '; then
hark_said=${hark_said#commit }
HARK_HOOK_FIRST=${hark_said%% *} "$hark_bin" hooks post-commit
fi"#
                .to_owned()
            }
            Kind::PostMerge => format!("\"$hark_bin\" hooks post-merge \"$1\"\n{INDEX}"),
            Kind::PostCheckout => INDEX.to_owned(),
            // Git lists the rewritten commits on stdin, which only one reader can have: keep a copy,
            // read it, then hand the same input to the rest of the hook. It's kept in the repository's own
            // directory, which can be written to even where a sandbox allows nothing else. If it can't be kept,
            // reading it here comes first: what's after this has no input then.
            Kind::PostRewrite => format!(
                r#"if hark_input=$(mktemp "$(git rev-parse --git-dir)/hark-input.XXXXXX" 2>/dev/null); then
  cat > "$hark_input"
  "$hark_bin" hooks post-rewrite "$1" < "$hark_input"
  exec < "$hark_input"
  rm -f "$hark_input"
else
  "$hark_bin" hooks post-rewrite "$1"
fi
{INDEX}"#
            ),
            // What's pushed comes on stdin too, and 127 is as for commit-msg.
            Kind::PrePush => format!(
                r#"if hark_input=$(mktemp "$(git rev-parse --git-dir)/hark-input.XXXXXX" 2>/dev/null); then
  cat > "$hark_input"
  "$hark_bin" hooks pre-push < "$hark_input"
  hark_status=$?
  exec < "$hark_input"
  rm -f "$hark_input"
else
  "$hark_bin" hooks pre-push
  hark_status=$?
fi
case "$hark_status" in
  0) ;;
  127) echo '{NAME}: could not start, so what you push was not checked' >&2 ;;
  *) exit "$hark_status" ;;
esac"#
            ),
            // Only a message written in the editor gets the template: decided here, so `-m` commits and
            // every commit a rebase replays start nothing.
            Kind::PrepareCommitMsg => {
                r#"case "$2" in ""|template) "$hark_bin" hooks prepare-commit-msg "$1" "$2" "$3" || true ;; esac"#
                    .to_owned()
            }
        }
    }

    /// Hark's part of the hook, with or without something before it.
    fn block(self, program: Option<&Path>, is_after: bool) -> String {
        // What came before this may have refused, and a hook ends as its last command does: end as that did.
        let theirs = if is_after { "$?" } else { "0" };
        // With no program, the hook says so and does nothing (`true`), rather than refusing every commit.
        let find = format!(
            r#"{}
[ -x "$hark_bin" ] || {{
  echo '{NAME}: not found, so its git hooks do nothing: run `{NAME} hooks install` again' >&2
  hark_bin=true
}}"#,
            found(program)
        );
        let call = self.call();
        format!(
            "{BLOCK_START}\n# Added by `{NAME} hooks install`; `{NAME} hooks uninstall` removes it.\n{BY}{VERSION}\nhark_theirs={theirs}\n{find}\n{call}\nPATH=$hark_path\n(exit \"$hark_theirs\")\n{BLOCK_END}\n"
        )
    }
}

/// Where the program is, in `$hark_bin`, and a PATH that's safe to go by.
fn found(program: Option<&Path>) -> String {
    // While this runs, PATH has only the whole paths in it: with `.` there, a clone's own `grep` or
    // `git` would be run, or a program of this name. Only what's built into every shell does that.
    // The program is the one at the path it was installed at, else whatever is on PATH when the hook
    // runs: an install's path can go away, as a plugin's does when it updates. With neither, the hook
    // says so and does nothing (`true`), rather than refusing every commit. `command -v` won't do to find
    // it: ksh's puts quotes around a path with a space in it.
    let program = program.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    format!(
        r#"hark_bin={}
hark_path=${{PATH-}}
hark_rest=$hark_path:
PATH=
while [ -n "$hark_rest" ]; do
  hark_dir=${{hark_rest%%:*}}
  hark_rest=${{hark_rest#*:}}
  case "$hark_dir" in /*)
    PATH="${{PATH}}${{PATH:+:}}$hark_dir"
    if [ ! -x "$hark_bin" ] && [ -f "$hark_dir/{NAME}" ]; then hark_bin=$hark_dir/{NAME}; fi ;;
  esac
done
PATH=${{PATH:-/usr/bin:/bin}}"#,
        quoted(&program)
    )
}

/// What `hooks merge-item` ends with. None is 1, which is what any error ends with.
pub(super) const MERGED: u8 = 0;
pub(super) const MARKED: u8 = 4;
pub(super) const NOT_AN_ITEM: u8 = 3;

/// The setting that says how to merge an item, and the files it's for. They're the clone's own, as hooks are:
/// git runs nothing that a repository brought.
const DRIVER: &str = concat!("merge.", crate::name!());

/// What git runs to merge an item. Whatever else happens, as when the program isn't there any more, git's own
/// way of merging a file does it: one that's said to be merged and isn't would lose a side's work.
fn driver(program: Option<&Path>) -> String {
    let run = format!(
        r#"{}
if [ -x "$hark_bin" ]; then
  "$hark_bin" hooks merge-item "$1" "$2" "$3" "$4" "$5" "$6"
  case $? in {MERGED}) return 0 ;; {MARKED}) return 1 ;; esac
fi
git merge-file --marker-size="$4" -L "$5" -L base -L "$6" "$2" "$1" "$3"
hark_status=$?
[ "$hark_status" -lt 128 ] || return "$hark_status"
[ "$hark_status" -eq 0 ]"#,
        found(program)
    );
    // It's a function, so that it can return. Git replaces what follows a %, in quotes of its own where it's
    // needed; an old one knows no %X and %Y.
    format!(
        "hark_merge() {{\n{}\n}}\nhark_merge %O %A %B %L %X %Y",
        run.replace('%', "%%")
    )
}

/// Where git looks up how to merge a file, before anything that's in the repository.
fn attributes(here: &Path) -> Result<PathBuf> {
    let found = PathBuf::from(git::output(Some(here), &["rev-parse", "--git-path", "info/attributes"])?.trim());
    Ok(if here == Path::new(".") {
        found
    } else {
        here.join(found)
    })
}

fn install_driver(here: &Path, program: Option<&Path>) -> Result<Installed> {
    let path = attributes(here)?;
    if is_link(&path) {
        return Ok(Installed {
            path,
            how: How::LeftOut("it's a link, which other repositories may use".to_owned()),
        });
    }
    let set =
        |key: &str, value: &str| git::output(Some(here), &["config", "--local", &format!("{DRIVER}.{key}"), value]);
    set("name", "items, people and teams of the plan, field by field")?;
    set("driver", &driver(program))?;
    let had = path.exists().then(|| read_text(&path)).transpose()?;
    let how = How::of(had.as_deref().filter(|had| !had.trim().is_empty()));
    let rest = without_block(&had.unwrap_or_default());
    let rest = if rest.trim().is_empty() { String::new() } else { rest };
    write_text(&path, &(rest.clone() + &merged_files()))?;
    Ok(Installed { path, how })
}

/// The files that it's to merge, as git's attributes say it.
fn merged_files() -> String {
    let each = [TASKS, ARCHIVE]
        .map(|d| format!("/{}/{d}/**/*.md merge={NAME}\n", super::PLAN_DIR))
        .concat();
    let files = [PEOPLE_FILE, TEAMS_FILE].map(|f| format!("/{}/{f} merge={NAME}\n", super::PLAN_DIR));
    format!("{BLOCK_START}\n{each}{}{BLOCK_END}\n", files.concat())
}

fn uninstall_driver(here: &Path) -> Result<Option<String>> {
    git::run(Some(here), &["config", "--local", "--remove-section", DRIVER], None)?;
    let path = attributes(here)?;
    let Some(text) = path
        .exists()
        .then(|| read_text(&path))
        .transpose()?
        .filter(|t| t.contains(BLOCK_START))
    else {
        return Ok(None);
    };
    take_out(&path, &without_block(&text)).map(Some)
}

/// A word for a shell.
fn quoted(word: &str) -> Cow<'_, str> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&b);
    if !word.is_empty() && word.bytes().all(plain) {
        Cow::Borrowed(word)
    } else {
        Cow::Owned(format!("'{}'", word.replace('\'', r#"'"'"'"#)))
    }
}

/// The path to this program that a hook should keep. The one thing to change if it's installed some
/// other way: it must still be there after an upgrade. What's on PATH is, when it's this program, as a
/// package manager's link to the version it has now; otherwise, where this one is.
fn lasting_path() -> Option<PathBuf> {
    let this = env::current_exe().ok().map(|p| resolved(&p));
    let found = crate::storage::programs::on_path(NAME);
    match (&found, &this) {
        (Some(found), Some(this)) if resolved(found) != *this => Some(this.clone()),
        _ => found.or(this),
    }
}

/// Where the repository of a directory keeps its hooks.
fn hooks_dir(here: &Path) -> Result<PathBuf> {
    let ask = |args: &[&str]| git::output(Some(here), args).map(|out| PathBuf::from(out.trim()));
    let custom = ask(&["config", "--type=path", "--get", "core.hooksPath"]).unwrap_or_default();
    if !custom.as_os_str().is_empty() {
        let top = git::toplevel(here)?;
        let directory = top.join(custom);
        files::check_no_symlink(&top, &directory)?; // it can be one that came with the clone
        return Ok(directory);
    }
    let found = ask(&["rev-parse", "--git-path", "hooks"])?;
    Ok(if here == Path::new(".") {
        found
    } else {
        here.join(found)
    })
}

/// Why hark's part can't go in the hooks of a directory, if they're those of every repository on this machine or of this
/// person: each of them would run it, and taking it out of one would take it out of all.
fn everyones(here: &Path) -> Result<Option<String>> {
    let said = git::output(Some(here), &["config", "--show-scope", "--get", "core.hooksPath"]).unwrap_or_default();
    if !said.starts_with("global\t") && !said.starts_with("system\t") {
        return Ok(None);
    }
    let own = git::output(Some(here), &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    let own = Path::new(own.trim()).join("hooks");
    Ok(Some(format!(
        "your git settings have every repository use the hooks there (core.hooksPath). To give this clone its own instead: \
         git config --local core.hooksPath {}, then {NAME} hooks install",
        quoted(&own.to_string_lossy())
    )))
}

/// Whether hark's part is in any of the hooks of a directory.
fn has_ours(directory: &Path) -> bool {
    let holds = |hook: &Kind| read_text(&directory.join(hook.name())).is_ok_and(|text| text.contains(BLOCK_START));
    Kind::ALL.iter().any(holds)
}

/// Whether a script's first line says that a shell runs it.
fn is_shell(script: &str) -> bool {
    let Some(line) = script.lines().next().and_then(|l| l.strip_prefix("#!")) else {
        return false;
    };
    let mut words = line.split_whitespace().map(|w| w.rsplit('/').next().unwrap_or(w));
    let program = match words.next() {
        Some("env") => words.find(|w| *w != "-S"),
        other => other,
    };
    program.is_some_and(|p| ["sh", "bash", "dash", "zsh", "ksh"].contains(&p))
}

/// Why hark's part can't go in a hook that the repository tracks, as one under a `core.hooksPath` that came
/// with the clone: it's everyone's, and would take this machine's path to hark along.
fn tracked(here: &Path, path: &Path, hook: Kind) -> Option<String> {
    git::succeeds(
        Some(here),
        &["ls-files", "--error-unmatch", "--", &path.to_string_lossy()],
    )
    .then(|| {
        format!(
            "the repository tracks it, so it's everyone's; to share it, have it run: {NAME} hooks {}",
            hook.name()
        )
    })
}

/// Why hark's part can't go in this hook, if it can't.
fn unusable(path: &Path, hook: Kind) -> Option<String> {
    if is_link(path) {
        let to = fs::read_link(path).unwrap_or_default();
        return Some(format!(
            "it's a link to {}, which other repositories may use",
            to.display()
        ));
    }
    let found = fs::metadata(path).ok()?;
    if !platform::runnable(&found) {
        return Some(
            "there's a hook there that's turned off (not executable); remove it, or turn it on with chmod +x"
                .to_owned(),
        );
    }
    let text = match read_text(path) {
        Ok(text) => text,
        Err(why) => return Some(why.to_string()),
    };
    (!text.trim().is_empty() && !is_shell(&text)).then(|| {
        format!(
            "it isn't a shell script; have it run: {NAME} hooks {}, with the arguments git gives it",
            hook.name()
        )
    })
}

/// One hook, after an install.
#[derive(Debug)]
pub struct Installed {
    pub path: PathBuf,
    pub how: How,
}

#[derive(Debug, PartialEq, Eq)]
pub enum How {
    Created,
    Added,
    /// It had hark's part already.
    Updated,
    LeftOut(String),
}

impl How {
    /// By what the file held before.
    fn of(had: Option<&str>) -> How {
        match had {
            None => How::Created,
            Some(had) if had.contains(BLOCK_START) => How::Updated,
            Some(_) => How::Added,
        }
    }
}

impl Installed {
    pub fn is_left_out(&self) -> bool {
        matches!(self.how, How::LeftOut(_))
    }
}

impl std::fmt::Display for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: ", self.path.display())?;
        match &self.how {
            How::Created => f.write_str("created"),
            How::Added => f.write_str("added to what was there"),
            How::Updated => f.write_str("updated"),
            How::LeftOut(why) => write!(f, "NOT installed: {why}"),
        }
    }
}

/// Add hark's part to each hook of the repository that a directory is in. An existing hook is kept, and runs first, except in post-rewrite
/// and pre-push, where hark's part goes first so that it can pass git's input on to the rest, in post-commit and post-merge, so
/// that the rest sees the commit as it stays, and in a hook that ends itself, which nothing after it would survive. One that can't take a part
/// in shell is left alone, and said to be. Installing twice replaces hark's part rather than adding
/// it again.
pub fn install(here: &Path) -> Result<Vec<Installed>> {
    check_place(here)?;
    let directory = hooks_dir(here)?;
    let program = lasting_path();
    // What's there already, from before this was asked, is kept up to date.
    if let Some(why) = everyones(here)?.filter(|_| !has_ours(&directory)) {
        let left_out = Installed {
            path: directory,
            how: How::LeftOut(why),
        };
        return Ok(vec![left_out, install_driver(here, program.as_deref())?]);
    }
    files::create_dir_all(&directory).map_err(|source| HookError::File {
        path: directory.clone(),
        source,
    })?;
    let mut report = Vec::new();
    for &hook in Kind::ALL {
        let path = directory.join(hook.name());
        if let Some(why) = tracked(here, &path, hook).or_else(|| unusable(&path, hook)) {
            report.push(Installed {
                path,
                how: How::LeftOut(why),
            });
            continue;
        }
        let had = path.exists().then(|| read_text(&path)).transpose()?;
        let how = How::of(had.as_deref());
        let text = without_block(&had.unwrap_or_else(|| format!("{SHEBANG}\n")));
        let is_first = matches!(
            hook,
            Kind::PostCommit | Kind::PostMerge | Kind::PostRewrite | Kind::PrePush
        ) || ends_itself(&text);
        let is_after = !is_first && !matches!(text.trim(), "" | SHEBANG);
        let block = hook.block(program.as_deref(), is_after);
        let text = if is_first {
            let (shebang, rest) = text
                .split_once('\n')
                .filter(|(first, _)| first.starts_with("#!"))
                .unwrap_or((SHEBANG, &text));
            format!("{shebang}\n{block}{rest}")
        } else {
            text + &block
        };
        write_text(&path, &text)?;
        platform::make_runnable(&path).map_err(|source| HookError::File {
            path: path.clone(),
            source,
        })?;
        report.push(Installed { path, how });
    }
    report.push(install_driver(here, program.as_deref())?);
    Ok(report)
}

/// Whether a hook may end before its last line without refusing: by `exit`, by `exec`, or in a file that it reads in, as
/// husky's do. Where it's in doubt, it does: going first is safe either way.
fn ends_itself(hook: &str) -> bool {
    let is_break = |c: char| c.is_whitespace() || ";&|(){}`".contains(c);
    let refuses = |code: Option<&str>| {
        let code = code.and_then(|c| c.trim_matches(['"', '\'']).parse::<u8>().ok());
        code.is_some_and(|c| c != 0)
    };
    hook.lines().filter(|l| !l.trim_start().starts_with('#')).any(|line| {
        let words: Vec<&str> = line.split(is_break).filter(|w| !w.is_empty()).collect();
        let is_read_in = matches!(words.first(), Some(&("." | "source")));
        is_read_in
            || words.iter().enumerate().any(|(n, word)| match *word {
                "exec" => true,
                "exit" => !refuses(words.get(n + 1).copied()),
                _ => false,
            })
    })
}

/// Write what's left of a file without hark's part, or remove it if that's nothing.
fn take_out(path: &Path, left: &str) -> Result<String> {
    if matches!(left.trim(), "" | SHEBANG) {
        files::remove_own(path).map_err(|source| HookError::File {
            path: path.to_owned(),
            source,
        })?;
        return Ok(format!("{}: removed", path.display()));
    }
    write_text(path, left)?;
    Ok(format!("{}: {NAME}'s part removed; the rest is kept", path.display()))
}

/// Whether hark's part of `post-commit` is after a person's own, where versions before 0.6.1 put it.
pub(super) fn is_after_theirs() -> Result<bool> {
    let path = hooks_dir(Path::new("."))?.join(Kind::PostCommit.name());
    if !path.is_file() {
        return Ok(false);
    }
    let text = read_text(&path)?;
    let is_old = text.contains(BLOCK_START) && !text.contains(super::FIRST);
    Ok(is_old && !matches!(without_block(&text).trim(), "" | SHEBANG))
}

/// Whether a clone has hooks of hark's that aren't those this version would install. Where there are none, that's how
/// someone wants it, or they'd have to be told of it elsewhere. `root`: the plan's directory.
pub(crate) fn is_outdated(root: &Path) -> bool {
    let (Some(here), Some(common)) = (root.parent(), git::common_dir(root)) else {
        return false;
    };
    let keys = format!("^(core\\.hookspath|{}\\.driver)$", DRIVER.replace('.', "\\."));
    let settings = git::output(Some(here), &["config", "-z", "--get-regexp", &keys]).unwrap_or_default();
    let set = |key: &str| {
        settings
            .split('\0')
            .rev()
            .find_map(|s| s.strip_prefix(key)?.strip_prefix('\n'))
    };
    let directory = match set("core.hookspath") {
        Some(_) => hooks_dir(here).ok(),
        None => Some(common.join("hooks")),
    };
    let Some(directory) = directory else {
        return false;
    };
    let part_of = |path: &Path| part(&read_text(path).unwrap_or_default()).map(str::to_owned);
    let hooks: Vec<(Kind, Option<String>)> = Kind::ALL
        .iter()
        .map(|hook| (*hook, part_of(&directory.join(hook.name()))))
        .collect();
    if hooks.iter().all(|(_, part)| part.is_none()) || hooks.iter().flat_map(|(_, part)| part).any(|p| is_newer(p)) {
        return false;
    }
    let differs = hooks.iter().any(|(hook, there)| match there {
        Some(there) => as_any(there) != as_any(&hook.block(None, false)),
        // One that's new since, unless it's one that hark's part can't go in.
        None => {
            let path = directory.join(hook.name());
            tracked(here, &path, *hook).or_else(|| unusable(&path, *hook)).is_none()
        }
    });
    let attributes = common.join("info/attributes");
    differs
        || !is_link(&attributes)
            && (set(&format!("{DRIVER}.driver")).map(as_any) != Some(as_any(&driver(None)))
                || part_of(&attributes) != part(&merged_files()).map(str::to_owned))
}

/// Hark's part of a file, if it has one.
fn part(text: &str) -> Option<&str> {
    Some(text.split_once(BLOCK_START)?.1.split_once(BLOCK_END)?.0)
}

/// Whether a later version than this wrote a part. Those before 0.7.0 didn't say.
fn is_newer(part: &str) -> bool {
    let numbers = |version: &str| -> Vec<u32> {
        let digits = version.split(['.', '-', '+']).map_while(|n| n.parse().ok());
        digits.collect()
    };
    let by = part.lines().find_map(|l| l.strip_prefix(BY));
    by.is_some_and(|by| numbers(by) > numbers(VERSION))
}

/// A part, without what depends on where it was put and by which copy of hark.
fn as_any(part: &str) -> String {
    let part = part.trim().strip_prefix(BLOCK_START).unwrap_or(part.trim());
    let part = part.strip_suffix(BLOCK_END).unwrap_or(part);
    // Of the lines that say where the program is, the first is what differs.
    let mut place = false;
    let is_shared = |line: &&str| {
        let is_place = line.starts_with("hark_bin=") && !std::mem::replace(&mut place, true);
        !is_place && !line.starts_with(BY) && !line.starts_with("hark_theirs=")
    };
    let lines: Vec<&str> = part.trim().lines().filter(is_shared).collect();
    lines.join("\n")
}

/// Take hark's part out of every hook, and say what was done.
pub fn uninstall(here: &Path) -> Result<Vec<String>> {
    let directory = hooks_dir(here)?;
    let mut report = Vec::new();
    for &hook in Kind::ALL {
        let path = directory.join(hook.name());
        let Some(text) = path
            .exists()
            .then(|| read_text(&path))
            .transpose()?
            .filter(|t| t.contains(BLOCK_START))
        else {
            continue;
        };
        report.push(take_out(&path, &without_block(&text))?);
    }
    report.extend(uninstall_driver(here)?);
    Ok(report)
}

/// A hook without hark's part, ending with one line end.
fn without_block(hook: &str) -> String {
    let mut out = String::with_capacity(hook.len());
    let mut rest = hook;
    while let Some((before, after)) = rest
        .split_once(BLOCK_START)
        .and_then(|(before, inside)| Some((before, inside.split_once(BLOCK_END)?.1)))
    {
        out.push_str(before.strip_suffix('\n').unwrap_or(before));
        out.push('\n');
        rest = after.strip_prefix('\n').unwrap_or(after);
    }
    out.push_str(rest);
    out.truncate(out.trim_end_matches('\n').len());
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_comes_out_as_it_went_in() {
        let hook = "#!/bin/sh\necho hi\n";
        let with = format!("{hook}{}", Kind::PostCommit.block(None, true));
        assert_eq!(without_block(&with), hook);
        let first = format!("#!/bin/sh\n{}echo hi\n", Kind::PostRewrite.block(None, false));
        assert_eq!(without_block(&first), hook);
        assert_eq!(without_block(hook), hook);
    }

    #[test]
    fn a_hook_that_may_end_early_is_known() {
        for yes in [
            "exit 0",
            "exit",
            "    exec tool \"$@\"",
            "[ -n \"$CI\" ] && exit 0",
            "if true; then exit \"$code\"; fi",
            "\tcase $1 in x) exit;; esac",
            ". \"$(dirname \"$0\")/h\"",
            "source lib.sh",
        ] {
            assert!(ends_itself(&format!("#!/bin/sh\n{yes}\necho hi\n")), "{yes}");
        }
        for no in [
            "grep -q x \"$1\" || exit 1",
            "# exit 0",
            "docker compose exec_it",
            "exits=1",
            "npx commitlint --edit \"$1\"",
            "./check.sh",
        ] {
            assert!(!ends_itself(&format!("#!/bin/sh\n{no}\n")), "{no}");
        }
    }

    #[test]
    fn shells_are_known_by_the_first_line() {
        for yes in [
            "#!/bin/sh",
            "#! /usr/bin/env bash",
            "#!/usr/bin/env -S zsh -e",
            "#!/bin/dash -e\n",
        ] {
            assert!(is_shell(yes), "{yes}");
        }
        for no in [
            "",
            "echo",
            "#!/usr/bin/env python3",
            "#!/usr/bin/shfmt",
            "#!/usr/bin/env",
        ] {
            assert!(!is_shell(no), "{no}");
        }
    }

    #[test]
    fn words_are_quoted_for_the_shell() {
        assert_eq!(quoted("/usr/bin/x"), "/usr/bin/x");
        assert_eq!(quoted("/a b/it's"), r#"'/a b/it'"'"'s'"#);
        assert_eq!(quoted(""), "''");
    }
}
