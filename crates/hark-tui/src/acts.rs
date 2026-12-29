//! The changes a key makes to an item. Each is built by `ops` and applied through `State`, so that it goes
//! through the same checks as a command's.

use std::{cell::RefCell, rc::Rc};

use super::{
    body::BodyEditor,
    dialogs::{Ask, Choose, Confirm, Pick},
    forms::{ItemBox, LabelsForm, NewForm, PickItem, StatusForm, To},
    item::ItemScreen,
    state::{Outside, State, Want},
};
use hark_core::{
    change::Change,
    change::branch::{self, ItemBranch, There},
    change::ops::{self, EditError, NewWait, Part, words},
    change::request::{Done, ItemChange, Items, Question, Refused, Reply, Request, Who},
    config::Editor,
    format::item::{Impact, ItemId, Role, Status},
    format::wait::WaitKind,
    git,
    keys::{Edit, Global},
    people::PEOPLE_FILE,
    plan::{Item, Plan},
    storage::files,
    text,
};

/// Do what a key asks to the item the cursor is on.
pub fn act(state: &mut State, edit: Edit, current: Option<ItemId>, just_made: bool) {
    match edit {
        Edit::Undo => state.undo(),
        Edit::Redo => state.redo(),
        Edit::Go => go(state),
        Edit::New => new(state, current, false, just_made),
        Edit::NewTop => new(state, current, true, just_made),
        _ => {
            let plan = state.plan().clone();
            match current.as_ref().and_then(|i| plan.get(i)) {
                Some(item) => on_item(state, edit, &plan, item),
                None => state.warn("Select an item first."),
            }
        }
    }
}

/// What changes the item the cursor is on.
fn on_item(state: &mut State, edit: Edit, plan: &Plan, item: &Item) {
    let edit = match edit {
        Edit::Body if plan.config.editor() == Editor::External => Edit::InEditor,
        other => other,
    };
    match edit {
        Edit::Status => status(state, item),
        Edit::Body => BodyEditor::open(state, &item.id),
        Edit::InEditor => match ops::text_of(plan, item, &Part::File) {
            Ok(text) => state.wants.push(Want::Edit(Outside {
                item: item.id.clone(),
                name: item.name().to_owned(),
                original: text.clone(),
                text,
            })),
            Err(why) => state.error(format!("Can't edit {}: {why}", item.id)),
        },
        Edit::Title => retitle(state, item),
        Edit::Drop => {
            let items = Items::from(item);
            ask_to(
                "drops it",
                state,
                format!("Drop {}: why?", item.id),
                "",
                "Recorded under ## Notes.",
                move |reason| Some(ItemChange::Drop { reason: reason.into() }.to(items.clone())),
            );
        }
        Edit::Duplicate => {
            let items = Items::from(item);
            ask_to(
                "creates it",
                state,
                format!("{} is a duplicate of", item.id),
                "",
                "An id, like T00003. This one is dropped, and what requires it requires that.",
                move |of| (!of.is_empty()).then(|| ItemChange::Duplicate { of: of.into() }.to(items.clone())),
            );
        }
        Edit::Move => move_under(state, plan, item),
        Edit::Require => {
            let items = Items::from(item);
            ask(
                state,
                format!("{} requires", item.id),
                "",
                "Ids, like T00003 T00005; or 'event supplier delivers 2027-03-03', 'link github:acme/parser#12 streaming', or 'hold no budget', each with a day or without.",
                move |typed| {
                    let change = match wait(typed) {
                        Some(new) => ItemChange::Wait(new),
                        None => ItemChange::Require { on: typed.into() },
                    };
                    (!typed.is_empty()).then(|| change.to(items.clone()))
                },
            );
        }
        Edit::Unrequire => unrequire(state, plan, item),
        Edit::Impact => {
            let items = Items::from(item);
            let sizes = Impact::ALL.iter().rev().map(|i| (Some(*i), i.word().to_owned()));
            state.open(Pick::new(
                format!("Impact of {}", item.id),
                sizes.chain([(None, "none".to_owned())]).collect(),
                // From the middle, each is a press or two away.
                Some(&item.impact.or(Some(Impact::M))),
                move |state, impact: Option<Impact>| {
                    let impact = impact.map(|i| i.word().into());
                    state.apply(&ItemChange::Impact { impact }.to(items.clone()));
                },
            ));
        }
        Edit::Estimate => estimate(state, item),
        Edit::Due => {
            let (items, due) = (Items::from(item), item.due.map(|d| d.to_string()).unwrap_or_default());
            ask(
                state,
                format!("Due date for {}", item.id),
                &due,
                "Like 2027-02-26. Empty to clear.",
                move |date| {
                    let date = (!date.trim().is_empty()).then(|| date.into());
                    Some(ItemChange::Due { date }.to(items.clone()))
                },
            );
        }
        Edit::Labels if !plan.config.label_groups().is_empty() => {
            let (items, had) = (Items::from(item), item.labels.clone());
            state.open(LabelsForm::new(plan, item, move |state, wanted| {
                let (add, remove) = difference(&had, &wanted);
                if add.is_empty() && remove.is_empty() {
                    return true;
                }
                let change = ItemChange::Labels {
                    add: add.into(),
                    remove: remove.into(),
                    swap: false,
                };
                state.apply(&change.to(items.clone())).is_some()
            }));
        }
        Edit::Labels => {
            let (items, had) = (Items::from(item), item.labels.clone());
            ask(
                state,
                format!("Labels for {}", item.id),
                &had.join(" "),
                "Separated by spaces.",
                move |typed| {
                    let (add, remove) = difference(&had, &words(typed));
                    let any = !add.is_empty() || !remove.is_empty();
                    any.then(|| {
                        ItemChange::Labels {
                            add: add.into(),
                            remove: remove.into(),
                            swap: false,
                        }
                        .to(items.clone())
                    })
                },
            );
        }
        Edit::Assign => choose(state, item, Role::Assignee),
        Edit::People => people(state, item),
        Edit::Watch => watch(state, item),
        Edit::Branch => branch(state, plan, item),
        // Done without an item, before this.
        Edit::Undo | Edit::Redo | Edit::Go | Edit::New | Edit::NewTop => {}
    }
}

/// What was added to a list and what was taken out, to be asked for as that: so that what someone else
/// adds or takes out meanwhile isn't undone by it.
pub(super) fn difference(had: &[String], wanted: &[String]) -> (String, String) {
    let without = |some: &[String], others: &[String]| text::join(some.iter().filter(|s| !others.contains(s)), " ");
    (without(wanted, had), without(had, wanted))
}

/// Ask for a line of text and for the change it means, if any. One that's refused leaves the dialog open,
/// with the text as it was typed and the reason showing. Left as it was, it asks for nothing: what it
/// showed may no longer be what's there.
fn ask(
    state: &mut State,
    prompt: String,
    value: &str,
    hint: &str,
    request: impl Fn(&str) -> Option<Request> + 'static,
) {
    ask_to("saves", state, prompt, value, hint, request);
}

/// The same, and what enter does.
fn ask_to(
    enter: &'static str,
    state: &mut State,
    prompt: String,
    value: &str,
    hint: &str,
    request: impl Fn(&str) -> Option<Request> + 'static,
) {
    let shown = value.to_owned();
    state.open(
        Ask::new(prompt, value, hint, move |state, typed| {
            let typed = typed.trim();
            if !shown.is_empty() && typed == shown {
                return true;
            }
            request(typed).is_none_or(|r| state.apply(&r).is_some())
        })
        .enter(enter),
    );
}

// -- branches --------------------------------------------------------------------------------------

/// Make a branch for an item and go to it, or go to the one it has: files change with that, so it's asked first.
fn branch(state: &mut State, plan: &Plan, item: &Item) {
    if let Err(why) = git::output(Some(&plan.root), &["rev-parse", "--git-dir"]) {
        return state.error(format!("{}.", text::capitalized(&why.to_string())));
    }
    let branch = match ItemBranch::of(plan, item, None) {
        Ok(branch) => branch,
        Err(why) => return state.error(format!("{}.", text::capitalized(&why.to_string()))),
    };
    let here = branch::current(plan);
    if here.as_ref() == Some(&branch.name) {
        return state.tell(format!("You're on {} already.", branch.name));
    }
    let taken = branch.check_can_start(plan, item).err();
    let id = &item.id;
    let (question, detail) = match branch.there {
        There::Here => (format!("Go to {}?", branch.name), "It's there already.".to_owned()),
        There::Pushed => (
            format!("Go to {}?", branch.name),
            "It's on a remote already: this makes one here that follows it.".to_owned(),
        ),
        There::No => {
            let from = here.unwrap_or_else(|| "the commit that's checked out".to_owned());
            let claims = format!("It starts from {from}, and {id} is then yours, and in progress.");
            (format!("Make {}, and go to it?", branch.name), claims)
        }
    };
    let taken_by = taken.as_ref().map(|why| format!("{why}."));
    let detail = text::join(taken_by.into_iter().chain([detail]).chain(branch.others.clone()), "\n");
    let is_taken = taken.is_some();
    let ask = Confirm::new(question, detail, move |state, yes| {
        if yes {
            state.go_to(&branch, is_taken);
        }
    });
    state.open(if is_taken { ask.danger() } else { ask });
}

// -- status ----------------------------------------------------------------------------------------

fn status(state: &mut State, item: &Item) {
    let items = Items::from(item);
    let form = StatusForm::new(state, item, move |state, (to, assign)| {
        let (status, cascade) = match to {
            To::Status(status) => (status, false),
            To::All => (Status::Done, true),
        };
        let request = |force| {
            ItemChange::Status {
                status: (status.word().to_owned()).into(),
                cascade,
                answers: Vec::new(),
                on: None,
                assign: assign.clone(),
                force,
            }
            .to(items.clone())
        };
        // Someone else's isn't started by accident, and may be on purpose.
        if status == Status::InProgress
            && let Err(Refused::Edit(EditError::Taken { id, why })) = state.preview(&request(false))
        {
            let forced = request(true);
            let ask = Confirm::new(
                format!("Start {id} all the same?"),
                format!("It {why}."),
                move |state, yes| {
                    if yes {
                        set_status(state, forced.clone());
                    }
                },
            );
            state.open(ask.danger());
            return true;
        }
        set_status(state, request(false))
    });
    state.open(form);
}

/// Set a status, asking first for the answer to each decision that needs one. Nothing is written until
/// all are answered; leaving any of them leaves everything as it was. Whether it could: if not, the last
/// question stays open with its answer.
fn set_status(state: &mut State, request: Request<'static>) -> bool {
    match state.apply(&request) {
        Some(Reply::Question(Question::Answers(decisions))) => ask_next(state, request, decisions, Vec::new()),
        reply => reply.is_some(),
    }
}

fn ask_next(
    state: &mut State,
    request: Request<'static>,
    waiting: Vec<ItemId>,
    answers: Vec<(String, String)>,
) -> bool {
    let Some(next) = waiting.get(answers.len()).cloned() else {
        return set_status(state, request.answered(answers));
    };
    let plan = state.plan().clone();
    let Some(decision) = plan.get(&next) else {
        state.warn(format!("{next} is gone, so nothing was changed."));
        return true;
    };
    let name = decision.name().to_owned();
    let place = if waiting.len() > 1 {
        format!("Decision {} of {}. ", answers.len() + 1, waiting.len())
    } else {
        String::new()
    };
    let about = ops::question(&plan, decision);
    let about = if about.is_empty() {
        about
    } else {
        format!("{about}\n\n")
    };
    let (begun, begun_with, many) = (!answers.is_empty(), answers.len(), waiting.len());
    let hint = format!("{about}{place}What was decided? It goes under ## Outcome.");
    let ask = Ask::new(format!("{next}  {}", decision.title), "", hint, move |state, typed| {
        if typed.trim().is_empty() {
            return false;
        }
        let answers = answers.iter().cloned().chain([(name.clone(), typed)]).collect();
        ask_next(state, request.clone(), waiting.clone(), answers)
    });
    let last = begun_with + 1 == many;
    let ask = ask
        .or_say("Nothing changed.")
        .enter(if last { "saves" } else { "goes on" });
    state.open(if begun {
        ask.or_lose("Your answers so far will be lost.")
    } else {
        ask
    });
    true
}

// -- where it is, and what it's called ----------------------------------------------------------------

fn retitle(state: &mut State, item: &Item) {
    let (id, name, had) = (item.id.clone(), item.name().to_owned(), item.title.clone());
    state.open(Ask::new(
        format!("Title of {id}"),
        &item.title,
        "The filename stays as it is.",
        move |state, title| {
            if title.trim() == had {
                return true;
            }
            let request = |links| Request::Title {
                item: name.clone().into(),
                title: title.clone().into(),
                was: Some(had.clone().into()),
                links,
            };
            let Some(reply) = state.apply(&request(None)) else {
                return false;
            };
            if let Reply::Question(Question::Links(linking)) = reply {
                let question = format!("Update the links in {} too?", text::join(linking, ", "));
                let detail = format!("They show it as [{id}: {had}]. The files they point to stay the same.");
                let either = [request(Some(false)), request(Some(true))];
                let ask = Confirm::new(question, detail, move |state, yes| {
                    either
                        .get(usize::from(yes))
                        .into_iter()
                        .for_each(|r| drop(state.apply(r)));
                });
                state.open(ask.or_say("Nothing changed."));
            }
            true
        },
    ));
}

/// What a new or moved item is likeliest to go under: these, then the open milestones.
fn parents(plan: &Plan, first: impl IntoIterator<Item = Option<ItemId>>) -> Vec<ItemId> {
    let milestones = plan
        .in_order()
        .filter(|i| i.is_milestone() && i.is_open())
        .map(|i| i.id.clone());
    first
        .into_iter()
        .flatten()
        .chain(milestones)
        .filter(|i| plan.get(i).is_some())
        .collect()
}

fn move_under(state: &mut State, plan: &Plan, item: &Item) {
    let inside = plan.descendants(item);
    let mut suggested = parents(plan, [item.parent.clone()]);
    suggested.retain(|i| {
        plan.get(i)
            .is_some_and(|i| i.row != item.row && !inside.contains(&i.row))
    });
    let found = ItemBox::new(plan, suggested, item.parent.as_ref());
    let (id, items) = (item.id.clone(), Items::from(item));
    let hint = "↑↓ choose · enter moves it · empty takes it to the top · escape cancels";
    let pick = PickItem::new(
        state,
        format!("Move {id} under which item?"),
        hint,
        found,
        move |state, parent| {
            state
                .apply(
                    &ItemChange::Move {
                        under: (parent.map(|p| p.to_string())).map(Into::into),
                    }
                    .to(items.clone()),
                )
                .is_some()
        },
    );
    state.open(pick);
}

/// `:`, then an item's id, or words from it: open it. As in Vim, where `:` takes a line number.
fn go(state: &mut State) {
    let hint = "↑↓ choose · enter opens it · escape cancels";
    state.open(PickItem::new(
        state,
        "Go to which item?".to_owned(),
        hint,
        ItemBox::of_all(),
        |state, typed| {
            let Some(typed) = typed else { return true };
            let typed = typed.trim_start_matches(':').trim();
            let id = state.plan().canonical(typed);
            if let Some(id) = id.as_ref().filter(|i| state.plan().get(i).is_some()) {
                state.open(ItemScreen::new(id));
                return true;
            }
            let said = id.map_or_else(|| typed.to_owned(), |i| i.to_string());
            let archived = state.plan().archived().contains_key(said.as_str());
            state.warn(match said.as_str() {
                id if archived => format!("{id} is archived."),
                id if state.plan().has_file(id) => {
                    format!(
                        "{id}'s file has errors, so it can't be opened: {} lists them.",
                        state.key_for(Global::Problems)
                    )
                }
                id => format!("No item {id}."),
            });
            false
        },
    ));
}

/// Under the item the cursor is on, or what's shown is under; at the top, under nothing. On the page of a task
/// that was just made, beside it: whoever adds several wants them in one place.
fn new(state: &mut State, current: Option<ItemId>, top: bool, just_made: bool) {
    let plan = state.plan().clone();
    let here = current.as_ref().and_then(|i| plan.get(i));
    let parent = (!top)
        .then(|| match here {
            Some(item) if just_made && !item.is_milestone() => item.parent.clone(),
            _ => here.map(|i| i.id.clone()).or_else(|| state.root.clone()),
        })
        .flatten();
    let suggested = parents(
        &plan,
        [current.clone(), here.and_then(|i| i.parent.clone()), state.root.clone()],
    );
    state.open(NewForm::new(
        &plan,
        ItemBox::new(&plan, suggested, parent.as_ref()),
        |state, item| {
            let Some(reply) = state.apply(&Request::New((vec![item]).into())) else {
                return false;
            };
            if let Reply::Done(Done {
                change: Change { created, .. },
                ..
            }) = &reply
                && let Some(id) = created.first()
            {
                state.open(ItemScreen::just_made(id));
            }
            true
        },
    ));
}

// -- what it needs ---------------------------------------------------------------------------------

/// An event, a link, or a hold as it's typed: which, what it's for, and last its day, if it has one. A link's address
/// comes before what's there; and a whole one says by itself that it's a link.
fn wait(typed: &str) -> Option<NewWait> {
    let typed = typed.trim();
    let (first, rest) = typed.split_once(char::is_whitespace).unwrap_or((typed, ""));
    let (kind, rest) = if first.contains("://") {
        (WaitKind::Link, typed)
    } else {
        let is_it = |k: &WaitKind| first.trim_end_matches(':').eq_ignore_ascii_case(k.word());
        (WaitKind::ALL.into_iter().find(is_it)?, rest)
    };
    let rest = rest.trim();
    let (text, last) = rest.rsplit_once(char::is_whitespace).unwrap_or(("", rest));
    let is_day = last.len() == 10 && last.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    let key = match kind {
        WaitKind::Event | WaitKind::Link => "expected",
        WaitKind::Hold => "until",
    };
    let (text, days) = if is_day {
        (text, vec![(key, last.to_owned())])
    } else {
        (rest, Vec::new())
    };
    let (text, what) = match (kind, text.trim().split_once(char::is_whitespace)) {
        (WaitKind::Link, Some((url, what))) => (url, Some(what.trim().to_owned())),
        _ => (text, None),
    };
    Some(NewWait {
        kind,
        text: text.to_owned(),
        what,
        days,
    })
}

/// What can be taken from what an item requires.
#[derive(Clone, PartialEq)]
enum Needed {
    Item(ItemId),
    Wait(WaitKind, String),
}

fn unrequire(state: &mut State, plan: &Plan, item: &Item) {
    let (id, items) = (item.id.clone(), Items::from(item));
    let waits = item.waits.iter().filter_map(|w| {
        let needed = Needed::Wait(w.kind()?, w.text().to_owned());
        Some((needed, plan.said(w)))
    });
    let waits: Vec<(Needed, String)> = waits.collect();
    if item.requires.is_empty() && waits.is_empty() {
        return state.tell(format!("{id} requires nothing."));
    }
    let said = |r: &ItemId| {
        plan.get(r)
            .map_or_else(|| r.to_string(), |i| format!("{r}  {}", i.title))
    };
    let options = item.requires.iter().map(|r| (Needed::Item(r.clone()), said(r)));
    let options = options.chain(waits).collect();
    state.open(
        Pick::new(
            format!("Remove a requirement from {id}"),
            options,
            None,
            move |state, target| {
                let change = match target {
                    Needed::Item(id) => ItemChange::Unrequire {
                        on: id.to_string().into(),
                    },
                    Needed::Wait(kind, text) => ItemChange::EndWait {
                        kind,
                        text: text.into(),
                    },
                };
                state.apply(&change.to(items.clone()));
            },
        )
        .enter("removes it"),
    );
}

fn estimate(state: &mut State, item: &Item) {
    let items = Items::from(item);
    let had = item.estimate.as_ref().map(|e| match &e.raw_remaining {
        Some(left) => format!("{}/{left}", e.raw_total),
        None => e.raw_total.clone(),
    });
    let hint = "total, total/remaining, or /remaining: like 3d, 3d/1d4h, /4h. Empty to clear.";
    ask(
        state,
        format!("Estimate for {}", item.id),
        &had.unwrap_or_default(),
        hint,
        move |typed| {
            Some(
                ItemChange::Estimate {
                    total: Some(typed.into()),
                    remaining: None,
                }
                .to(items.clone()),
            )
        },
    );
}

// -- people ----------------------------------------------------------------------------------------

/// Whether there's anyone to choose.
fn anyone(state: &mut State) -> bool {
    let any = state.plan().people.as_ref().is_some_and(|p| !p.is_empty());
    if !any {
        state.warn(format!(
            "No one is defined yet: add people to .plan/{PEOPLE_FILE} first."
        ));
    }
    any
}

/// Someone in a role, or the teams.
#[derive(Debug, Clone, Copy, PartialEq)]
enum On {
    Person(Role),
    Teams,
}

fn people(state: &mut State, item: &Item) {
    let has_teams = state.plan().teams.as_ref().is_some_and(|t| !t.is_empty());
    if !has_teams && !anyone(state) {
        return;
    }
    let some = |who: &[hark_core::format::item::Handle]| {
        if who.is_empty() {
            "nobody".to_owned()
        } else {
            text::join(who, ", ")
        }
    };
    let mut options = vec![
        (
            On::Person(Role::Owner),
            format!("Owner: {}", some(item.owner.as_slice())),
        ),
        (
            On::Person(Role::Assignee),
            format!("Assignees: {}", some(&item.assignees)),
        ),
        (On::Person(Role::Watcher), format!("Watchers: {}", some(&item.watchers))),
    ];
    if has_teams {
        let teams = hark_core::show::render::teams_line(state.plan(), item);
        let teams = if teams.is_empty() { "none".to_owned() } else { teams };
        options.push((On::Teams, format!("Teams: {teams}")));
    }
    let id = item.id.clone();
    state.open(
        Pick::new(format!("People on {id}"), options, None, move |state, on| {
            let plan = state.plan().clone();
            plan.get(&id).into_iter().for_each(|item| match on {
                On::Person(role) => choose(state, item, role),
                On::Teams => choose_teams(state, item),
            });
        })
        .enter("goes on"),
    );
}

/// An item's own teams, and not those that it has from above.
fn choose_teams(state: &mut State, item: &Item) {
    let (items, before) = (Items::from(item), item.teams.clone());
    let choose = Choose::teams(
        state,
        format!("Teams of {}", item.id),
        &before.clone(),
        false,
        move |state, teams| {
            let (add, remove) = difference(&before, &teams);
            if !add.is_empty() || !remove.is_empty() {
                let who = Who::Change {
                    add: add.into(),
                    remove: remove.into(),
                };
                return state.apply(&ItemChange::Teams(who).to(items.clone())).is_some();
            }
            true
        },
    );
    state.open(choose);
}

fn choose(state: &mut State, item: &Item, role: Role) {
    if !anyone(state) {
        return;
    }
    let (word, had) = match role {
        Role::Owner => ("Owner", item.owner.as_slice()),
        Role::Watcher => ("Watchers", item.watchers.as_slice()),
        _ => ("Assignees", item.assignees.as_slice()),
    };
    let had: Vec<String> = had.iter().map(ToString::to_string).collect();
    let (id, items) = (item.id.clone(), Items::from(item));
    let before = had.clone();
    let choose = Choose::new(
        state,
        format!("{word} of {id}"),
        &had,
        role == Role::Owner,
        move |state, who| {
            if who == before {
                return true;
            }
            let items = items.clone();
            if role == Role::Owner {
                let done = state.apply(
                    &ItemChange::Owner {
                        who: (who.first().cloned()).map(Into::into),
                    }
                    .to(items),
                );
                return done.is_some();
            }
            let (add, remove) = difference(&before, &who);
            if add.is_empty() && remove.is_empty() {
                return true;
            }
            let done = state.apply(
                &ItemChange::People {
                    role,
                    who: Who::Change {
                        add: add.into(),
                        remove: remove.into(),
                    },
                }
                .to(items),
            );
            done.is_some()
        },
    );
    state.open(choose);
}

fn watch(state: &mut State, item: &Item) {
    let me = match state.me() {
        Ok(me) => me,
        Err(why) => return state.warn(format!("Can't watch: {why}")),
    };
    let (add, remove) = if item.watchers.contains(&me) {
        (String::new(), hark_core::people::ME.to_owned())
    } else {
        (hark_core::people::ME.to_owned(), String::new())
    };
    state.apply(
        &ItemChange::People {
            role: Role::Watcher,
            who: Who::Change {
                add: add.into(),
                remove: remove.into(),
            },
        }
        .to(Items::from(item)),
    );
}

// -- an editor of their own ------------------------------------------------------------------------

/// Edit the whole file in $EDITOR, which has the terminal while it runs: `run` sees to that. If what it
/// gives back is refused, say why and offer it again, so that nothing written is lost.
pub fn outside(state: &mut State, what: &Outside) {
    let written = match (state.edit)(&what.text, &what.item, ".md") {
        Ok(written) => written,
        Err(why) => return state.error(why.to_string()),
    };
    if written.text == what.original {
        written.done();
        return state.tell("No change.");
    }
    let write = |text: &str, was: &str| Request::Write {
        item: what.name.as_str().into(),
        part: Part::File,
        text: text.to_owned().into(),
        was: Some(was.to_owned().into()),
        create: false,
    };
    let (why, text, original) = match state.try_apply(&write(&written.text, &what.original)) {
        Ok(Reply::Question(Question::Versions { both, theirs })) => {
            let why = "The file changed while you edited it, in the same places. Both versions are marked, to choose between.";
            (why.to_owned(), both, theirs)
        }
        Ok(_) => return written.done(),
        Err(why) => (why, written.text.clone(), what.original.clone()),
    };
    let (item, name, written) = (
        what.item.clone(),
        what.name.clone(),
        Rc::new(RefCell::new(Some(written))),
    );
    state.open(Confirm::new(
        "That edit was refused. Edit again?",
        why,
        move |state, yes| {
            let Some(file) = written.borrow_mut().take() else {
                return;
            };
            if yes {
                file.done();
                state.wants.push(Want::Edit(Outside {
                    item: item.clone(),
                    name: name.clone(),
                    original: original.clone(),
                    text: text.clone(),
                }));
                return;
            }
            let path = file.path.display().to_string();
            match files::write_own(&file.path, text.as_bytes()) {
                Ok(()) => state.warn(format!("Nothing written; your text is in {path}")),
                Err(e) => state.error(format!("Nothing written, and your text can't be kept in {path}: {e}")),
            }
        },
    ));
}
