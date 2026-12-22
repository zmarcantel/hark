//! Everything the search matches, as one list, beside facets to narrow it by.

use std::collections::{BTreeMap, BTreeSet};

use ratatui::{layout::Rect, style::Style as Drawn};

use super::{View, inside, outline::nothing, split};
use crate::{
    canvas::{Canvas, Hit},
    item::ItemScreen,
    keys::Key,
    list::List,
    state::{State, Wheel},
};
use hark_core::{
    format::item::{ItemId, Kind, Status},
    keys::Look,
    plan::query::Query,
    show::render::{self, Beside},
    show::style::{Line, Style},
    text,
};

const FACETS: usize = 0;
const RESULTS: usize = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Facet {
    Group(&'static str),
    Term {
        field: &'static str,
        value: String,
        many: usize,
    },
}

impl Facet {
    fn term(&self) -> Option<String> {
        match self {
            Facet::Group(_) => None,
            Facet::Term { field, value, .. } => Some(format!("{field}:{value}")),
        }
    }
}

#[derive(Default)]
pub struct Browse {
    results: List<ItemId>,
    facets: List<Facet>,
    on_facets: bool,
    archived: Line,
    /// The column between the two lists, as last drawn.
    divider: u16,
}

/// Counts over what's listed, so that a facet says what adding it to the search would leave.
fn facets(state: &State, results: &[ItemId]) -> Vec<Facet> {
    let mut labels: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut statuses, mut kinds) = (BTreeMap::new(), BTreeMap::new());
    for item in results.iter().filter_map(|i| state.plan().get(i)) {
        item.labels
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .for_each(|l| *labels.entry(l).or_default() += 1);
        *statuses.entry(item.status).or_insert(0) += 1;
        *kinds.entry(item.kind).or_insert(0) += 1;
    }
    let active: BTreeSet<&str> = state.query.split_whitespace().collect();
    for label in active.iter().filter_map(|t| t.strip_prefix("label:")) {
        labels.entry(label).or_default();
    }
    let mut out = Vec::new();
    let mut group = |title, field: &'static str, values: Vec<(String, usize)>| {
        out.push(Facet::Group(title));
        let terms = values
            .into_iter()
            .map(|(value, many)| Facet::Term { field, value, many });
        out.extend(terms.filter(|f| {
            matches!(f, Facet::Term { many, .. } if *many > 0) || f.term().is_some_and(|t| active.contains(t.as_str()))
        }));
    };
    group(
        "Labels",
        "label",
        labels.into_iter().map(|(l, n)| (l.to_owned(), n)).collect(),
    );
    let many = |n: Option<&usize>| n.copied().unwrap_or(0);
    group(
        "Status",
        "status",
        Status::ALL
            .iter()
            .map(|s| (s.word().to_owned(), many(statuses.get(s))))
            .collect(),
    );
    group(
        "Kind",
        "kind",
        Kind::ALL
            .iter()
            .map(|k| (k.word().to_owned(), many(kinds.get(k))))
            .collect(),
    );
    out
}

impl View for Browse {
    fn refresh(&mut self, state: &mut State) {
        // The order of the outline, so that a milestone comes before its items.
        let tree = state.plan().tree();
        self.results.set(
            tree.into_iter()
                .filter(|(i, _)| state.is_shown(i))
                .map(|(i, _)| i.id.clone())
                .collect(),
        );
        // By its term: how many have it changes.
        let had = self.facets.chosen().and_then(Facet::term);
        let facets = facets(state, self.results.keys());
        let place = had.and_then(|had| facets.iter().position(|f| f.term().as_ref() == Some(&had)));
        self.facets.set(facets);
        self.facets.go_to(place.unwrap_or(0));
        let archived: Vec<ItemId> = match state.query.parse::<Query>() {
            Ok(query) if state.root.is_none() && !query.is_everything() => {
                query.in_archive(state.plan()).into_iter().cloned().collect()
            }
            _ => Vec::new(),
        };
        self.archived = if archived.is_empty() {
            Line::default()
        } else {
            Line::dim(format!(
                "  and {} archived: {}",
                archived.len(),
                render::id_ranges(&state.plan().ids, &archived)
            ))
        };
    }

    fn draw(&mut self, state: &State, canvas: &mut Canvas<'_>, area: Rect) {
        let theme = canvas.theme;
        let (left, at, right) = split(area, 34.min(area.width / 3));
        canvas.divider(at, area);
        self.divider = at;
        let many = self.results.len();
        let active: BTreeSet<&str> = state.query.split_whitespace().collect();
        self.facets
            .draw(canvas, left, FACETS, self.on_facets, |_, facet, width| match facet {
                Facet::Group(title) => Line::plain(" ").with(Style::BOLD, *title),
                Facet::Term { value, many, .. } => {
                    let on = facet.term().is_some_and(|t| active.contains(t.as_str()));
                    let style = if on {
                        Style {
                            bold: true,
                            ..Style::color(hark_core::show::style::Color::Yellow)
                        }
                    } else {
                        Style::PLAIN
                    };
                    let count = many.to_string();
                    let name = Line::styled(style, if on { " ● " } else { "   " }).with(style, value);
                    name.pad(width.saturating_sub(count.len() + 2))
                        .with(Style::DIM, format!(" {count}"))
                }
            });
        let head = Rect { height: 1, ..right };
        canvas.fill(head, theme.raised);
        let said = Line::plain("").with(Style::BOLD, many.to_string()).and(if many == 1 {
            " item matches "
        } else {
            " items match "
        });
        let used = canvas.line(head.x + 1, head.y, head.width.saturating_sub(1), said);
        let (x, room) = (head.x + 1 + used, head.width.saturating_sub(used + 2));
        let used = if state.query.is_empty() {
            canvas.text(
                x,
                head.y,
                room,
                &format!("everything ({} searches)", state.key_for(Look::Search)),
                theme.faint(),
            )
        } else {
            canvas.text(
                x,
                head.y,
                room,
                &text::fit(&state.query, room.into()),
                theme.strong(theme.accent),
            )
        };
        canvas.line(x + used, head.y, room.saturating_sub(used), self.archived.clone());
        let body = Rect {
            x: right.x + 1,
            y: right.y + 1,
            width: right.width.saturating_sub(1),
            height: right.height.saturating_sub(1),
        };
        let plan = &state.plan();
        self.results
            .draw(canvas, body, RESULTS, !self.on_facets, |_, id, width| {
                let row = |item| {
                    render::fitted(
                        plan,
                        item,
                        width,
                        Beside {
                            side: Some(inside(plan, item)),
                            plain: true,
                            ..Beside::default()
                        },
                    )
                };
                plan.get(id).map(row).unwrap_or_default()
            });
        if self.results.is_empty() {
            canvas.paragraph(body, Line::plain(nothing(state)), Drawn::new().fg(theme.dim));
        }
    }

    fn key(&mut self, state: &mut State, key: Key) -> bool {
        match key {
            Key::TAB | Key::BACK_TAB => self.on_facets = !self.on_facets,
            Key::LEFT => self.on_facets = true,
            Key::RIGHT => self.on_facets = false,
            Key::ENTER if self.on_facets => {
                if let Some(term) = self.facets.chosen().and_then(Facet::term) {
                    state.toggle_term(&term);
                }
            }
            Key::ENTER => self
                .results
                .chosen()
                .into_iter()
                .for_each(|id| state.open(ItemScreen::new(id))),
            _ if self.on_facets => return self.facets.moved(key),
            _ => return self.results.moved(key),
        }
        true
    }

    fn click(&mut self, state: &mut State, hit: &Hit) {
        let Hit::Row { list, row, .. } = hit else {
            return;
        };
        let already = std::mem::replace(&mut self.on_facets, *list == FACETS) == (*list == FACETS);
        let chosen = if self.on_facets {
            self.facets.clicked(*row)
        } else {
            self.results.clicked(*row)
        };
        if chosen && already {
            self.key(state, Key::ENTER);
        }
    }

    fn wheel(&mut self, _: &mut State, down: bool, at: Wheel) {
        if at.column < self.divider {
            self.facets.wheel(down)
        } else {
            self.results.wheel(down)
        }
    }

    fn current(&self, _: &State) -> Option<ItemId> {
        self.results.chosen().filter(|_| !self.on_facets).cloned()
    }
}
