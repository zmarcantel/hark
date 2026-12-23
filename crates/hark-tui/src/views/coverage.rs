//! Every section of the design documents the plan links to, with how many items link to it. One that
//! nothing links to may be design that no item builds yet.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use ratatui::layout::Rect;

use super::{View, split};
use crate::{
    canvas::{Canvas, Hit},
    doc::DocScreen,
    item::ItemScreen,
    jobs::{Found, Work},
    keys::Key,
    list::List,
    state::{State, Wheel},
};
use hark_core::{
    format::docs::{DocIndex, around, doc_refs, resolved},
    format::item::ItemId,
    plan::Plan,
    show::render::{self, Beside},
    show::style::{Line, Style},
};

const SECTIONS: usize = 0;
const LINKING: usize = 1;

/// A document, and a heading in it; none for all of it.
type Place = (PathBuf, String);
/// An item, and what it links to.
type Linking = (ItemId, Vec<Place>);

#[derive(Debug, Clone)]
struct Section {
    place: Place,
    label: String,
    level: usize,
}

#[derive(Default)]
pub struct Coverage {
    links: BTreeMap<Place, BTreeSet<ItemId>>,
    sections: List<Place>,
    labels: Vec<Section>,
    linking: List<ItemId>,
    on_linking: bool,
    /// What archived files link to, and the archive it was read from.
    archived: Option<(Vec<ItemId>, Vec<Linking>)>,
}

fn in_archive(plan: &Plan) -> Vec<Linking> {
    let links = |(id, place): (&ItemId, &String)| {
        let place = format!("{}/{place}", hark_core::format::place::ARCHIVE);
        let text = String::from_utf8_lossy(&plan.read(&place).ok()??).into_owned();
        let path = plan.root.join(place);
        let directory = path.parent()?;
        let places: BTreeSet<Place> = doc_refs(&text)
            .into_iter()
            .map(|r| (resolved(&directory.join(&r.location)), r.anchor))
            .collect();
        (!places.is_empty()).then(|| (id.clone(), places.into_iter().collect()))
    };
    plan.archived().iter().filter_map(links).collect()
}

impl Coverage {
    fn lay_out(&mut self, state: &State) {
        let plan = &state.plan();
        self.links.clear();
        // Done work still covers its design, so finished items count whether or not they're hidden.
        for item in plan.items().filter(|i| state.is_found(i)) {
            for link in plan.doc_links(item) {
                self.links
                    .entry((link.path, link.anchor))
                    .or_default()
                    .insert(item.id.clone());
            }
        }
        if let Some((_, archived)) = self.archived.as_ref().filter(|_| state.query.is_empty()) {
            for (id, places) in archived {
                for place in places {
                    self.links.entry(place.clone()).or_default().insert(id.clone());
                }
            }
        }
        let mut index = DocIndex::default();
        let root = around(&plan.root);
        self.links.retain(|(path, _), _| path.starts_with(&root));
        self.labels.clear();
        for path in self.links.keys().map(|(p, _)| p).collect::<BTreeSet<_>>() {
            let name = path.strip_prefix(&root).unwrap_or(path).display().to_string();
            self.labels.push(Section {
                place: (path.clone(), String::new()),
                label: name,
                level: 0,
            });
            for h in index.headings(path).unwrap_or_default().iter().filter(|h| h.level <= 3) {
                self.labels.push(Section {
                    place: (path.clone(), h.anchor.clone()),
                    label: h.text.clone(),
                    level: h.level,
                });
            }
        }
        self.sections.set(self.labels.iter().map(|s| s.place.clone()).collect());
        self.show_linking();
    }

    fn show_linking(&mut self) {
        let items = self.sections.chosen().and_then(|p| self.links.get(p));
        self.linking.set(items.into_iter().flatten().cloned().collect());
        self.on_linking &= !self.linking.is_empty();
    }
}

impl View for Coverage {
    fn refresh(&mut self, state: &mut State) {
        let archive: Vec<ItemId> = state.plan().archived().keys().cloned().collect();
        if self.archived.as_ref().is_none_or(|(of, _)| *of != archive) {
            // There can be any number of files: the rest shows meanwhile.
            self.archived = Some((archive.clone(), Vec::new()));
            if !archive.is_empty() {
                state.spawn(Work::ArchivedLinks, |plan| Found::ArchivedLinks(in_archive(plan)));
            }
        }
        self.lay_out(state);
    }

    fn arrived(&mut self, state: &mut State, found: &Found) {
        if let (Found::ArchivedLinks(links), Some((_, archived))) = (found, &mut self.archived) {
            archived.clone_from(links);
            self.lay_out(state);
        }
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        if self.sections.is_empty() {
            let inside = Rect {
                x: area.x + 1,
                width: area.width.saturating_sub(2),
                ..area
            };
            if let Some(turning) = state.spinner(Work::ArchivedLinks) {
                canvas.line(
                    inside.x,
                    inside.y,
                    inside.width,
                    Line::busy(turning, "reading the archive's links"),
                );
                return;
            }
            let everywhere = state.query.is_empty() && state.root.is_none();
            let said = if everywhere {
                "No item links to a design document yet. Once one does, this shows every section of it, and which items build \
                 it. Link to one from an item's ## Links, by its path from the item's file:"
                    .to_owned()
            } else if state.query.is_empty() {
                format!("Nothing in {} links to a design document.", state.root_label())
            } else {
                "Nothing matching the search links to a design document.".to_owned()
            };
            let used = canvas.nothing(inside, &said);
            if everywhere {
                let example = "- Design: [Storage](../../../docs/design.md#storage)";
                canvas.line(
                    inside.x + 2,
                    inside.y + used + 1,
                    inside.width.saturating_sub(2),
                    Line::plain(example),
                );
            }
            return;
        }
        let side = (area.width / 3).max(36).min(area.width / 2);
        let (left, at, right) = split(area, area.width.saturating_sub(side + 1));
        canvas.divider(at, area);
        let (labels, links, plan) = (&self.labels, &self.links, &state.plan());
        self.sections
            .draw(canvas, left, SECTIONS, !self.on_linking, |n, place, width| {
                let Some(section) = labels.get(n) else {
                    return Line::default();
                };
                let many = links.get(place).map_or(0, BTreeSet::len);
                let style = match (section.level, many) {
                    (0, _) => Style::BOLD,
                    (_, 0) => Style::DIM,
                    _ => Style::PLAIN,
                };
                let label = Line::plain(" ".repeat(1 + 2 * section.level)).with(style, &section.label);
                let many = if many > 0 { many.to_string() } else { String::new() };
                label.pad(width.saturating_sub(6)).and(format!(" {many:>4}"))
            });
        let over = Rect {
            x: right.x + 1,
            ..right
        };
        canvas.heading(over, "Linked from", self.on_linking);
        let list = Rect {
            x: right.x + 1,
            y: right.y + 1,
            width: right.width.saturating_sub(1),
            height: right.height.saturating_sub(1),
        };
        self.linking
            .draw(canvas, list, LINKING, self.on_linking, |_, id, width| {
                match plan.get(id) {
                    Some(item) => render::fitted(plan, item, width, Beside::default()),
                    None => Line::dim(format!(
                        "{id}  archived: {}",
                        plan.archived()
                            .get(id)
                            .and_then(|p| p.rsplit('/').next())
                            .unwrap_or_default()
                    )),
                }
            });
        if self.linking.is_empty() {
            canvas.nothing(list, "none");
        }
    }

    fn has_lists(&self) -> bool {
        true
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        match key {
            Key::TAB | Key::BACK_TAB => self.on_linking = !self.on_linking && !self.linking.is_empty(),
            Key::RIGHT => self.on_linking = !self.linking.is_empty(),
            Key::LEFT => self.on_linking = false,
            Key::ENTER if self.on_linking => {
                if let Some(id) = self.linking.chosen().filter(|i| state.plan().get(i).is_some()) {
                    state.open(ItemScreen::new(id));
                }
            }
            Key::ENTER => {
                if let Some((path, anchor)) = self.sections.chosen().cloned() {
                    DocScreen::open(state, &path, &anchor);
                }
            }
            _ if self.on_linking => return self.linking.moved(key),
            _ => {
                let moved = self.sections.moved(key);
                self.show_linking();
                return moved;
            }
        }
        true
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        let Hit::Row { list, row, .. } = hit else {
            return;
        };
        let already = std::mem::replace(&mut self.on_linking, *list == LINKING) == (*list == LINKING);
        let chosen = if self.on_linking {
            self.linking.clicked(*row)
        } else {
            self.sections.clicked(*row)
        };
        if *list == SECTIONS {
            self.show_linking();
        }
        if chosen && already {
            self.key(state, Key::ENTER);
        }
    }

    fn wheel(&mut self, _: &mut State, down: bool, _: Wheel) {
        if self.on_linking {
            self.linking.wheel(down);
        } else {
            self.sections.wheel(down);
            self.show_linking();
        }
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.linking.chosen().filter(|_| self.on_linking).cloned()
    }
}
