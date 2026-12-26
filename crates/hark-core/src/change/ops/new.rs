//! Making items, one or many at once, from what was typed or drafted as JSON.

use super::*;

/// What a new item's file is called after its id: a random part, of this many letters and digits, and words
/// from its title. See `format::ids` for what the random part is for.
fn slug(title: &str, random_length: usize) -> String {
    let (random, words) = (random_part(random_length), title_words(title));
    if random.is_empty() {
        words
    } else {
        format!("{random}-{words}")
    }
}

/// The part of a file's name that comes from its title.
fn title_words(title: &str) -> String {
    const MOST: usize = 48;
    let slug = text::slug(title);
    if slug.is_empty() {
        return "task".to_owned();
    }
    if slug.len() <= MOST {
        return slug;
    }
    let cut = text::slice_to(&slug, MOST);
    cut.rsplit_once('-').map_or(cut, |(whole, _)| whole).to_owned()
}

/// What a new item's body starts with, and its sections, in a project with no template for it.
fn outline(kind: Kind) -> (&'static str, &'static [&'static str]) {
    match kind {
        Kind::Milestone => (
            "TODO: the goal, and why it comes where it does.",
            &["## Done when", "## Notes"],
        ),
        Kind::Decision => (
            "TODO: the question, and what depends on the answer.",
            &["## Options", "## Recommendation", "## Outcome", "## Notes"],
        ),
        Kind::Task => (
            "TODO: what this is and why.",
            &["## Scope", "## Out of scope", "## Done when", "## Notes"],
        ),
    }
}

/// What goes under a new item's heading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Start {
    /// The project's template for its kind, or without one, hark's outline.
    #[default]
    ByKind,
    /// The project's template of this name.
    Template(String),
    /// This, which may be nothing.
    Text(String),
}

impl Start {
    fn text(&self, plan: &Plan, kind: Kind) -> Result<String> {
        let storage = &*plan.storage;
        let (name, said) = match self {
            Start::Text(text) => return Ok(text.clone()),
            Start::ByKind => match templates::of_kind(storage, kind) {
                None => {
                    let (intro, sections) = outline(kind);
                    let all = [intro].into_iter().chain(sections.iter().copied());
                    return Ok(text::join(all.chain(["## Links\n"]), "\n\n"));
                }
                Some(said) => (kind.word(), said),
            },
            Start::Template(name) => {
                let none = || EditError::NoTemplate {
                    name: name.clone(),
                    there: templates::names(storage),
                };
                // Nothing but a name, as it's made into a path inside the plan.
                let is_name = !name.is_empty() && !templates::is_path(name);
                let said = is_name.then(|| templates::named(storage, name)).flatten();
                (name.as_str(), said.ok_or_else(none)?)
            }
        };
        said.map_err(|why| EditError::Template {
            place: templates::place(name),
            why,
        })
    }
}

/// An item to make, as someone typed it.
#[derive(Debug, Clone, Default)]
pub struct NewItem {
    pub title: String,
    pub kind: Kind,
    pub parent: Option<String>,
    pub labels: String,
    pub requires: String,
    pub impact: Option<String>,
    pub estimate: Option<String>,
    pub due: Option<String>,
    pub owner: Option<String>,
    pub assignees: String,
    pub teams: String,
    pub body: Start,
    /// What others made with it call it, as their parent or what they require, before it has an id.
    pub name: Option<String>,
}

impl NewItem {
    pub fn task(title: impl Into<String>) -> NewItem {
        NewItem {
            title: title.into(),
            ..NewItem::default()
        }
    }
}

/// Items to make, as JSON: a list of objects, or one object a line. Keys as `new` has options; `labels`,
/// `requires`, `assignees`, and `teams` are a list or words.
pub fn drafts(text: &str) -> std::result::Result<Vec<NewItem>, String> {
    let read = |value: serde_json::Value, line: Option<usize>| {
        let at = line.map(|n| format!("line {n}: ")).unwrap_or_default();
        draft(value).map_err(|why| format!("{at}{why}"))
    };
    let whole = text.trim_start();
    if whole.starts_with('[') {
        let all: Vec<serde_json::Value> = serde_json::from_str(whole).map_err(|e| format!("not JSON: {e}"))?;
        return all
            .into_iter()
            .enumerate()
            .map(|(n, v)| read(v, None).map_err(|why| format!("item {}: {why}", n + 1)))
            .collect();
    }
    let lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    lines
        .map(|(n, line)| {
            read(
                serde_json::from_str(line).map_err(|e| format!("line {}: not JSON: {e}", n + 1))?,
                Some(n + 1),
            )
        })
        .collect()
}

/// The fields of an item described as JSON, to make.
#[derive(Debug, Clone, Copy, strum::IntoStaticStr, strum::EnumString, strum::VariantArray, strum::VariantNames)]
#[strum(serialize_all = "lowercase")]
enum Field {
    Name,
    Title,
    Kind,
    Parent,
    Labels,
    Requires,
    Impact,
    Estimate,
    Due,
    Owner,
    Assignees,
    Teams,
    Body,
}
words!(Field: WORDS, parse);

fn draft(value: serde_json::Value) -> std::result::Result<NewItem, String> {
    let serde_json::Value::Object(fields) = value else {
        return Err("each item is an object, like {\"title\": \"...\"}".to_owned());
    };
    if let Some(key) = fields.keys().find(|k| Field::parse(k).is_none()) {
        return Err(format!("no field {key}; fields are {}", Field::WORDS.join(", ")));
    }
    let text = |field: Field| match fields.get(field.word()) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("{field} is text")),
    };
    let words = |field: Field| match fields.get(field.word()) {
        Some(serde_json::Value::Array(all)) => {
            let each = all.iter().map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{field} is a list of text"))
            });
            each.collect::<std::result::Result<Vec<_>, _>>()
                .map(|all| all.join(" "))
        }
        _ => text(field).map(Option::unwrap_or_default),
    };
    let kind = match text(Field::Kind)? {
        None => Kind::Task,
        Some(kind) => Kind::parse(&kind).ok_or_else(|| format!("kind is one of {}", Kind::WORDS.join(", ")))?,
    };
    Ok(NewItem {
        title: text(Field::Title)?.ok_or("each item has a title")?,
        kind,
        parent: text(Field::Parent)?,
        labels: words(Field::Labels)?,
        requires: words(Field::Requires)?,
        impact: text(Field::Impact)?,
        estimate: text(Field::Estimate)?,
        due: text(Field::Due)?,
        owner: text(Field::Owner)?,
        assignees: words(Field::Assignees)?,
        teams: words(Field::Teams)?,
        body: text(Field::Body)?.map(Start::Text).unwrap_or_default(),
        name: text(Field::Name)?,
    })
}

/// An item that's there, or one of those being made.
#[derive(Clone, Copy)]
enum Known<'p> {
    There(&'p Item),
    Made(usize),
}

/// What's being made, all at once.
struct Making<'n> {
    all: &'n [NewItem],
    ids: Vec<ItemId>,
    titles: Vec<String>,
    places: Vec<String>,
    parents: Vec<Option<Known<'n>>>,
}

impl<'n> Making<'n> {
    fn id(&self, known: Known<'_>) -> ItemId {
        match known {
            Known::There(item) => item.id.clone(),
            Known::Made(n) => self.ids.get(n).cloned().unwrap_or_else(|| ItemId::from("")),
        }
    }

    fn kind(&self, known: Known<'_>) -> Kind {
        match known {
            Known::There(item) => item.kind,
            Known::Made(n) => self.all.get(n).map(|m| m.kind).unwrap_or_default(),
        }
    }

    /// What an item will be in, nearest first; no further than the first one it meets again.
    fn containers(&self, plan: &'n Plan, parent: Known<'n>) -> Vec<ItemId> {
        let mut out = Vec::new();
        let mut at = Some(parent);
        while let Some(known) = at {
            let id = self.id(known);
            if out.contains(&id) {
                break;
            }
            out.push(id);
            at = match known {
                Known::There(item) => {
                    out.extend(plan.ancestors(item).into_iter().rev().map(|i| i.id.clone()));
                    None
                }
                Known::Made(n) => self.parents.get(n).copied().flatten(),
            };
        }
        out
    }

    fn link(&self, known: Known<'_>, from: &str) -> Link {
        let (title, place) = match known {
            Known::There(item) => (item.title.clone(), item.place.to_string()),
            Known::Made(n) => (
                self.titles.get(n).cloned().unwrap_or_default(),
                self.places.get(n).cloned().unwrap_or_default(),
            ),
        };
        Link {
            id: self.id(known).to_string(),
            title,
            path: relative(&place, from),
        }
    }
}

/// Make items, each with the next id, in one change: one of them may be another's parent, or be required by
/// it, by its name.
pub(crate) fn new_items(plan: &'_ Plan, all: &[NewItem]) -> Result<Change> {
    let first = plan.next_number();
    let ids: Vec<ItemId> = (0..all.len() as u64).map(|n| plan.ids.format(first + n)).collect();
    let mut names: HashMap<&str, usize> = HashMap::new();
    for (n, new) in all.iter().enumerate() {
        let Some(name) = new.name.as_deref().map(str::trim) else {
            continue;
        };
        if name.is_empty() || looks_like_id(name) || name.contains(char::is_whitespace) {
            return Err(EditError::NotAName(name.to_owned()));
        }
        if names.insert(name, n).is_some() {
            return Err(EditError::NamedTwice(name.to_owned()));
        }
    }
    let titles = all
        .iter()
        .map(|n| checked_title(&n.title))
        .collect::<Result<Vec<_>>>()?;
    let places = ids
        .iter()
        .zip(&titles)
        .map(|(id, title)| plan.place_for(id, &slug(title, plan.config.random_length())))
        .collect();
    let find = |typed: &str| match names.get(typed.trim()) {
        Some(n) => Ok(Known::Made(*n)),
        None => item(plan, typed).map(Known::There),
    };
    let given = |text: &Option<String>| text.clone().filter(|t| !t.trim().is_empty());
    let parents = all
        .iter()
        .map(|n| given(&n.parent).map(|p| find(&p)).transpose())
        .collect::<Result<Vec<_>>>()?;
    let making = Making {
        all,
        ids,
        titles,
        places,
        parents,
    };

    let mut docs = Vec::new();
    let each = all
        .iter()
        .zip(&making.ids)
        .zip(&making.titles)
        .zip(&making.places)
        .zip(&making.parents);
    for ((((new, id), title), place), parent) in each {
        let parent = *parent;
        let requires = words(&new.requires)
            .iter()
            .map(|r| find(r))
            .collect::<Result<Vec<_>>>()?;
        let mut required: Vec<Known<'_>> = Vec::new();
        for known in requires {
            if !required.iter().any(|r| making.id(*r) == making.id(known)) {
                required.push(known);
            }
        }
        if let Some(parent) = parent {
            let kind = making.kind(parent);
            if !new.kind.parents().contains(&kind) {
                return Err(EditError::Under {
                    kind: new.kind,
                    parent: kind,
                });
            }
            // It will sit inside its parent and every ancestor of that, and a parent always comes after its
            // children, so requiring one of them could never be satisfied.
            let containers = making.containers(plan, parent);
            if let Some(outer) = containers
                .iter()
                .find(|c| required.iter().any(|r| making.id(*r) == **c))
            {
                return Err(EditError::RequiresContainer(outer.clone()));
            }
        }
        let impact = given(&new.impact).map(|i| impact_of(&i)).transpose()?.flatten();
        let total = given(&new.estimate).map(|e| estimate_of(&plan.week, &e)).transpose()?;
        let due = given(&new.due).map(|d| parse_date(d.trim())).transpose()?;
        let owner = given(&new.owner).map(|o| worker(plan, &o)).transpose()?;
        let assignees = unique(
            words(&new.assignees)
                .iter()
                .map(|h| Ok(worker(plan, h)?.to_string()))
                .collect::<Result<Vec<_>>>()?,
        );

        let start = new.body.text(plan, new.kind)?;
        let start = printable(&start);
        let body = if start.trim().is_empty() {
            format!("# {id}: {title}\n")
        } else {
            format!("# {id}: {title}\n\n{}\n", start.trim_matches('\n'))
        };
        let mut doc = Doc::edited(place, None, &format!("---\n---\n\n{body}"))?;
        doc.set(Entry::Id(id.to_string()));
        doc.set(Entry::Title(title.to_owned()));
        doc.set(Entry::Kind(new.kind));
        doc.set(Entry::Status(Status::Todo));
        doc.set(Entry::Parent(parent.map(|p| making.id(p).to_string())));
        let labels = checked_labels(&words(&new.labels))?;
        one_from_each(plan, &labels)?;
        doc.set(Entry::Labels(labels));
        doc.set(Entry::Owner(owner.map(|o| o.to_string())));
        doc.set(Entry::Assignees(assignees));
        doc.set(Entry::Teams(teams_named(plan, &words(&new.teams))?));
        doc.set(Entry::Requires(
            required.iter().map(|r| making.id(*r).to_string()).collect(),
        ));
        doc.set(Entry::Impact(impact));
        doc.set(Entry::Estimate(total.map(|total| Planned { total, remaining: None })));
        doc.set(Entry::Due(due));
        let from = place.rsplit_once('/').map_or("", |(directory, _)| directory);
        doc.set_requires_item(&required.iter().map(|r| making.link(*r, from)).collect::<Vec<_>>());
        docs.push(doc);
    }
    let summary = match making.ids.as_slice() {
        [] => return Err(EditError::NothingToMake),
        [id] => format!("{id}: created"),
        [first, .., last] => format!("{first} to {last}: created, {} items", making.ids.len()),
    };
    Ok(Change {
        created: making.ids,
        ..Change::from_docs(docs, summary)
    })
}
