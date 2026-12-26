//! Who an item involves, and the people file.

use super::*;

/// A handle as typed, checked: someone in people.yml, or `me` for whoever is running hark.
pub fn person(plan: &Plan, typed: &str) -> Result<Handle> {
    let handle = typed.trim().trim_start_matches('@').to_lowercase();
    if handle == people::ME {
        return plan.me().map_err(EditError::Me);
    }
    let Some(people) = &plan.people else {
        return Err(EditError::NobodyYet(handle));
    };
    if people.contains(&handle) {
        return Ok(Handle::from(handle.as_str()));
    }
    let mut known: Vec<&str> = people.iter().map(|p| p.handle.as_str()).collect();
    known.sort_unstable();
    let meant = people.by_username(&handle).map(|(person, username)| {
        let on = username
            .service
            .as_ref()
            .map(|s| format!(" on {s}"))
            .unwrap_or_default();
        format!(", but it's {}'s username{on}", person.handle)
    });
    Err(EditError::NoPerson {
        handle,
        meant: meant.unwrap_or_default(),
        known: if known.is_empty() {
            "nobody yet".to_owned()
        } else {
            known.join(", ")
        },
    })
}

/// Someone to give work to: not one who has left.
pub(crate) fn worker(plan: &Plan, typed: &str) -> Result<Handle> {
    let who = person(plan, typed)?;
    let left = plan.people.as_ref().and_then(|p| p.get(&who)?.left);
    match left.filter(|_| plan.is_gone(&who)) {
        Some(day) => Err(EditError::Gone { who, day }),
        None => Ok(who),
    }
}

/// Someone to do an item, or a team, for whoever in it takes it up.
fn doer(plan: &Plan, typed: &str) -> Result<Handle> {
    let name = typed.trim().trim_start_matches('@').to_lowercase();
    match plan.team_called(&name) {
        Some(team) if name != people::ME => Ok(Handle::from(team.name.as_str())),
        _ => worker(plan, typed),
    }
}

/// Those named to do something, each once; or nobody.
pub(crate) fn workers_named(plan: &Plan, typed: &[String]) -> Result<Vec<Handle>> {
    if typed.iter().all(|h| is_nobody(plan, h)) {
        return Ok(Vec::new());
    }
    let mut out: Vec<Handle> = Vec::new();
    for one in typed {
        let who = doer(plan, one)?;
        if !out.contains(&who) {
            out.push(who);
        }
    }
    Ok(out)
}

/// `none`, as in a search: nobody, unless someone is called that.
pub(super) fn is_nobody(plan: &Plan, typed: &str) -> bool {
    let typed = typed.trim();
    typed.is_empty() || (typed.eq_ignore_ascii_case(NONE) && !plan.people.as_ref().is_some_and(|p| p.contains(NONE)))
}

pub(crate) fn set_owner(plan: &Plan, item: &Item, typed: Option<&str>) -> Result<Change> {
    let owner = typed
        .filter(|t| !is_nobody(plan, t))
        .map(|t| {
            let is_theirs = |who: &Handle| item.owner.as_ref() == Some(who);
            person(plan, t)
                .ok()
                .filter(is_theirs)
                .map_or_else(|| worker(plan, t), Ok)
        })
        .transpose()?;
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Owner(owner.as_ref().map(ToString::to_string)));
    let now = owner.map_or_else(|| "no owner".to_owned(), |o| format!("owned by {o}"));
    Ok(Change::from_docs([doc], format!("{}: {now}", item.id)))
}

/// How to change who's assigned to an item, or watching it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NewPeople {
    Change { add: Vec<String>, remove: Vec<String> },
    Replace(Vec<String>),
}

pub(crate) fn set_people(plan: &Plan, item: &Item, role: Role, new: &NewPeople) -> Result<Change> {
    let (field, entry): (Field, fn(Vec<String>) -> Entry) = match role {
        Role::Assignee => (Field::Assignees, Entry::Assignees),
        Role::Watcher => (Field::Watchers, Entry::Watchers),
        _ => return Err(EditError::NotPeople),
    };
    let mut doc = doc_to_change(plan, item)?;
    let named = |typed: &[String]| {
        let who = |h: &String| match role {
            Role::Assignee if plan.team_called(&h.trim_start_matches('@').to_lowercase()).is_some() => doer(plan, h),
            _ => person(plan, h),
        };
        typed
            .iter()
            .map(|h| Ok(who(h)?.to_string()))
            .collect::<Result<Vec<_>>>()
    };
    // Someone who has left may stay on what they had, and is given nothing more.
    let given = |typed: &[String]| {
        let named = named(typed)?;
        let there = doc.list(field);
        let new = named.iter().filter(|h| role == Role::Assignee && !there.contains(h));
        new.map(|h| doer(plan, h)).collect::<Result<Vec<_>>>()?;
        Ok::<_, EditError>(named)
    };
    let now = match new {
        NewPeople::Replace(all) if all.iter().all(|h| is_nobody(plan, h)) => Vec::new(),
        NewPeople::Replace(all) => unique(given(all)?),
        NewPeople::Change { add, remove } => {
            let current = doc.list(field);
            // Someone who's there can be taken off whether or not people.yml has them.
            let (known, others): (Vec<String>, Vec<String>) = remove.iter().cloned().partition(|h| current.contains(h));
            let (add, remove) = (given(add)?, [known, named(&others)?].concat());
            let kept = current.iter().filter(|h| !remove.contains(h));
            unique(
                kept.cloned()
                    .chain(add.iter().filter(|h| !current.contains(h)).cloned()),
            )
        }
    };
    let said = if now.is_empty() { NONE.to_owned() } else { now.join(" ") };
    doc.set(entry(now));
    Ok(Change::from_docs(
        [doc],
        format!("{}: {} {said}", item.id, field.name()),
    ))
}

/// `person`, edited from `was`, with what someone else has changed since. Refused if that's in the same
/// field.
fn changed_person(now: &Person, was: &Person, person: &Person) -> Result<Person> {
    fn field<T: PartialEq + Clone>(now: &T, was: &T, new: &T) -> Option<T> {
        if new == was || new == now {
            Some(now.clone())
        } else {
            (now == was).then(|| new.clone())
        }
    }
    let clash = |field: &'static str| EditError::PersonChanged {
        handle: was.handle.clone(),
        field,
    };
    // Written again, a field would lose the mistake in it, and with it what was meant.
    let changed = person.changed_from(was);
    if let Some(field) = changed.into_iter().find(|f| *f != "left" && now.mistaken.contains(f)) {
        return Err(EditError::PersonMistaken {
            handle: was.handle.clone(),
            field,
        });
    }
    Ok(Person {
        mistaken: Vec::new(),
        work: field(&now.work, &was.work, &person.work).ok_or_else(|| clash("work"))?,
        away: field(&now.away, &was.away, &person.away).ok_or_else(|| clash("away"))?,
        handle: person.handle.clone(),
        name: field(&now.name, &was.name, &person.name).ok_or_else(|| clash("name"))?,
        emails: field(&now.emails, &was.emails, &person.emails).ok_or_else(|| clash("emails"))?,
        usernames: field(&now.usernames, &was.usernames, &person.usernames).ok_or_else(|| clash("username"))?,
        left: field(&now.left, &was.left, &person.left).ok_or_else(|| clash("left"))?,
    })
}

/// Add a person, or change the one who was `was` when the edit began, renaming them everywhere if the
/// handle changed.
pub(crate) fn save_person(plan: &Plan, person: &Person, was: Option<&Person>) -> Result<Change> {
    let merged = match was {
        Some(was) => {
            let now = plan.people.as_ref().and_then(|p| p.get(&was.handle));
            Some(changed_person(
                now.ok_or_else(|| EditError::PersonMissing(was.handle.clone()))?,
                was,
                person,
            )?)
        }
        None => None,
    };
    let person = merged.as_ref().unwrap_or(person);
    let old = was.and_then(|was| plan.people.as_ref()?.get(&was.handle));
    let was = was.map(|w| w.handle.as_str());
    let there = |handle: &str| plan.people.as_ref().is_some_and(|p| p.contains(handle));
    match was {
        None if there(&person.handle) => return Err(EditError::PersonThere(person.handle.clone())),
        Some(was) if was != person.handle && there(&person.handle) => {
            return Err(EditError::HandleTaken(person.handle.clone()));
        }
        _ => {}
    }
    let mut change = people_change(&*plan.storage, |text| people::with_person(text, person, old))?;
    if let Some(was) = was.filter(|w| *w != person.handle) {
        let before = plan.storage.documents()?;
        let in_item = |place: &str| Place::from(place).area() != Area::Other;
        let after = bulk::rewritten(&before, |place, text| {
            in_item(place).then(|| people::rename_in_item(text, was, &person.handle))
        });
        change
            .files
            .extend(Change::between(&before, &after, String::new()).files);
        change.files.extend(renamed_in_teams(plan, was, &person.handle)?.files);
    }
    Ok(change)
}

/// Add days that someone is away, or take away some that they were to be. What's over goes when more is added, but for
/// the latest, which says when they were last back.
pub(crate) fn set_away(plan: &Plan, who: &str, days: &[Days], back: bool) -> Result<Change> {
    let person = plan.people.as_ref().and_then(|p| p.get(who));
    let was = person.ok_or_else(|| EditError::PersonMissing(who.to_owned()))?;
    let mut now = was.clone();
    let mut hint = None;
    let summary = if back {
        if let Some(not) = days.iter().find(|d| !was.away.contains(d)) {
            return Err(EditError::NotAway {
                who: who.to_owned(),
                days: not.to_string(),
                there: was.away.iter().map(ToString::to_string).collect(),
            });
        }
        now.away.retain(|d| !days.contains(d));
        format!("{who}: no longer away {}", text::join(days, ", "))
    } else {
        now.away.extend(days.iter().filter(|d| !was.away.contains(d)));
        now.away.sort_by_key(|d| (d.first, d.last));
        let latest = now.away.iter().map(|d| d.last).filter(|last| *last < plan.today).max();
        now.away.retain(|d| Some(d.last) >= latest);
        now.away.dedup();
        let (kept, over): (Vec<&Days>, Vec<&Days>) = days.iter().partition(|d| now.away.contains(d));
        if !over.is_empty() {
            let is = if over.len() == 1 { "is over" } else { "are over" };
            let over = text::join(over, ", ");
            hint = Some(format!(
                "{over} {is} and left out: of days that are over, only the latest are kept"
            ));
        }
        if kept.is_empty() {
            format!("{who}: no days added")
        } else {
            format!("{who}: away {}", text::join(kept, ", "))
        }
    };
    let mut change = save_person(plan, &now, Some(was))?;
    change.summary = summary;
    change.hint = hint;
    Ok(change)
}

/// Take someone out of people.yml. Refused while any item still names them.
pub(crate) fn remove_person(plan: &Plan, handle: &str) -> Result<Change> {
    if !plan.people.as_ref().is_some_and(|p| p.contains(handle)) {
        return Err(EditError::PersonMissing(handle.to_owned()));
    }
    let by: Vec<String> = plan
        .items()
        .filter(|i| i.named().any(|h| h.as_str() == handle))
        .map(|i| i.id.to_string())
        .collect();
    if !by.is_empty() {
        return Err(EditError::StillNamed {
            handle: handle.to_owned(),
            by,
        });
    }
    let teams = plan.teams.iter().flat_map(|t| t.iter()).filter(|t| t.has(handle));
    let teams: Vec<String> = teams.map(|t| t.name.clone()).collect();
    if !teams.is_empty() {
        return Err(EditError::InTeams {
            handle: handle.to_owned(),
            teams,
        });
    }
    people_change(&*plan.storage, |text| people::replace_entry(text, handle, None, &[]))
}

fn people_change(storage: &dyn Storage, edit: impl Fn(&str) -> String) -> Result<Change> {
    let before = storage.read(PEOPLE_FILE).map_err(DocError::File)?;
    let text = match &before {
        Some(data) => Text::decode(data).ok_or_else(|| DocError::NotText(PEOPLE_FILE.to_owned()))?,
        None => Text::default(),
    };
    let after = text.holding(edit(&text.text)).bytes();
    let file = crate::change::FileChange {
        before,
        after: Some(after),
    };
    Ok(Change {
        files: BTreeMap::from([(Place::from(PEOPLE_FILE), file)]),
        ..Change::default()
    })
}
