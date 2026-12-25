//! An item file's front matter: the fields it may have, and how one is written.

use std::fmt::Display;

use jiff::civil::Date;
use strum::{EnumDiscriminants, EnumIter, EnumString, IntoStaticStr, VariantNames};

use crate::{
    change::edit::FieldValue,
    format::item::{Impact, Kind, Status},
};

/// A field of an item's front matter, with the value it's to have. None, or an empty list, takes the field
/// away. They're listed in the order they're written.
///
/// Its `Field` is the field without a value: its name, where it goes, whether it's required.
#[derive(Debug, Clone, PartialEq, EnumDiscriminants)]
#[strum_discriminants(
    name(Field),
    vis(pub),
    derive(Hash, PartialOrd, Ord, EnumIter, EnumString, IntoStaticStr, VariantNames),
    strum(serialize_all = "lowercase")
)]
pub(crate) enum Entry {
    Id(String),
    Title(String),
    Kind(Kind),
    Status(Status),
    Parent(Option<String>),
    Labels(Vec<String>),
    Owner(Option<String>),
    Assignees(Vec<String>),
    Watchers(Vec<String>),
    Teams(Vec<String>),
    Requires(Vec<String>),
    /// The item that this one says again.
    Duplicate(Option<String>),
    Impact(Option<Impact>),
    Estimate(Option<Planned>),
    Due(Option<Date>),
    Started(Option<Date>),
    Finished(Option<Date>),
}

/// An estimate as it's written: durations in the words they were given in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Planned {
    pub total: String,
    pub remaining: Option<String>,
}

impl Entry {
    pub fn key(&self) -> Field {
        Field::from(self)
    }

    /// What's written after its name; None for no field.
    pub(crate) fn value(self) -> Option<FieldValue> {
        let text = |t: String| Some(FieldValue::Text(t));
        let list = |l: Vec<String>| (!l.is_empty()).then_some(FieldValue::List(l));
        match self {
            Entry::Id(t) | Entry::Title(t) => text(t),
            Entry::Kind(kind) => text(kind.to_string()),
            Entry::Status(status) => text(status.word().to_owned()),
            Entry::Parent(t) | Entry::Owner(t) | Entry::Duplicate(t) => t.and_then(text),
            Entry::Labels(l) | Entry::Assignees(l) | Entry::Watchers(l) | Entry::Teams(l) | Entry::Requires(l) => {
                list(l)
            }
            Entry::Impact(impact) => impact.and_then(|i| text(i.word().to_owned())),
            Entry::Estimate(planned) => {
                planned.map(|Planned { total, remaining }| FieldValue::Estimate { total, remaining })
            }
            Entry::Due(date) | Entry::Started(date) | Entry::Finished(date) => date.map(FieldValue::Date),
        }
    }

    /// The list field of this key, holding these; None if it isn't a list.
    pub(crate) fn list(key: Field, values: Vec<String>) -> Option<Entry> {
        match key {
            Field::Labels => Some(Entry::Labels(values)),
            Field::Assignees => Some(Entry::Assignees(values)),
            Field::Watchers => Some(Entry::Watchers(values)),
            Field::Teams => Some(Entry::Teams(values)),
            Field::Requires => Some(Entry::Requires(values)),
            _ => None,
        }
    }

    /// The date field of this key, holding this; None if it isn't one.
    pub(crate) fn date(key: Field, date: Option<Date>) -> Option<Entry> {
        match key {
            Field::Due => Some(Entry::Due(date)),
            Field::Started => Some(Entry::Started(date)),
            Field::Finished => Some(Entry::Finished(date)),
            _ => None,
        }
    }
}

impl Field {
    /// Every field's name, in the order they're written.
    pub const NAMES: &'static [&'static str] = <Field as VariantNames>::VARIANTS;

    /// What every item's file has.
    pub const REQUIRED: [Field; 4] = [Field::Id, Field::Title, Field::Kind, Field::Status];

    /// As it's written: `assignees`.
    pub fn name(self) -> &'static str {
        self.into()
    }

    /// The one of this name, if it's one.
    pub fn named(name: &str) -> Option<Field> {
        name.parse().ok()
    }

    /// Where a field of this name goes among the others; one that isn't known goes after them all.
    pub fn rank(name: &str) -> usize {
        Field::named(name).map_or(usize::MAX, |key| key as usize)
    }
}

impl AsRef<str> for Field {
    fn as_ref(&self) -> &str {
        self.name()
    }
}

/// A field's line: its name, its value, and the comment that was after it, if any, which keeps whatever space
/// came before its `#`. Every field hark writes is written by this.
pub(crate) fn line(key: Field, value: impl Display, comment: &str) -> String {
    format!("{}: {value}{comment}", key.name())
}

#[cfg(test)]
mod tests {
    use super::{Entry, Field, line};

    #[test]
    fn keys_are_their_names_in_the_order_written() {
        assert_eq!(Field::NAMES.first(), Some(&"id"));
        assert_eq!(Field::named("assignees"), Some(Field::Assignees));
        assert_eq!(Field::named("Assignees"), None);
        assert!(Field::rank("title") < Field::rank("finished") && Field::rank("finished") < Field::rank("mood"));
        assert_eq!(
            line(Field::Parent, "T00002", "  # the epic"),
            "parent: T00002  # the epic"
        );
    }

    #[test]
    fn an_entry_is_its_key_with_a_value() {
        assert_eq!(Entry::Watchers(Vec::new()).key(), Field::Watchers);
        assert_eq!(Entry::Watchers(Vec::new()).value(), None);
        assert_eq!(Entry::Due(None).value(), None);
        assert_eq!(Entry::list(Field::Due, Vec::new()), None);
        assert_eq!(Entry::date(Field::Labels, None), None);
    }
}
