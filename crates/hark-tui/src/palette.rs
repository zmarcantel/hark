//! What the command palette does: things done now and then, rather than every day.

use std::path::PathBuf;

use super::{
    acts,
    acts::difference,
    dialogs::{Ask, Choose, Confirm, Reading},
    forms::{TeamTyped, person_form, team_form},
    jobs::{Found, Work},
    pages::PageScreen,
    state::{MessageLevel, State, Want},
};
use hark_core::{
    change::archive::{self, ArchiveError},
    change::ops::TeamChange,
    change::request::{Done, Reply, Request},
    format::item::{Handle, ItemId},
    history::questions,
    hooks,
    keys::{Edit, Look},
    people::{self, Person},
    show::render::id_ranges,
    teams::{Team, Teams},
    text,
};

pub struct Command {
    pub title: String,
    pub about: String,
    pub run: fn(&mut State),
}

/// A title, what it's for, and what it does.
type Entry<'a> = (&'a str, &'a str, fn(&mut State));

pub fn commands(state: &State) -> Vec<Command> {
    let stale = format!(
        "In progress, but untouched for {}+ days: search for is:stale",
        state.plan().config.stale_days()
    );
    let theme = format!("Switch to the {} colours", state.theme.other().name);
    let all: [Entry<'_>; 24] = [
        (
            "Start a branch",
            "Make a branch for the selected item and claim it, or go to the one it has",
            |state| {
                let item = state.about();
                acts::act(state, Edit::Branch, item, false);
            },
        ),
        ("Catch-up", "Where you were, and what happened since", |state| {
            state.open(PageScreen::new(Look::CatchUp))
        }),
        (
            "Standup",
            "What changed since the last working day, and where things stand",
            |state| state.open(PageScreen::new(Look::Standup)),
        ),
        ("Stack", "Open work in steps, by what has to come before it", |state| {
            state.open(PageScreen::new(Look::Stack))
        }),
        ("Coverage", "Which parts of the design documents have items", |state| {
            state.open(PageScreen::new(Look::Coverage))
        }),
        (
            "Install git hooks",
            "Commit trailers like Fixes: T00012 update the plan, and ids that collide after a pull are fixed",
            install_hooks,
        ),
        (
            "Uninstall git hooks",
            concat!("Take ", hark_core::name!(), " out of this repository's git hooks"),
            uninstall_hooks,
        ),
        (
            "Archive finished work",
            "Move finished trees nothing open needs into .plan/archive/, out of every view",
            archive_finished,
        ),
        (
            "Unarchive an item",
            "Bring an archived item back, with its whole tree",
            unarchive_item,
        ),
        (
            "Renumber items",
            "Give items new ids, fixing every reference: ids, a range like T00010..T00018, or a file name",
            renumber_items,
        ),
        ("Add a person", "Add someone to .plan/people.yml", |state| {
            add_person(state, false)
        }),
        (
            "Add yourself",
            "Add yourself to people.yml, from git's name and email",
            |state| add_person(state, true),
        ),
        (
            "Edit a person",
            "Change someone's handle, name, emails, or usernames",
            edit_person,
        ),
        (
            "Remove a person",
            "Take someone out of people.yml, once nothing names them",
            remove_person,
        ),
        (
            "Add a team",
            "Add a team to .plan/teams.yml, with who is in it",
            |state| {
                let title = "Add a team".to_owned();
                state.open(team_form(title, &Team::default(), add_team));
            },
        ),
        ("Edit a team", "Change a team's name, members, or leads", edit_team),
        (
            "Remove a team",
            "Take a team out, or merge it into another with its people and items",
            remove_team,
        ),
        (
            "Workload",
            "How much work each person has left, or each team that's shown, by milestone",
            |state| state.open(Reading::workload(state)),
        ),
        ("Find stale work", &stale, find_stale),
        ("Change the theme", &theme, |state| state.theme = state.theme.other()),
        ("Keys", "Every key, and what it does", |state| {
            state.open(Reading::keys(state))
        }),
        ("Messages", "Every message so far, newest first", |state| {
            state.open(Reading::messages(state))
        }),
        (
            "Save a screenshot",
            "What's on screen, as an SVG in the current directory",
            |state| state.wants.push(Want::Screenshot),
        ),
        ("Quit", "Leave the terminal UI", |state| state.quit = true),
    ];
    all.into_iter()
        .map(|(title, about, run)| Command {
            title: title.to_owned(),
            about: about.to_owned(),
            run,
        })
        .collect()
}

/// The repository that the plan is in, which needn't be the one of the current directory.
fn repository(state: &State) -> PathBuf {
    state
        .plan()
        .root
        .parent()
        .map(std::path::Path::to_owned)
        .unwrap_or_default()
}

// -- hooks -----------------------------------------------------------------------------------------

fn install_hooks(state: &mut State) {
    match hooks::install(&repository(state)) {
        Err(why) => state.error(format!("Couldn't install the hooks: {why}")),
        Ok(installed) => {
            let old = hark_core::git::too_old();
            let partly = old.is_some() || installed.iter().any(hooks::Installed::is_left_out);
            let head = if installed.iter().any(hooks::Installed::is_left_out) {
                "Some git hooks weren't installed."
            } else {
                "Git hooks installed."
            };
            let head = text::join([head.to_owned()].into_iter().chain(old), "\n");
            let said = format!("{head}\n{}", text::join(installed, "\n"));
            state.say(
                if partly {
                    MessageLevel::Warning
                } else {
                    MessageLevel::Information
                },
                said,
            );
        }
    }
}

fn uninstall_hooks(state: &mut State) {
    match hooks::uninstall(&repository(state)) {
        Err(why) => state.error(format!("Couldn't uninstall the hooks: {why}")),
        Ok(gone) if gone.is_empty() => state.tell(format!("{} wasn't in this repository's hooks.", hark_core::NAME)),
        Ok(gone) => state.tell(gone.join("\n")),
    }
}

// -- the archive -----------------------------------------------------------------------------------

fn archive_finished(state: &mut State) {
    if state.plan().len() >= super::state::BIG {
        state.tell("Finding what can be archived…");
    }
    state.spawn(Work::Archivable, |plan| {
        let found = archive::archivable_ids(plan);
        Found::Archivable(found)
    });
}

pub fn offer_to_archive(state: &mut State, found: Result<Vec<ItemId>, ArchiveError>) {
    let ids = match found {
        Ok(ids) => ids,
        Err(why) => return state.error(why.to_string()),
    };
    if ids.is_empty() {
        return state.tell(
            "Nothing to archive yet: a top-level item can go once it and everything under it are finished, and no open work requires \
             any of it.",
        );
    }
    let asked = text::join(&ids, " ");
    let detail = format!(
        "{}\n{} unarchive brings any back.",
        id_ranges(&state.plan().ids, &ids),
        hark_core::NAME
    );
    state.open(
        Confirm::new(
            format!("Archive {}?", text::count(ids.len(), "finished item")),
            detail,
            move |state, yes| {
                if yes {
                    // Those that were asked about, and not what else is finished by now.
                    relocate(state, "Archived", &Request::Archive(Some(asked.as_str().into())));
                }
            },
        )
        .danger(),
    );
}

/// Ask for something that undo doesn't take back. None if it was refused, which is said.
fn for_good(state: &mut State, request: &Request) -> Option<Done> {
    match state.apply_without_undo(request) {
        Ok(Reply::Done(done)) => Some(done),
        Ok(Reply::Question(_)) => None, // none of these asks anything
        Err(why) => {
            state.error(format!("Not changed: {why}"));
            None
        }
    }
}

/// Move items to or from the archive. Whether it could.
fn relocate(state: &mut State, did: &str, request: &Request) -> bool {
    let Some(done) = for_good(state, request) else {
        return false;
    };
    let mut said = vec![format!(
        "{did} {}: {}",
        text::count(done.moved.len(), "item"),
        id_ranges(&state.plan().ids, &done.moved)
    )];
    said.extend(done.notes.iter().map(|n| format!("check: {n}")));
    state.tell(said.join("\n"));
    true
}

fn unarchive_item(state: &mut State) {
    if state.plan().archived().is_empty() {
        return state.tell("Nothing is archived.");
    }
    state.open(
        Ask::new(
            "Unarchive which item?",
            "",
            "An archived id; its whole tree comes back.",
            |state, typed| {
                typed.trim().is_empty() || relocate(state, "Brought back", &Request::Unarchive(typed.into()))
            },
        )
        .enter("brings it back"),
    );
}

// -- new ids ---------------------------------------------------------------------------------------

/// What was typed, with `to` and a first id at its end or not.
fn renumbering(typed: &str) -> Request<'static> {
    let words: Vec<&str> = typed.split_whitespace().collect();
    let (items, to) = match words.iter().position(|w| *w == "to") {
        Some(at) => (
            words.iter().take(at).copied().collect(),
            Some(text::join(words.iter().skip(at + 1), " ")),
        ),
        None => (words, None),
    };
    Request::Renumber {
        items: text::join(items, " ").into(),
        to: to.map(Into::into),
    }
}

fn moves(done: &Done) -> impl Iterator<Item = String> {
    done.renumbered.iter().map(ToString::to_string)
}

/// Work out the moves, show them, and make them only on a yes: references change all over.
fn renumber_items(state: &mut State) {
    let hint = "Ids, a range like T00010..T00018, or a file name. Add `to T00060` to choose the first new id.";
    state.open(
        Ask::new("Renumber which items?", "", hint, |state, typed| {
            if typed.trim().is_empty() {
                return true;
            }
            let request = renumbering(&typed);
            let would = match state.preview(&request) {
                Ok(Reply::Done(would)) => would,
                Ok(Reply::Question(_)) => return false,
                Err(why) => {
                    state.error(why.to_string());
                    return false;
                }
            };
            let many = would.renumbered.len();
            let mut shown: Vec<String> = moves(&would).take(10).collect();
            if many > shown.len() {
                shown.push(format!("and {} more", many - shown.len()));
            }
            let question = format!("Renumber {}?", text::count(many, "item"));
            state.open(
                Confirm::new(question, shown.join("\n"), move |state, yes| {
                    if !yes {
                        state.tell("Nothing changed.");
                    } else if let Some(done) = for_good(state, &request) {
                        let said = moves(&done).chain(done.notes.iter().map(|n| format!("check: {n}")));
                        state.tell(text::join(said, "\n"));
                    }
                })
                .danger(),
            );
            true
        })
        .enter("goes on"),
    );
}

// -- people ----------------------------------------------------------------------------------------

fn save_person(state: &mut State, person: Person, was: Option<&Person>) -> bool {
    let label = person.label();
    let saved = for_good(
        state,
        &Request::SavePerson {
            person: Box::new(person),
            was: was.cloned().map(Box::new),
        },
    )
    .is_some();
    if saved {
        state.tell(format!("Saved {label}."));
    }
    saved
}

fn add_person(state: &mut State, me: bool) {
    let nobody = Person::default();
    let (title, start) = if me {
        ("Add yourself", people::me_from(&*state.plan().history, nobody))
    } else {
        ("Add a person", nobody)
    };
    state.open(person_form(title.to_owned(), &start, |state, person| {
        save_person(state, person, None)
    }));
}

fn pick(state: &mut State, prompt: &str, then: impl Fn(&mut State, String) + 'static) {
    if state
        .plan()
        .people
        .as_ref()
        .is_none_or(hark_core::people::People::is_empty)
    {
        return state.warn("No one is defined yet: add someone first.");
    }
    let choose = Choose::new(state, prompt, &[], true, move |state, who| {
        who.into_iter().take(1).for_each(|h| then(state, h));
        true
    })
    .enter(state, "goes on");
    state.open(choose);
}

fn edit_person(state: &mut State) {
    pick(state, "Edit whom?", |state, handle| {
        let plan = state.plan().clone();
        let Some(person) = plan.people.as_ref().and_then(|p| p.get(&handle)) else {
            return;
        };
        let was = person.clone();
        state.open(person_form(format!("Edit {handle}"), person, move |state, person| {
            save_person(state, person, Some(&was))
        }));
    });
}

fn remove_person(state: &mut State) {
    pick(state, "Remove whom?", |state, handle| {
        let question = format!("Remove {handle} from people.yml?");
        state.open(
            Confirm::new(question, "Refused while any item names them.", move |state, yes| {
                if !yes {
                    state.tell("Nothing changed.");
                } else if for_good(state, &Request::RemovePerson(handle.as_str().into())).is_some() {
                    state.tell(format!("Removed {handle}."));
                }
            })
            .danger(),
        );
    });
}

// -- teams -----------------------------------------------------------------------------------------

fn add_team(state: &mut State, typed: TeamTyped) -> bool {
    let change = TeamChange::Add {
        name: typed.name,
        members: typed.members.join(" "),
        leads: typed.leads.join(" "),
    };
    state.apply(&Request::Team(change)).is_some()
}

fn pick_team(state: &mut State, prompt: &str, then: impl Fn(&mut State, &Team) + 'static) {
    if state.plan().teams.as_ref().is_none_or(Teams::is_empty) {
        return state.warn("No teams are defined yet: add one first.");
    }
    let choose = Choose::teams(state, prompt, &[], true, move |state, names| {
        let plan = state.plan().clone();
        let named = names.first().and_then(|name| plan.teams.as_ref()?.named(name));
        named.into_iter().for_each(|team| then(state, team));
        true
    })
    .enter(state, "goes on");
    state.open(choose);
}

fn edit_team(state: &mut State) {
    pick_team(state, "Edit which team?", |state, team| {
        let was = team.clone();
        state.open(team_form(format!("Edit {}", team.name), team, move |state, typed| {
            let handles = |all: &[Handle]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
            let (add_members, remove_members) = difference(&handles(&was.members), &typed.members);
            let (add_leads, remove_leads) = difference(&handles(&was.leads), &typed.leads);
            let rename = (typed.name != was.name).then_some(typed.name);
            let all = [&add_members, &remove_members, &add_leads, &remove_leads];
            if rename.is_none() && all.into_iter().all(String::is_empty) {
                state.tell("No change.");
                return true;
            }
            let change = TeamChange::Edit {
                name: was.name.clone(),
                add_members,
                remove_members,
                add_leads,
                remove_leads,
                rename,
            };
            state.apply(&Request::Team(change)).is_some()
        }));
    });
}

fn remove_team(state: &mut State) {
    pick_team(state, "Remove which team?", |state, team| {
        let name = team.name.clone();
        let prompt = format!("Merge {name} into which team? Empty only removes it, if no item has it.");
        let choose = Choose::teams(state, prompt, &[], true, move |state, into| {
            let change = TeamChange::Remove {
                name: name.clone(),
                into: into.first().cloned(),
            };
            state.apply(&Request::Team(change)).is_some()
        });
        state.open(choose);
    });
}

fn find_stale(state: &mut State) {
    state.wants.push(Want::Home);
    state.search_for("is:stale");
    let many = questions::stale(state.plan()).len();
    let days = state.plan().config.stale_days();
    state.tell(if many == 0 {
        "Nothing is stale.".to_owned()
    } else {
        format!(
            "{}: in progress, untouched {days}+ days.",
            text::count(many, "stale item")
        )
    });
}
