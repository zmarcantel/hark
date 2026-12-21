//! One change to a plan at a time, whoever makes it: commands in several terminals, agents, the TUI
//! and the git hooks.
//!
//! The lock is the kernel's, on the plan's own directory, so it needs no file of its own, holds
//! across processes, and is let go when a process ends, however it ends. What's read inside it stays
//! true until it's let go, so a change is worked out from what it replaces. Looking at a plan never
//! waits.

use std::{
    fs::{File, TryLockError},
    io,
    path::Path,
    sync::mpsc,
    thread,
    time::Duration,
};

use thiserror::Error;

use crate::storage::platform;

/// An edit holds a plan for a fraction of a second, and a dozen agents may be in line.
pub const WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Error)]
pub enum LockError {
    #[error("something else has been changing this plan for {} seconds, so nothing was written; try again in a moment", .0.as_secs_f64())]
    Busy(Duration),
    #[error("can't lock the plan: {0}")]
    Io(#[source] io::Error),
}

/// A directory, locked until this is dropped.
#[derive(Debug)]
pub struct DirLock(File);

impl Drop for DirLock {
    /// Said, not left to closing the file: a program being started at this moment by another thread may
    /// still have it open too, and would keep the lock for as long.
    fn drop(&mut self) {
        let _ = self.0.unlock(); // closing it is next, which does it as well
    }
}

/// Lock a directory. An error if someone else keeps it for `wait`. Not to be asked for by a thread that
/// has it already, which would wait for itself.
pub fn acquire(directory: &Path, wait: Duration) -> Result<DirLock, LockError> {
    let turn = DirLock(platform::open_directory(directory).map_err(LockError::Io)?);
    // flock, where there is one.
    match turn.0.try_lock() {
        Ok(()) => return Ok(turn),
        Err(TryLockError::WouldBlock) if wait.is_zero() => return Err(LockError::Busy(wait)),
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(e)) if e.kind() == io::ErrorKind::Interrupted => {}
        // Some network disks have no locks. Then each file's own check before it's written, for a
        // change since it was read, is all there is.
        Err(TryLockError::Error(_)) => return Ok(turn),
    }
    // The kernel keeps a line, and wakes the next at once: asking again now and then means that whoever asks at the
    // right moment goes first. It has no way to wait only so long, so a thread of its own does the waiting.
    let (done, locked) = mpsc::sync_channel(0);
    thread::spawn(move || {
        while turn.0.lock().is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {}
        let _ = done.send(turn); // if no one waits any more, it's dropped here, and let go
    });
    locked.recv_timeout(wait).map_err(|_| LockError::Busy(wait))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::disallowed_methods, clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_second_hold_waits_its_turn() {
        let dir = tempfile::tempdir().unwrap();
        let held = acquire(dir.path(), WAIT).unwrap();
        assert!(matches!(
            acquire(dir.path(), Duration::from_millis(30)),
            Err(LockError::Busy(_))
        ));
        drop(held);
        // The second's thread is still in the kernel's line, and may hold it for a moment before it sees that no one
        // waits for it any more: so this waits too.
        assert!(acquire(dir.path(), Duration::from_secs(5)).is_ok());
    }
}
