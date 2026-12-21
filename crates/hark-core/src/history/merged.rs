//! References that a merge put under another item.
//!
//! Two branches can each have an item of one id, and a merge made where the git hooks don't run, as by the
//! button on a web page, leaves what one branch said of its own item saying it of the other's. Nothing in
//! the files shows it. So `check` goes through the merges of late: for each, what every `parent` and
//! `requires` meant on the branch that wrote it, against what it is an id of in what came out, with the same
//! code that the hooks settle them with. What a merge had never changes, so each is read once in a clone.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
};

use crate::{
    NAME,
    change::renumber::{Renumbering, Sides, Stray},
    format::item::ItemId,
    git::{self, GitError},
    history::gitlog,
    history::{Known, Strayed},
    plan::{Overlay, Plan},
    storage::digest,
    storage::files,
};

/// Made again when what's kept changes shape.
const FORM: &str = "1";

/// Every stray in what the merges of late came to, with the merge. Those that were settled since are among
/// them.
pub(crate) fn strays(top: &Path, plan_dir: &str, plan: Known<'_>) -> Result<Vec<Strayed>, GitError> {
    let since = format!("--since-as-filter={}.days", plan.config.window_days());
    let log = git::output(Some(top), &["log", "--merges", &since, "--format=%H %P"])?;
    let merges: Vec<Vec<&str>> = log.lines().map(|l| l.split(' ').collect()).collect();
    if merges.is_empty() {
        return Ok(Vec::new());
    }
    let path = git::cache_dir(top)?.join("merges.json");
    let salt = format!("{FORM} {plan_dir} {} {}", plan.ids.prefix, digest(b"")); // a digest is a build's own
    let kept = fs::read(&path)
        .ok()
        .and_then(|data| serde_json::from_slice::<(String, BTreeMap<String, Vec<Stray>>)>(&data).ok());
    let mut known = kept
        .filter(|(was, _)| *was == salt)
        .map(|(_, known)| known)
        .unwrap_or_default();
    let had = known.len();
    known.retain(|merge, _| merges.iter().any(|m| m.first() == Some(&merge.as_str())));
    let new: Vec<&Vec<&str>> = merges
        .iter()
        .filter(|m| m.first().is_some_and(|m| !known.contains_key(*m)))
        .collect();
    if !new.is_empty() || known.len() != had {
        for (merge, changed) in new.iter().zip(renumbered(top, plan_dir, &new)?) {
            let Some((merge, parents)) = merge.split_first() else {
                continue;
            };
            let found = if changed {
                in_merge(top, plan_dir, merge, parents)?
            } else {
                Vec::new()
            };
            known.insert((*merge).to_owned(), found);
        }
        // With nowhere to keep it, as on a read-only disk, it's worked out again each time.
        if let Ok(data) = serde_json::to_vec(&(&salt, &known)) {
            let _ = path.parent().map(files::create_dir_all);
            let _ = files::write_own(&path, &data);
        }
    }
    Ok(known
        .into_iter()
        .flat_map(|(merge, found)| {
            found.into_iter().map(move |stray| Strayed {
                merge: merge.clone(),
                stray,
            })
        })
        .collect())
}

/// For each merge, whether an item in it may have another id than on a branch that was merged: by names alone,
/// in two git calls for them all.
fn renumbered(top: &Path, plan_dir: &str, merges: &[&Vec<&str>]) -> Result<Vec<bool>, GitError> {
    let names: Vec<String> = merges
        .iter()
        .flat_map(|m| m.iter())
        .map(|c| format!("{c}:{plan_dir}"))
        .collect();
    let mut trees = gitlog::trees(top, &names)?.into_iter();
    let pairs = merges.iter().map(|m| {
        let of: Vec<Option<String>> = trees.by_ref().take(m.len()).collect();
        let Some((Some(merge), parents)) = of.split_first() else {
            return Vec::new();
        };
        parents
            .iter()
            .flatten()
            .filter(|p| *p != merge)
            .map(|p| (p.clone(), merge.clone()))
            .collect()
    });
    let pairs: Vec<Vec<(String, String)>> = pairs.collect();
    let mut differ = gitlog::differing(top, &pairs.concat())?.into_iter();
    Ok(pairs
        .iter()
        .map(|p| {
            differ
                .by_ref()
                .take(p.len())
                .fold(false, |any, d| any | d.may_be_renumbered())
        })
        .collect())
}

fn in_merge(top: &Path, plan_dir: &str, merge: &str, parents: &[&str]) -> Result<Vec<Stray>, GitError> {
    let read = |rev: &str| gitlog::read_tree(rev, top, plan_dir);
    let here = read(merge)?;
    let base = match parents {
        [ours, theirs] => git::output(Some(top), &["merge-base", ours, theirs]).ok(),
        _ => None,
    };
    let base: Option<Overlay> = base.as_deref().and_then(|b| b.lines().next()).map(read).transpose()?;
    let sides = Sides::merged(parents.iter().map(|p| read(p)).collect::<Result<Vec<_>, _>>()?, base);
    Ok(Renumbering::new(&here, &[], Some(&sides)).strays(&here))
}

/// What's still astray in the plan, each for `check` to tell.
pub fn astray(plan: &Plan) -> Vec<(String, String)> {
    let now = |name: &str| plan.names().id_of(name);
    let mut out: BTreeMap<(String, ItemId, String), String> = BTreeMap::new();
    let titled = |id: &ItemId| {
        plan.get(id)
            .map(|i| format!("{id} \"{}\"", i.shown()))
            .unwrap_or_else(|| id.to_string())
    };
    let mut contents: HashMap<String, Option<u64>> = HashMap::new();
    for Strayed { merge, stray } in plan.history.strays(plan.known()) {
        let Some(item) = now(&stray.file).and_then(|id| plan.get(&id)) else {
            continue;
        };
        let Some(to) = now(&stray.to) else { continue };
        let is_there = if stray.field == "parent" {
            item.parent.as_deref() == Some(&*to)
        } else {
            item.requires.contains(&to)
        };
        if !is_there {
            continue; // someone has settled it
        }
        let what = if stray.field == "parent" {
            "is under"
        } else {
            "requires"
        };
        let merge = crate::text::slice_to(&merge, 7);
        let why = match &stray.meant {
            Some(meant) => {
                let Some(meant) = now(meant).filter(|m| *m != to) else {
                    continue;
                };
                let how = if stray.field == "parent" {
                    format!("{NAME} move {} --to {meant}", item.id)
                } else {
                    format!(
                        "{NAME} require {} --on {meant}, and {NAME} unrequire {} --on {to}",
                        item.id, item.id
                    )
                };
                format!(
                    "{what} {}, but meant {} before {merge} merged it: {how}",
                    titled(&to),
                    titled(&meant)
                )
            }
            None => {
                // There's no telling, so a change to the file since is taken for someone having looked.
                let holds = contents
                    .entry(item.place.to_string())
                    .or_insert_with(|| plan.read(&item.place).ok().flatten().map(|d| digest(&d)));
                if *holds != Some(stray.held) {
                    continue;
                }
                format!(
                    "{what} {}, but {merge} merged several items with that id, and it could have meant another",
                    titled(&to)
                )
            }
        };
        out.insert((item.name().to_owned(), to, stray.field), why);
    }
    out.into_iter().map(|((name, ..), why)| (name, why)).collect()
}
