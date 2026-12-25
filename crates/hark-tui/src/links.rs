//! Where a link on screen leads.

use std::path::Path;

use super::{doc::DocScreen, item::ItemScreen, state::State};
use hark_core::{
    format::docs::resolved,
    format::ids::{has_scheme, split_any_name},
};

/// Put an address on the clipboard, and say so.
pub fn copy(state: &mut State, address: &str) {
    match (state.copy)(address) {
        Ok(()) => state.tell(format!("Copied {address}")),
        Err(e) => state.warn(format!("Can't copy {address}: {e}")),
    }
}

/// Follow a link found in a file of this directory. One to an item opens it, one to a Markdown file opens
/// that at its section, and a web or mail link goes to the browser. `go_to` is for a section of what's on
/// screen already.
pub fn follow(state: &mut State, from: &Path, href: &str, go_to: impl FnOnce(&str) -> bool) {
    if has_scheme(href) {
        // These are the repository's links, so only where a browser or mail goes: others can start any app.
        let scheme = href.split(':').next().unwrap_or_default().to_lowercase();
        if matches!(scheme.as_str(), "http" | "https" | "mailto") {
            if let Err(e) = (state.browse)(href) {
                state.warn(format!("Can't open {href}: {e}"));
            }
        } else {
            state.warn(format!("Not opened, since it isn't a web or mail link: {href}"));
        }
        return;
    }
    let (location, anchor) = href.split_once('#').unwrap_or((href, ""));
    if location.is_empty() {
        if !go_to(anchor) {
            state.warn(format!("No section #{anchor} here."));
        }
        return;
    }
    let name = location.rsplit('/').next().unwrap_or_default();
    let item = split_any_name(name).and_then(|(prefix, id, _)| {
        let typed = if id.starts_with(prefix) {
            id.to_owned()
        } else {
            format!("{prefix}{id}")
        };
        state.plan().get(&state.plan().canonical(&typed)?)
    });
    if let Some(item) = item {
        let id = item.id.clone();
        return state.open(ItemScreen::new(&id));
    }
    let target = resolved(&from.join(location));
    if target.extension().is_some_and(|e| e == "md") && target.is_file() {
        DocScreen::open(state, &target, anchor);
    } else {
        state.warn(format!("Not a file {} can open: {href}", hark_core::NAME));
    }
}
