//! Which files a plan's directory has.

use std::{fs, io, path::Path, time::SystemTime};

use rayon::prelude::*;

use crate::{
    format::ids::Ids,
    format::place::{ARCHIVE, TASKS},
    plan::Files,
    storage::files::Stamp,
};

/// What's in a directory of the plan's.
fn entries(files: &mut Files, root: &Path, place: &str) -> Vec<fs::DirEntry> {
    let listed = fs::read_dir(root.join(place)).and_then(Iterator::collect);
    listed.unwrap_or_else(|e: io::Error| {
        if !matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) {
            files.cannot_list(place, &e.to_string());
        }
        Vec::new()
    })
}

/// The places of the files in tasks/ and archive/: what they are is for `classify`. Symlinks are
/// strays at once, and never looked behind.
pub(super) struct Listed {
    pub tasks: Vec<Listing>,
    pub files: Files,
}

/// A task file.
pub(super) struct Listing {
    pub bucket: String,
    pub name: String,
    /// Where stamps were asked for, and it has one.
    pub stamp: Option<Stamp>,
}

/// How many buckets there are, at most: 256 items in each is all there can be.
pub(super) fn buckets(root: &Path) -> usize {
    fs::read_dir(root.join(TASKS)).map_or(0, Iterator::count)
}

/// `stamps`: take each file's as it's listed, when its directory is at hand.
pub(super) fn list(root: &Path, ids: &Ids, stamps: bool) -> Listed {
    let mut out = Listed {
        tasks: Vec::new(),
        files: Files::new(!root.join(TASKS).is_dir()),
    };
    for top in [ARCHIVE, TASKS] {
        let buckets = entries(&mut out.files, root, top);
        let inside: Vec<Listed> = buckets
            .par_iter()
            .map(|bucket| list_bucket(root, top, bucket, ids, stamps))
            .collect();
        for listed in inside {
            out.tasks.extend(listed.tasks);
            out.files.take(listed.files);
        }
    }
    out.tasks.par_sort_unstable_by(|a, b| a.name.cmp(&b.name));
    out
}

fn list_bucket(root: &Path, top: &str, bucket: &fs::DirEntry, ids: &Ids, stamps: bool) -> Listed {
    let now = SystemTime::now(); // before looking at any: a change after that is too new to trust
    let mut out = Listed {
        tasks: Vec::new(),
        files: Files::default(),
    };
    let place = format!("{top}/{}", bucket.file_name().to_string_lossy());
    match bucket.file_type() {
        Ok(t) if t.is_symlink() => out.files.symlink(place),
        Ok(t) if t.is_dir() && !place.contains("/.") => {
            for entry in entries(&mut out.files, root, &place) {
                let inside = format!("{place}/{}", entry.file_name().to_string_lossy());
                match entry.file_type() {
                    Ok(t) if t.is_symlink() => out.files.symlink(inside),
                    Ok(t) if t.is_file() => {
                        if let Some((bucket, name)) = out.files.place(&inside, ids) {
                            let stamp = stamps
                                .then(|| Stamp::from_metadata(&entry.metadata().ok()?, now))
                                .flatten();
                            out.tasks.push(Listing { bucket, name, stamp });
                        }
                    }
                    _ => out.files.stray(
                        inside,
                        format!(
                            "not a task file: expected {top}/<bucket>/{}-<slug>.md",
                            ids.format(0x2A)
                        ),
                    ),
                }
            }
        }
        _ => {
            let _ = out.files.place(&place, ids);
        }
    }
    out
}
