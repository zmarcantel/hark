//! The `hark` program: the command line, which opens the terminal UI when asked.

use std::process::ExitCode;

fn main() -> ExitCode {
    hark_cli::main(hark_tui::run)
}
