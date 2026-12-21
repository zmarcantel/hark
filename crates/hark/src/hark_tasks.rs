//! `hark-tasks`: runs the `hark` that's installed beside it, with the same arguments.
//!
//! The package is called `hark-tasks`, and `uvx hark-tasks`, like `pipx run hark-tasks`, runs the command that has
//! the package's name. This is that command, and all it does is to hand over.

use std::{
    env, io,
    path::PathBuf,
    process::{Command, ExitCode},
};

fn main() -> ExitCode {
    let done = beside().and_then(|hark| hand_over(Command::new(hark).args(env::args_os().skip(1))));
    done.unwrap_or_else(|why| {
        eprintln!("hark-tasks: can't run hark: {why}");
        ExitCode::FAILURE
    })
}

/// The `hark` in the directory this is in; or, if this is a link, in the directory it leads to.
fn beside() -> io::Result<PathBuf> {
    let this = env::current_exe()?;
    let hark = format!("hark{}", env::consts::EXE_SUFFIX);
    let found = [Ok(this.clone()), this.canonicalize()];
    let mut found = found.into_iter().flatten().map(|path| path.with_file_name(&hark));
    found
        .find(|path| path.is_file())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("it isn't beside {}", this.display())))
}

/// Become that program, so that signals and the terminal are its own.
#[cfg(unix)]
fn hand_over(command: &mut Command) -> io::Result<ExitCode> {
    use std::os::unix::process::CommandExt;
    Err(command.exec())
}

/// Run that program, and end as it does.
#[cfg(not(unix))]
fn hand_over(command: &mut Command) -> io::Result<ExitCode> {
    let code = command.status()?.code().unwrap_or(1);
    Ok(u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from))
}
