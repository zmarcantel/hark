//! Everything that hark writes to a disk, and reading a plan's files.
//!
//! A clone brings along whatever symlinks its author made, and following one would let a repository have
//! its text written over a file of yours. So nothing is written through a symlink that a repository could
//! hold. In a plan nothing needs one, so there each is an error, and none is read through either.
//!
//! Nothing outside this crate may write: the workspace's `clippy.toml` disallows the functions that do, and only
//! this crate has one of its own.
use std::{
    env,
    fs::{self, File},
    io,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use thiserror::Error;

use crate::platform;

pub const SYMLINK: &str = concat!(
    "is a symlink, which ",
    crate::name!(),
    " won't follow: put the file itself there"
);

#[derive(Debug, Error)]
pub enum FileError {
    #[error("{0} {SYMLINK}")]
    Linked(PathBuf),
    #[error("{0} is a symlink in the repository, and it could lead anywhere, so nothing is written through it")]
    Leads(PathBuf),
    #[error("{0} is a symlink, and nothing is written through one: name the file it leads to")]
    Points(PathBuf),
    #[error("{0} isn't in the plan")]
    Outside(PathBuf),
    #[error("{0} {NOT_PLAIN}")]
    NotPlain(PathBuf),
    #[error("{path} {why}", path = .0.display(), why = too_long())]
    TooLong(PathBuf),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

impl FileError {
    /// What went wrong, for where the file has been named already.
    pub fn reason(&self) -> String {
        match self {
            FileError::Io { source, .. } => source.to_string(),
            FileError::NotPlain(_) => NOT_PLAIN.to_owned(),
            FileError::TooLong(_) => too_long(),
            other => other.to_string(),
        }
    }
}

const NOT_PLAIN: &str = "isn't a plain file, so it isn't read";

fn too_long() -> String {
    format!(
        "is over {} MB, too long for a plan's file, so it isn't read",
        LONGEST >> 20
    )
}

pub fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink())
}

/// The plan's directory, if it's a symlink, or those directly in it: its settings, its people, its
/// README, tasks/ and archive/. Loading looks at what's in tasks/ and archive/ as it lists them.
pub fn symlinks(root: &Path) -> Vec<PathBuf> {
    if is_symlink(root) {
        return vec![root.to_owned()];
    }
    let mut out: Vec<PathBuf> = fs::read_dir(root)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// An error if reaching `path` from the plan's directory, or the directory itself, goes through a
/// symlink.
fn check_own(root: &Path, path: &Path) -> Result<(), FileError> {
    let inside = path
        .strip_prefix(root)
        .map_err(|_| FileError::Outside(path.to_owned()))?;
    let mut at = root.to_owned();
    if is_symlink(&at) {
        return Err(FileError::Linked(at));
    }
    for part in inside.components() {
        if !matches!(part, std::path::Component::Normal(_)) {
            return Err(FileError::Outside(path.to_owned()));
        }
        at.push(part);
        if is_symlink(&at) {
            return Err(FileError::Linked(at));
        }
    }
    Ok(())
}

/// More than any file of a plan holds: a novel is half of it.
pub const LONGEST: u64 = 1 << 20;

/// A file's bytes, or None if it isn't there.
///
/// Only a plain file, no longer than anyone writes: one that's a pipe would never end, and a repository can
/// hold one of hundreds of megabytes in a few.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>, FileError> {
    match fs::metadata(path) {
        Ok(found) if !found.is_file() && !found.is_dir() => {
            return Err(FileError::NotPlain(path.to_owned()));
        }
        Ok(found) if found.is_file() && found.len() > LONGEST => {
            return Err(FileError::TooLong(path.to_owned()));
        }
        _ => {}
    }
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(source) => Err(FileError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

/// The same for a file further inside the plan than its settings, which nothing has looked at yet: an error if it's
/// reached through a symlink, as what's behind one isn't the plan's.
pub fn read_own(root: &Path, path: &Path) -> Result<Option<Vec<u8>>, FileError> {
    check_own(root, path)?;
    read(path)
}

/// Give a plan's file these bytes, all of them or none.
pub fn write(root: &Path, path: &Path, data: &[u8]) -> Result<(), FileError> {
    check_own(root, path)?;
    let failed = |source| FileError::Io {
        path: path.to_owned(),
        source,
    };
    let directory = path.parent().ok_or_else(|| FileError::Outside(path.to_owned()))?;
    fs::create_dir_all(directory).map_err(failed)?; // a new item may be the first in its bucket
    replace(directory, path, data, true).map_err(failed)
}

/// Written beside the target, so that replacing it is one step, under a name nobody can know
/// beforehand, with a dot first, so that loading skips it and a crash never leaves a bad item behind.
/// One that's to last is on its way to the disk before it has its name, so that a power cut can't leave the
/// name with nothing under it. A cache isn't worth the wait.
fn replace(directory: &Path, path: &Path, data: &[u8], lasting: bool) -> io::Result<()> {
    let existing = fs::symlink_metadata(path)
        .ok()
        .filter(|found| !found.is_symlink())
        .map(|found| found.permissions());
    let mut builder = tempfile::Builder::new();
    builder.prefix(UNDER_WAY.0).suffix(UNDER_WAY.1);
    if let Some(permissions) = existing.clone().or_else(platform::new_file_permissions) {
        builder.permissions(permissions); // less the umask, as for any new file
    }
    let mut file = builder.tempfile_in(directory)?;
    file.write_all(data)?;
    if let Some(permissions) = existing {
        file.as_file().set_permissions(permissions)?;
    }
    if lasting {
        platform::hand_over(file.as_file())?;
    }
    file.persist(path)?;
    Ok(())
}

/// How the name of a file being written starts and ends.
const UNDER_WAY: (&str, &str) = (concat!(".", crate::name!(), "-"), ".tmp");

/// What nothing but a change under way is called: a file being written, or the journal.
pub const PASSING: &str = concat!(".", crate::name!(), "-*");

/// Take away what writes that were stopped left in a directory. Only while nothing else writes there.
pub fn remove_unfinished(directory: &Path) {
    let left = |e: &fs::DirEntry| {
        e.file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(UNDER_WAY.0) && n.ends_with(UNDER_WAY.1))
    };
    for entry in fs::read_dir(directory).into_iter().flatten().flatten().filter(left) {
        let _ = fs::remove_file(entry.path());
    }
}

/// Replace a file of hark's own or of git's, in one step, making its directory if need be.
pub fn write_own(path: &Path, data: &[u8]) -> io::Result<()> {
    let directory = path.parent().ok_or_else(|| io::Error::other("no directory"))?;
    fs::create_dir_all(directory)?;
    replace(directory, path, data, false)
}

/// Give the file that someone named this data, in one step. It may be anywhere, but the way to it may
/// not go through a symlink that's in the repository at `top`: see `check_no_symlink`.
pub fn write_output(top: &Path, path: &Path, data: &[u8]) -> Result<(), FileError> {
    let failed = |source| FileError::Io {
        path: path.to_owned(),
        source,
    };
    check_no_symlink(top, path)?;
    match fs::metadata(path) {
        // A terminal, a pipe: there's nothing to replace, and it's to stay.
        Ok(found) if !found.is_file() && !found.is_dir() => fs::write(path, data).map_err(failed),
        // Even one of the user's own, which could lead anywhere they meant: a file of theirs is replaced, not
        // written into.
        _ if is_symlink(path) => Err(if in_repository(top, path) {
            FileError::Leads(path.to_owned())
        } else {
            FileError::Points(path.to_owned())
        }),
        _ => replace(
            path.parent()
                .filter(|d| !d.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
            path,
            data,
            true,
        )
        .map_err(failed),
    }
}

/// Whether `path` is in the repository at `top`, by where its directory really is.
fn in_repository(top: &Path, path: &Path) -> bool {
    let directory = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    match (fs::canonicalize(top), fs::canonicalize(directory)) {
        (Ok(top), Ok(directory)) => directory.starts_with(top),
        _ => true, // what can't be told is taken as the more careful of the two
    }
}

/// An error if a symlink in the repository at `top` is on the way to `path`. One above the repository, or
/// elsewhere, is the user's own, like macOS's `/tmp`.
pub fn check_no_symlink(top: &Path, path: &Path) -> Result<(), FileError> {
    let failed = |source| FileError::Io {
        path: path.to_owned(),
        source,
    };
    let top = fs::canonicalize(top).map_err(failed)?;
    let mut at = env::current_dir().map_err(failed)?;
    for part in path.components() {
        match part {
            // What the system makes of `..`: the directory above wherever this has led.
            std::path::Component::ParentDir => {
                at = fs::canonicalize(&at).unwrap_or(at);
                at.pop();
            }
            part => {
                let directory = fs::canonicalize(&at);
                at.push(part);
                if is_symlink(&at) && directory.is_ok_and(|d| d.starts_with(&top)) {
                    return Err(FileError::Leads(at));
                }
            }
        }
    }
    Ok(())
}

/// Write a file that isn't there yet, and nothing if it is.
pub fn create_new(path: &Path, data: &[u8]) -> io::Result<()> {
    File::create_new(path)?.write_all(data)
}

/// A file to lock, whose content is nothing.
pub fn open_lock(path: &Path) -> io::Result<File> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    File::create(path)
}

pub fn create_dir_all(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

/// Take a directory away if it's empty.
pub fn remove_dir_if_empty(path: &Path) {
    let _ = fs::remove_dir(path); // which fails unless it is
}

/// Take away a file of hark's own or of git's. A symlink goes itself, not what it leads to.
pub fn remove_own(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

/// A directory of our own in the system's temporary one, that nobody else can write in. It goes when this
/// does.
#[derive(Debug)]
pub struct Scratch(tempfile::TempDir);

impl Scratch {
    pub fn new() -> Result<Scratch, FileError> {
        tempfile::tempdir().map(Scratch).map_err(|source| FileError::Io {
            path: env::temp_dir(),
            source,
        })
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    /// Write a file in it, and say where that is.
    pub fn write(&self, name: &str, data: &[u8]) -> Result<PathBuf, FileError> {
        let path = self.path().join(name);
        match fs::write(&path, data) {
            Ok(()) => Ok(path),
            Err(source) => Err(FileError::Io { path, source }),
        }
    }
}

/// A new file in the system's temporary directory that stays until it's removed, for a person to write in.
pub fn keep_scratch(prefix: &str, suffix: &str, data: &[u8]) -> io::Result<PathBuf> {
    let (mut file, path) = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile()?
        .keep()
        .map_err(|e| e.error)?;
    file.write_all(data)?;
    Ok(path)
}

/// While this lives, ctrl+c and a polite kill wait: a change to several files is either all made or
/// not begun. It takes milliseconds, and then the signal does what it would have done, unless
/// [`stops_on_signals_itself`] was said.
pub struct Uninterrupted {
    switches: Option<&'static Switches>,
}

struct Switches {
    may_stop: Arc<AtomicBool>,
    asked: Arc<AtomicUsize>,
}

static STOPS_ITSELF: AtomicBool = AtomicBool::new(false);

/// For a program that has its own way to stop on ctrl+c or a polite kill, such as putting the terminal
/// back first: a save still holds the signal off until it's done, but leaves the stopping to the program,
/// which would otherwise end at once, after the save, without doing what it meant to.
pub fn stops_on_signals_itself() {
    STOPS_ITSELF.store(true, Ordering::SeqCst);
}

impl Uninterrupted {
    pub fn begin() -> Uninterrupted {
        static SWITCHES: OnceLock<Option<Switches>> = OnceLock::new();
        let switches = SWITCHES.get_or_init(|| Switches::set_up().ok()).as_ref();
        if let Some(switches) = switches {
            switches.may_stop.store(false, Ordering::SeqCst);
        }
        Uninterrupted { switches }
    }
}

impl Drop for Uninterrupted {
    fn drop(&mut self) {
        let Some(switches) = self.switches else {
            return;
        };
        if STOPS_ITSELF.load(Ordering::SeqCst) {
            // The program's own handler heard it too, and stops when this returns.
            switches.asked.store(0, Ordering::SeqCst);
            return;
        }
        switches.may_stop.store(true, Ordering::SeqCst);
        if let Ok(signal @ 1..) = i32::try_from(switches.asked.swap(0, Ordering::SeqCst)) {
            // Only fails for a signal that can't be caught, which none of these is.
            let _ = signal_hook::low_level::emulate_default_handler(signal);
        }
    }
}

impl Switches {
    fn set_up() -> io::Result<Switches> {
        use signal_hook::flag;

        let switches = Switches {
            may_stop: Arc::new(AtomicBool::new(true)),
            asked: Arc::default(),
        };
        for signal in platform::STOPS {
            flag::register_conditional_default(signal, Arc::clone(&switches.may_stop))?;
            flag::register_usize(
                signal,
                Arc::clone(&switches.asked),
                usize::try_from(signal).unwrap_or(0),
            )?;
        }
        Ok(switches)
    }
}

pub fn remove(root: &Path, path: &Path) -> Result<(), FileError> {
    check_own(root, path)?;
    fs::remove_file(path).map_err(|source| FileError::Io {
        path: path.to_owned(),
        source,
    })
}

/// What changes when a file does, whoever changes it and whatever time they leave on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    modified: i128,
    changed: i128,
    size: u64,
    inode: u64,
}

impl Stamp {
    /// None if the file isn't there, or changed so lately that its next change may not show: two
    /// writes in one tick of the disk's clock leave the same times.
    #[cfg(test)]
    pub fn of(path: &Path) -> Option<Stamp> {
        let now = SystemTime::now();
        Stamp::from_metadata(&fs::metadata(path).ok()?, now)
    }

    /// The same, of what was found when it was `now`, or since.
    pub fn from_metadata(found: &fs::Metadata, now: SystemTime) -> Option<Stamp> {
        const TICK: i128 = 2_000_000_000; // ns: the coarsest clock of any disk in use
        let ns = |time: SystemTime| i128::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_nanos()).ok();
        let platform::Trace { changed, inode } = platform::trace(found);
        let stamp = Stamp {
            modified: ns(found.modified().ok()?)?,
            changed,
            size: found.len(),
            inode,
        };
        (ns(now)? - stamp.modified.max(stamp.changed) > TICK).then_some(stamp)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    #[cfg(unix)]
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[cfg(unix)]
    #[test]
    fn writes_stay_inside_and_never_follow_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let (root, outside) = (dir.path().join(".plan"), dir.path().join("mine"));
        fs::create_dir_all(root.join("tasks")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("x"), "mine").unwrap();
        symlink(&outside, root.join("tasks/000")).unwrap();
        symlink(outside.join("x"), root.join("people.yml")).unwrap();
        for at in ["tasks/000/x", "people.yml", "../mine/x", "tasks/../../mine/x"] {
            assert!(write(&root, &root.join(at), b"theirs").is_err(), "{at}");
        }
        assert_eq!(fs::read(outside.join("x")).unwrap(), b"mine");
    }

    #[cfg(unix)]
    #[test]
    fn a_write_keeps_the_mode_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        fs::write(&path, "1").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write(dir.path(), &path, b"2").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        write(dir.path(), &dir.path().join("b"), b"2").unwrap();
        assert_eq!(
            fs::metadata(dir.path().join("b")).unwrap().permissions().mode() & 0o600,
            0o600
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    /// A file someone names may be anywhere, but not reached through a link in the repository, nor be one.
    #[cfg(unix)]
    #[test]
    fn output_goes_through_no_link_of_the_repositorys() {
        let dir = tempfile::tempdir().unwrap();
        let (top, outside) = (dir.path().join("repo"), dir.path().join("mine"));
        fs::create_dir_all(top.join("docs")).unwrap();
        fs::create_dir(&outside).unwrap();
        symlink(&outside, top.join("out")).unwrap();
        symlink(outside.join("x"), top.join("docs/plan.md")).unwrap();
        assert!(matches!(
            write_output(&top, &top.join("out/plan.md"), b"theirs"),
            Err(FileError::Leads(_))
        ));
        assert!(matches!(
            write_output(&top, &top.join("docs/plan.md"), b"theirs"),
            Err(FileError::Leads(_))
        ));
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        // One that's the user's own, outside the repository, is fine; and what's replaced keeps its mode.
        let theirs = outside.join("plan.md");
        fs::write(&theirs, "old").unwrap();
        fs::set_permissions(&theirs, fs::Permissions::from_mode(0o640)).unwrap();
        write_output(&top, &theirs, b"new").unwrap();
        assert_eq!(
            (
                fs::read(&theirs).unwrap(),
                fs::metadata(&theirs).unwrap().permissions().mode() & 0o777
            ),
            (b"new".to_vec(), 0o640)
        );
        write_output(&top, &top.join("docs/graph.md"), b"g").unwrap();
        assert_eq!(fs::read(top.join("docs/graph.md")).unwrap(), b"g");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_taken_away_only_where_no_link_leads() {
        let dir = tempfile::tempdir().unwrap();
        let (root, outside) = (dir.path().join(".plan"), dir.path().join("mine"));
        fs::create_dir_all(root.join("tasks")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("x"), "mine").unwrap();
        symlink(&outside, root.join("tasks/000")).unwrap();
        assert!(matches!(
            remove(&root, &root.join("tasks/000/x")),
            Err(FileError::Linked(_))
        ));
        assert!(remove(&root, &root.join("../mine/x")).is_err());
        assert!(outside.join("x").exists());
        fs::write(root.join("tasks/a"), "a").unwrap();
        remove(&root, &root.join("tasks/a")).unwrap();
        assert!(!root.join("tasks/a").exists());
    }

    #[cfg(unix)]
    #[test]
    fn what_is_read_is_a_file_of_a_plans_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        assert!(read(&path).unwrap().is_none());
        assert!(read(&path.join("under")).unwrap().is_none()); // under a name that isn't a directory
        fs::write(&path, vec![b'a'; usize::try_from(LONGEST).unwrap()]).unwrap();
        assert!(read(&path).unwrap().is_some());
        fs::write(&path, vec![b'a'; usize::try_from(LONGEST + 1).unwrap()]).unwrap();
        assert!(matches!(read(&path), Err(FileError::TooLong(_))));
        let fifo = dir.path().join("fifo");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert!(matches!(read(&fifo), Err(FileError::NotPlain(_))));
    }

    #[cfg(unix)]
    #[test]
    fn the_links_in_a_plan_are_named() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(".plan");
        fs::create_dir_all(root.join("tasks")).unwrap();
        assert!(symlinks(&root).is_empty());
        symlink(dir.path(), root.join("people.yml")).unwrap();
        symlink(dir.path(), root.join("config.yml")).unwrap();
        assert_eq!(symlinks(&root), [root.join("config.yml"), root.join("people.yml")]);
        let linked = dir.path().join("linked");
        symlink(&root, &linked).unwrap();
        assert_eq!(symlinks(&linked), std::slice::from_ref(&linked));
    }

    /// A second change within a clock's tick of the first leaves the same times, so a new file's aren't used.
    #[test]
    fn only_a_settled_file_has_a_stamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        fs::write(&path, "1").unwrap();
        assert!(Stamp::of(&path).is_none());
        // Nor with an old time put on it, which any program can do.
        fs::File::options()
            .append(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();
        assert!(Stamp::of(&path).is_none());
    }
}
