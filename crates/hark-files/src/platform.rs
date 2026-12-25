//! What differs from one system to another. Everything of that kind is here, so that another system
//! needs changes in one place. Only Unix has been tested.

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

/// What a file's last change left on it, besides its time and size. Zeroes where there's no telling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trace {
    /// When anything about the file last changed, in ns since 1970: unlike the time it was written,
    /// nobody can set it.
    pub changed: i128,
    pub inode: u64,
}

/// Start a program and leave it be, with nothing of it on the terminal.
fn start(command: &mut std::process::Command) -> std::io::Result<()> {
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Put text on the clipboard. With no program for it here, or with the person at another machine, the terminal is asked
/// to: most do as asked, but none says whether it did.
pub fn copy(text: &str) -> std::io::Result<()> {
    let is_far = ["SSH_CONNECTION", "SSH_TTY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    let given = copiers()
        .iter()
        .filter(|_| !is_far)
        .filter_map(|(program, args)| Some((crate::programs::found(program).ok()?, args)))
        .any(|(program, args)| give(crate::programs::command(&program).args(*args), &copied(text)).is_ok());
    if given {
        return Ok(());
    }
    use std::io::Write;
    let mut out = std::io::stdout();
    write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()))?;
    out.flush()
}

/// Run a program with this as its input. One that isn't done in a second is left to it.
fn give(command: &mut std::process::Command, input: &[u8]) -> std::io::Result<()> {
    use std::{io::Write, process::Stdio, thread::sleep, time::Duration};
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Dropped here, which is what says that there's no more.
    let written = child.stdin.take().map(|mut stdin| stdin.write_all(input));
    for _ in 0..100 {
        if let Some(status) = child.try_wait()? {
            written.transpose()?;
            return status
                .success()
                .then_some(())
                .ok_or_else(|| std::io::Error::other(status.to_string()));
        }
        sleep(Duration::from_millis(10));
    }
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let whole = (0..3).fold(0, |n, i| n << 8 | usize::from(three.get(i).copied().unwrap_or(0)));
        for digit in 0..4 {
            let found = DIGITS
                .get(whole >> (18 - 6 * digit) & 63)
                .filter(|_| digit <= three.len());
            out.push(found.map_or('=', |d| char::from(*d)));
        }
    }
    out
}

#[cfg(unix)]
mod unix {
    use std::{
        fs::{File, Metadata, Permissions},
        io,
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::Path,
    };

    use super::Trace;

    pub fn trace(found: &Metadata) -> Trace {
        Trace {
            changed: i128::from(found.ctime()) * 1_000_000_000 + i128::from(found.ctime_nsec()),
            inode: found.ino(),
        }
    }

    /// What a new file may be done with: what the umask leaves of everything but running it.
    pub fn new_file_permissions() -> Option<Permissions> {
        Some(Permissions::from_mode(0o666))
    }

    pub fn runnable(found: &Metadata) -> bool {
        found.permissions().mode() & 0o111 != 0
    }

    /// What a program's file may be called.
    pub fn names(program: &str) -> impl Iterator<Item = String> {
        std::iter::once(program.to_owned())
    }

    pub fn make_runnable(path: &Path) -> io::Result<()> {
        std::fs::set_permissions(path, Permissions::from_mode(0o755))
    }

    /// Hand what a file holds to the disk, so that it's there before its name is. On a Mac the disk may still keep
    /// it to itself for a while, until `settle`.
    pub fn hand_over(file: &File) -> io::Result<()> {
        rustix::fs::fsync(file).map_err(io::Error::from)
    }

    /// Wait until the names in a directory, and what has been handed over, would outlast a power cut. Some
    /// file systems can't say, and there's nothing better to do on those.
    pub fn settle(directory: &Path) {
        let _ = File::open(directory).and_then(|d| d.sync_all());
    }

    /// A directory, open, to lock.
    pub fn open_directory(path: &Path) -> io::Result<File> {
        File::open(path)
    }

    /// Have the system open a web page or start a mail.
    pub fn browse(address: &str) -> io::Result<()> {
        let program = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        super::start(crate::programs::command(&crate::programs::found(program)?).arg(address))
    }

    /// The programs that put their input on the clipboard, the likeliest first.
    pub(super) fn copiers() -> &'static [(&'static str, &'static [&'static str])] {
        let has = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        if cfg!(target_os = "macos") {
            &[("/usr/bin/pbcopy", &[])]
        } else if has("WAYLAND_DISPLAY") {
            &[("wl-copy", &[])]
        } else if has("DISPLAY") {
            &[
                ("xclip", &["-selection", "clipboard"]),
                ("xsel", &["--clipboard", "--input"]),
            ]
        } else {
            &[]
        }
    }

    pub(super) fn copied(text: &str) -> Vec<u8> {
        text.as_bytes().to_vec()
    }

    /// Whether there's nothing at the other end of the terminal that's drawn on any more. It may be a terminal still
    /// for as long as another program holds on to it.
    pub fn is_hung_up() -> bool {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let output = io::stdout();
        let mut asked = [PollFd::new(&output, PollFlags::HUP)];
        poll(&mut asked, Some(&Timespec::default())).is_ok()
            && asked.iter().any(|a| a.revents().contains(PollFlags::HUP))
    }

    /// What asks a program to stop, and can be made to wait.
    pub const STOPS: [i32; 3] = [
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGHUP,
    ];
}

#[cfg(windows)]
mod windows {
    use std::{
        fs::{File, Metadata, OpenOptions, Permissions},
        io,
        os::windows::fs::OpenOptionsExt,
        path::Path,
    };

    use super::Trace;

    pub fn trace(_: &Metadata) -> Trace {
        Trace { changed: 0, inode: 0 }
    }

    pub fn new_file_permissions() -> Option<Permissions> {
        None
    }

    pub fn runnable(_: &Metadata) -> bool {
        true
    }

    pub fn names(program: &str) -> impl Iterator<Item = String> {
        ["", ".exe", ".cmd", ".bat"]
            .map(|ending| format!("{program}{ending}"))
            .into_iter()
    }

    pub fn make_runnable(_: &Path) -> io::Result<()> {
        Ok(())
    }

    pub fn hand_over(file: &File) -> io::Result<()> {
        file.sync_all()
    }

    /// Windows has no such thing: its file system keeps a journal of names itself.
    pub fn settle(_: &Path) {}

    /// A directory, open, to lock: Windows opens one only when told that it may be one.
    pub fn open_directory(path: &Path) -> io::Result<File> {
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }

    pub fn browse(address: &str) -> io::Result<()> {
        super::start(
            crate::programs::command(&crate::programs::found("rundll32")?)
                .args(["url.dll,FileProtocolHandler", address]),
        )
    }

    pub(super) fn copiers() -> &'static [(&'static str, &'static [&'static str])] {
        &[("clip", &[])]
    }

    /// As `clip` takes any text: with a mark in front that says how it's written.
    pub(super) fn copied(text: &str) -> Vec<u8> {
        "\u{feff}"
            .encode_utf16()
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    pub fn is_hung_up() -> bool {
        false
    }

    pub const STOPS: [i32; 2] = [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM];
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_is_as_everyone_writes_it() {
        for (text, want) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("é?>", "w6k/Pg=="),
        ] {
            assert_eq!(base64(text.as_bytes()), want);
        }
    }
}
