//! The teams, and changes to them.

use hark_core::{
    NAME,
    change::ops::{self, TeamChange},
    change::request::Request,
    format::item::Handle,
    plan::shown::Chosen,
    plan::{Item, Plan},
    show::style::{Line, Style},
    teams::{TEAMS_FILE, Team},
    text,
};

use super::{
    Context, Outcome, Result,
    args::TeamsAction,
    edit::{ask_for, open, tell},
    show::say_unknown,
};

pub(super) fn teams(c: &mut Context, action: Option<&TeamsAction>) -> Result<Outcome> {
    let Some(action) = action else {
        return list(c);
    };
    if let TeamsAction::Show { teams, clear } = action {
        return show(c, &teams.join(" "), *clear);
    }
    let Some((change, dry_run)) = asked(action) else {
        return Ok(Outcome::Fine);
    };
    let mut space = open(c, dry_run)?;
    let Some(done) = ask_for(c, &mut space, Request::Team(change), dry_run)? else {
        return Ok(Outcome::Wrong);
    };
    tell(c, &done.change, &done.warnings, dry_run)
}

fn asked(action: &TeamsAction) -> Option<(TeamChange, bool)> {
    let asked = match action {
        TeamsAction::Show { .. } => return None,
        TeamsAction::Add {
            name,
            member,
            lead,
            dry_run,
        } => {
            let change = TeamChange::Add {
                name: name.clone(),
                members: member.join(" "),
                leads: lead.join(" "),
            };
            (change, *dry_run)
        }
        TeamsAction::Edit {
            name,
            add_member,
            remove_member,
            add_lead,
            remove_lead,
            rename,
            dry_run,
        } => {
            let change = TeamChange::Edit {
                name: name.clone(),
                add_members: add_member.join(" "),
                remove_members: remove_member.join(" "),
                add_leads: add_lead.join(" "),
                remove_leads: remove_lead.join(" "),
                rename: rename.clone(),
            };
            (change, *dry_run)
        }
        TeamsAction::Remove { name, into, dry_run } => {
            let change = TeamChange::Remove {
                name: name.clone(),
                into: into.clone(),
            };
            (change, *dry_run)
        }
    };
    Some(asked)
}

/// Which teams someone is shown: say, or choose.
fn show(c: &mut Context, typed: &str, clear: bool) -> Result<Outcome> {
    let plan = c.valid_plan()?;
    if clear {
        plan.choose(None)?;
    } else if typed.eq_ignore_ascii_case("none") {
        plan.choose(Some(&Chosen::default()))?;
    } else if !typed.trim().is_empty() {
        plan.choose(Some(&ops::chosen_teams(&plan, typed)?))?;
    }
    let me = plan.me().ok();
    let view = plan.view_of(me.as_deref());
    let place = if plan.is_chosen_here() {
        "in this clone, and its worktrees"
    } else {
        "in git's config, for this clone and others"
    };
    c.out.text(match (view.chosen.is_empty(), plan.is_chosen_here()) {
        (false, _) => format!("{}  {place}", view.chosen),
        (true, true) => format!("only the teams you're in, {place}"),
        (true, false) => format!("only the teams you're in; to choose: {NAME} teams show +TEAM -TEAM"),
    })?;
    if clear && !view.chosen.is_empty() {
        c.out
            .dim(format!("to go by none of that here: {NAME} teams show none"))?;
    }
    say_unknown(c, &view.chosen)?;
    let names = view.names();
    let names = if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(", ")
    };
    c.out.dim(format!("shown by --team: {names}"))?;
    Ok(Outcome::Fine)
}

/// Every team, under the one it's in, with who is in it.
fn list(c: &mut Context) -> Result<Outcome> {
    let plan = c.plan()?;
    let all = plan.teams.iter().flat_map(|t| t.in_order());
    let rows: Vec<Line> = all.map(|team| row(&plan, team)).collect();
    if rows.is_empty() {
        c.out.page(format!(
            "no teams are defined yet in .plan/{TEAMS_FILE}; to add one: {NAME} teams add ux --member ana"
        ))?;
        return Ok(Outcome::Fine);
    }
    c.out.lines(rows)?;
    let has_none = |i: &&Item| i.is_open() && plan.is_leaf(i) && plan.teams_of(i).teams.is_empty();
    let none = plan.items().filter(has_none).count();
    if none > 0 {
        let none = text::count(none, "open item");
        c.out.blank()?;
        c.out.dim(format!(
            "{none} with no team, for whoever is free: {NAME} list --where team:none"
        ))?;
    }
    Ok(Outcome::Fine)
}

fn row(plan: &Plan, team: &Team) -> Line {
    let some = |what: &str, all: Vec<String>| (!all.is_empty()).then(|| format!("{what} {}", text::join(all, ", ")));
    let person = |h: &Handle| {
        if plan.is_gone(h) {
            format!("{h} (left)")
        } else {
            h.to_string()
        }
    };
    let people = |who: &[Handle]| who.iter().map(person).collect();
    let parts = [
        some("led by", people(&team.leads)),
        some("members", people(&team.members)),
        some("was", team.was.clone()),
    ];
    let said = text::join(parts.into_iter().flatten(), "; ");
    let nobody = team.leads.is_empty() && team.members.is_empty();
    let row = Line::plain("    ".repeat(team.depth()))
        .with(Style::BOLD, &team.name)
        .and("  ");
    match (nobody, said.is_empty()) {
        (true, true) => row.with(Style::DIM, "nobody"),
        (true, false) => row.with(Style::DIM, format!("nobody; {said}")),
        _ => row.with(Style::DIM, said),
    }
}
