//! A project's plan, kept as Markdown files in `.plan/`: everything about it but how it's shown and asked
//! for, which is the `hark` package's.
//!
//! The plan is read into a `plan::Plan`, which answers questions and never changes. There's one way to
//! change it: give a `request::Request` to a `workspace::Workspace`. What works changes out (`ops`,
//! `archive`, `renumber`), what they're made of (`edit`, `bulk`) and where they're saved (`storage`) can't
//! be reached from outside, so that no interface can come to have a way of its own.
//!
//! This is it:
//!
//! ```no_run
//! # use hark_core::{change::request::*, change::workspace::Workspace, storage::WAIT};
//! # let (root, env) = (std::path::Path::new(".plan"), Default::default());
//! let mut space = Workspace::open(root, &env, WAIT);
//! space.apply(&Request::Archive(None)).unwrap();
//! ```
//!
//! And none of these compiles: a change worked out, applied, or saved by anyone else.
//!
//! ```compile_fail,E0603
//! use hark_core::change::ops::labels;
//! ```
//! ```compile_fail,E0603
//! use hark_core::storage::Storage;
//! ```
//! ```compile_fail,E0603
//! use hark_core::storage::files::write;
//! ```
//! ```compile_fail,E0624
//! # use hark_core::{change::Change, change::workspace::Workspace};
//! # fn x(mut space: Workspace) {
//! space.change::<hark_core::change::ops::EditError>(|_| Ok(Change::default()));
//! # }
//! ```
//! ```compile_fail,E0616
//! # use hark_core::change::Change;
//! Change::default().files;
//! ```

#![cfg_attr(test, allow(clippy::disallowed_methods))] // what a test writes is its own

/// What the program is called: its command, its directory in `.git/`, its settings files, its variables
/// and its git hooks. The only place that says so. `name!()` is for building other constants.
pub const NAME: &str = name!();

#[doc(hidden)]
#[macro_export]
macro_rules! name {
    () => {
        "hark"
    };
}

/// An environment variable of the program's own.
#[doc(hidden)]
#[macro_export]
macro_rules! variable {
    ($name:literal) => {
        concat!("HARK_", $name)
    };
}

#[macro_use]
mod words;
pub mod change;
pub mod config;
pub mod editor;
pub mod format;
pub mod git;
pub mod history;
pub mod hooks;
pub mod keys;
pub mod people;
pub mod plan;
pub mod show;
pub mod storage;
pub mod text;
