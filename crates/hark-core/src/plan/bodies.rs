//! What every item's body says, in lower case, for searching.

use crate::format::characters::folded;
use std::borrow::Cow;

use super::{Item, Plan};
use crate::storage;

/// The bodies of a plan's items, at hand.
#[derive(Clone, Copy)]
pub struct Bodies<'p> {
    plan: &'p Plan,
    kept: &'p storage::Bodies,
}

impl<'p> Bodies<'p> {
    pub(super) fn new(plan: &'p Plan, kept: &'p storage::Bodies) -> Bodies<'p> {
        Bodies { plan, kept }
    }

    /// An item's body in lower case: what's kept, if it's of the file as the plan has it, or else the
    /// file's.
    pub fn lower(&self, item: &Item) -> Cow<'p, str> {
        match self.kept.get(item.name()) {
            Some((stamp, body)) if self.plan.stamp(item) == Some(*stamp) => Cow::Borrowed(body),
            _ => Cow::Owned(folded(&self.plan.body(item))),
        }
    }
}
