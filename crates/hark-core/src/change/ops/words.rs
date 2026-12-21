//! An item's title, and the text of its body.

use super::*;

pub(super) fn checked_title(title: &str) -> Result<String> {
    let title = composed(title.trim());
    if title.is_empty() || title.contains(is_line_end) {
        return Err(EditError::Title);
    }
    if let Some(why) = line_problem(&title) {
        return Err(EditError::TitleHas(why));
    }
    let title = one_run(&title);
    match emoji_in(&title) {
        Some(emoji) => Err(EditError::TitleEmoji(emoji.to_owned())),
        None => Ok(title.into_owned()),
    }
}

/// A new title, in the field and the heading. With `update_links`, other items' links that show the
/// old title, `[T00004: Old title]`, show the new one; the files they point to never change.
pub(crate) fn retitle(plan: &Plan, item: &Item, title: &str, update_links: bool) -> Result<Change> {
    let title = checked_title(title)?;
    let title = title.as_str();
    let mut doc = doc_to_change(plan, item)?;
    doc.set(Entry::Title(title.to_owned()));
    doc.sync_heading();
    let mut docs = vec![doc];
    let others = if update_links {
        stale_link_labels(plan, item)
    } else {
        Vec::new()
    };
    for other in &others {
        let mut doc = doc_to_change(plan, other)?;
        doc.body = doc.body.replace(&label_of(item, &item.title), &label_of(item, title));
        docs.push(doc);
    }
    let mut summary = format!("{}: title is now {title}", item.id);
    if !others.is_empty() {
        summary += &format!(
            ", and the links in {} say so",
            text::join(others.iter().map(|o| &o.id), ", ")
        );
    }
    Ok(Change::from_docs(docs, summary))
}

fn label_of(item: &Item, title: &str) -> String {
    format!("[{}: {title}]", item.id)
}

/// Items whose body links to this one with link text naming its current title. Ask before a retitle:
/// those are the links whose text the new title leaves behind.
pub(crate) fn stale_link_labels<'p>(plan: &'p Plan, item: &Item) -> Vec<&'p Item> {
    let wanted = std::collections::HashSet::from([item.id.clone()]);
    let label = label_of(item, &item.title);
    let mut out: Vec<&Item> = plan
        .linking_to(&wanted)
        .into_iter()
        .filter(|o| o.row != item.row && plan.body(o).contains(&label))
        .collect();
    out.sort_by(|a, b| a.id.rank().cmp(&b.id.rank()));
    out
}

/// What of an item's file to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// All of it, as it is on disk.
    File,
    Body,
    Section(String),
    /// At the end of a section.
    EndOf(String),
}

/// What an editor is given of an item's file, with lines that end in `\n` whatever the file has. An error
/// for a file that can't be made out: an empty editor would look like an empty file.
pub fn text_of(plan: &Plan, item: &Item, part: &Part) -> Result<String> {
    let doc = doc_of(plan, item)?;
    Ok(match part {
        Part::File => doc.text(),
        Part::Body => format!("{}\n", doc.body.trim_matches('\n')),
        Part::Section(name) => doc.section_text(name),
        Part::EndOf(_) => String::new(),
    })
}

/// Control characters do nothing in a file but what its reader's terminal makes of them.
pub(super) fn printable(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// Write part of an item's file. `create`: a section that isn't there.
pub(crate) fn write(plan: &Plan, item: &Item, part: &Part, text: &str, create: bool) -> Result<Change> {
    let mut doc = if *part == Part::File {
        doc_of(plan, item)?
    } else {
        doc_to_change(plan, item)?
    };
    let nothing = text.trim().is_empty();
    let did = match part {
        Part::File => {
            doc = Doc::edited(&item.place, doc.into_change().1, text)?;
            "edited".to_owned()
        }
        Part::Body if nothing => return Err(EditError::EmptyBody),
        Part::Body => {
            doc.set_body(&printable(text));
            "body replaced".to_owned()
        }
        Part::Section(name) if nothing => {
            return Err(EditError::EmptySection {
                id: item.id.clone(),
                section: name.clone(),
            });
        }
        Part::Section(name) => {
            let did = if doc.section_names().iter().any(|n| n == name) {
                "replaced"
            } else {
                "added"
            };
            doc.set_section(name, &printable(text), create)?;
            format!("{did} '## {name}'")
        }
        Part::EndOf(_) if nothing => return Err(EditError::NothingToAppend),
        Part::EndOf(name) => {
            doc.append_to_section(name, &printable(text), create)?;
            format!("added to '## {name}'")
        }
    };
    resync(plan, &mut doc);
    Ok(Change::from_docs([doc], format!("{}: {did}", item.id)))
}
