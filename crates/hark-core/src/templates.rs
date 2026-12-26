//! The project's own templates, which are in the plan: what new items start with, and what reports are made with.

use crate::{
    format::item::Kind,
    storage::{Said, Storage},
};

/// Where those for items are, named for `tasks/`, which has every kind of item too.
pub(crate) const TASKS: &str = "templates/tasks";

/// Where those for reports are: `NAME.html`, `NAME.md`, and `NAME.csv`, by what each makes.
pub(crate) const REPORTS: &str = "templates/reports";

/// Whether what was typed for a template is a path, and not the name of one in the plan: `bug` is a name, and `bug.md`
/// and `../bug` aren't.
pub fn is_path(typed: &str) -> bool {
    typed.contains(['/', '\\', '.'])
}

/// The files of those for reports.
pub(crate) fn for_reports(storage: &dyn Storage) -> Vec<String> {
    let mut names = storage.names_in(REPORTS);
    names.sort();
    names
}

/// The names of those for items.
pub(crate) fn names(storage: &dyn Storage) -> Vec<String> {
    let files = storage.names_in(TASKS);
    let mut names: Vec<String> = files
        .iter()
        .filter_map(|f| f.strip_suffix(".md"))
        .filter(|n| !is_path(n))
        .map(str::to_owned)
        .collect();
    names.sort();
    names
}

/// What a template says, by its name. None if there's none.
pub(crate) fn named(storage: &dyn Storage, name: &str) -> Option<Said> {
    read(storage, &place(name))
}

/// What the file of a template says. None if there's none.
pub(crate) fn read(storage: &dyn Storage, place: &str) -> Option<Said> {
    let data = storage.read_own(place).map_err(|e| e.reason()).transpose()?;
    Some(data.and_then(|d| String::from_utf8(d).map_err(|e| format!("not valid UTF-8: {}", e.utf8_error()))))
}

/// Where the template of this name is.
pub(crate) fn place(name: &str) -> String {
    format!("{TASKS}/{name}.md")
}

/// The project's template for a kind of item, if it has one.
pub(crate) fn of_kind(storage: &dyn Storage, kind: Kind) -> Option<Said> {
    named(storage, kind.word())
}
