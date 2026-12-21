//! Finding the programs that hark runs. All of them are found here, never by the system: PATH can have
//! `.` in it, or an empty entry that means the same, and a cloned repository can hold a program by any
//! name.

use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use crate::storage::platform;

/// Where to look when there's no PATH, as the system does.
const WITHOUT_PATH: &str = "/usr/bin:/bin";

/// The directories on PATH that are named by whole paths.
fn directories() -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_else(|| WITHOUT_PATH.into());
    env::split_paths(&path).filter(|d| d.is_absolute()).collect()
}

/// A program, ready to be run, that looks for others where this one does: mmdc starts `node`, and git
/// whatever it's set up to.
pub fn command(program: &Path) -> Command {
    let path = env::join_paths(directories()).ok().filter(|p| !p.is_empty());
    let mut command = Command::new(program);
    // Never empty: that would be the current directory.
    command.env("PATH", path.unwrap_or_else(|| OsString::from(WITHOUT_PATH)));
    command
}

/// The program on PATH by this name, as a shell would find it, but only where PATH names whole paths.
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    let mut directories = directories().into_iter();
    let runs = |p: &PathBuf| fs::metadata(p).is_ok_and(|m| m.is_file() && platform::runnable(&m));
    directories.find_map(|d| platform::names(name).map(|file| d.join(file)).find(runs))
}

/// The program by this name, or at this path. An error like the system's if there's none.
pub fn found(name: &str) -> io::Result<PathBuf> {
    if Path::new(name).components().count() > 1 {
        return Ok(PathBuf::from(name));
    }
    on_path(name).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("there is no {name} on PATH")))
}
