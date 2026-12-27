//! A page to read, line by line, with the item that each line is about: the command line prints it, and in the terminal
//! UI an item can be chosen and opened.

use crate::{
    format::item::ItemId,
    plan::Item,
    show::style::{Line, Style},
};

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub line: Line,
    /// The item that it's the first line of.
    pub about: Option<ItemId>,
    pub is_heading: bool,
}

impl From<Line> for Row {
    fn from(line: Line) -> Row {
        Row { line, ..Row::default() }
    }
}

impl Row {
    pub fn of(item: &Item, line: Line) -> Row {
        Row::about(item.id.clone(), line)
    }

    pub fn about(id: ItemId, line: Line) -> Row {
        Row {
            line,
            about: Some(id),
            is_heading: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Page {
    pub rows: Vec<Row>,
}

impl Page {
    pub fn push(&mut self, row: impl Into<Row>) {
        self.rows.push(row.into());
    }

    pub fn extend<R: Into<Row>>(&mut self, rows: impl IntoIterator<Item = R>) {
        self.rows.extend(rows.into_iter().map(Into::into));
    }

    pub fn dim(&mut self, text: impl AsRef<str>) {
        self.push(Line::dim(text));
    }

    pub fn blank(&mut self) {
        self.push(Line::default());
    }

    /// A title in bold, with what's said beside it, at the top of the page or of a part of it.
    pub fn title(&mut self, title: impl AsRef<str>, rest: impl AsRef<str>) {
        self.rows.push(Row {
            line: Line::styled(Style::BOLD, title).and(rest),
            about: None,
            is_heading: true,
        });
    }

    /// The same, after an empty line.
    pub fn heading(&mut self, title: impl AsRef<str>, rest: impl AsRef<str>) {
        self.blank();
        self.title(title, rest);
    }

    pub fn into_lines(self) -> impl Iterator<Item = Line> {
        self.rows.into_iter().map(|row| row.line)
    }
}
