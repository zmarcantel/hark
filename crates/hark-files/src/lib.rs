//! All that hark writes to a disk, what differs from one system to another, and the programs it runs.
//!
//! It's a crate of its own so that nothing else can write: see `files`.
pub mod files;
pub mod platform;
pub mod programs;

/// What the program is called: its command, its directory in `.git/`, its settings files, its variables
/// and its git hooks. The only place that says so. It's for building other constants: `hark_core::NAME` has it.
#[doc(hidden)]
#[macro_export]
macro_rules! name {
    () => {
        "hark"
    };
}
