//! The lines under `## Handoffs`: who had an item, who has it now, and since when.
//!
//! They're for people to read, and may be changed as any text may. So one that can't be read is passed over, and
//! nothing is worked out by how many there are.

use jiff::civil::Date;

use crate::{
    format::parse::section_of,
    text::{self},
};

pub(crate) const HANDOFFS: &str = "Handoffs";
const TO: char = '→';

/// One line of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub on: Date,
    /// Nobody, if nobody had it.
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub why: Option<String>,
}

impl Handoff {
    /// `- 2026-12-19  carla → uma: breaks on Safari`
    pub(crate) fn written(&self) -> String {
        let from = text::join(&self.from, ", ");
        let from = if from.is_empty() { from } else { format!("{from} ") };
        let why = self.why.as_ref().map(|w| format!(": {w}")).unwrap_or_default();
        format!("- {}  {from}{TO} {}{why}", self.on, text::join(&self.to, ", "))
    }

    fn read(line: &str) -> Option<Handoff> {
        let line = line.trim().strip_prefix(['-', '*'])?.trim_start();
        let (day, rest) = line.split_once(char::is_whitespace)?;
        let (from, to) = rest.split_once(TO)?;
        let (to, why) = match to.split_once(':') {
            Some((to, why)) => (to, Some(why.trim().to_owned()).filter(|w| !w.is_empty())),
            None => (to, None),
        };
        let names = |of: &str| -> Vec<String> {
            let each = of.split([',', ' ']).map(|n| n.trim_start_matches('@'));
            each.filter(|n| !n.is_empty()).map(str::to_owned).collect()
        };
        Some(Handoff {
            on: day.parse().ok()?,
            from: names(from),
            to: names(to),
            why,
        })
    }
}

/// The last that a body tells of.
pub(crate) fn last(body: &str) -> Option<Handoff> {
    section_of(body, HANDOFFS)?.lines().rev().find_map(Handoff::read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_as_it_was_written_or_as_someone_changed_it() {
        let line = "- 2026-12-19  carla, ben → uma: breaks on Safari: see T00004";
        assert_eq!(Handoff::read(line).map(|h| h.written()).as_deref(), Some(line));
        let from_nobody = "- 2026-12-19  → qa";
        assert_eq!(
            Handoff::read(from_nobody).map(|h| h.written()).as_deref(),
            Some(from_nobody)
        );
        let typed = Handoff::read("* 2026-12-19 @carla→@uma").map(|h| h.written());
        assert_eq!(typed.as_deref(), Some("- 2026-12-19  carla → uma"));
        for other in ["", "a note", "- someday  carla → uma", "- 2026-12-19 carla to uma"] {
            assert_eq!(Handoff::read(other), None, "{other}");
        }
        let body = "\n## Handoffs\n\n- 2026-12-18  ana → ben\n- 2026-12-19  ben → ana\n\nThat's all.\n\n## Notes\n";
        assert_eq!(last(body).map(|h| h.to), Some(vec!["ana".to_owned()]));
    }
}
