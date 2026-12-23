//! What every command says, and how: colours only on a terminal, lines wrapped only to fit one.

use std::{
    collections::HashMap,
    env, fmt,
    io::{self, BufRead, BufWriter, IsTerminal, Write},
};

use hark_core::{
    format::characters::{harmless, hidden},
    plan::report::{Problem, Report},
    show::style::{Color, Line, Style},
    text,
};

pub const RED: Style = Style::color(Color::Red);
pub const YELLOW: Style = Style::color(Color::Yellow);
pub const GREEN: Style = Style::color(Color::Green);

/// One of the streams a command writes to. Each line goes as it's written, so that what a program run
/// from here says comes in its place.
pub struct Out<W: Write> {
    to: W,
    colored: bool,
    /// Columns to wrap to, if this is a terminal. Anywhere else lines are left whole: breaking them
    /// mid-title is no use to a script or an agent.
    columns: Option<usize>,
}

fn set(variable: &str) -> bool {
    env::var_os(variable).is_some_and(|v| !v.is_empty())
}

/// None if there's no telling: programs that are run in a terminal nobody looks at may say it has none.
fn columns() -> Option<usize> {
    let said = env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).filter(|c| *c > 0);
    said.or_else(|| {
        ratatui::crossterm::terminal::size()
            .map_or(Some(80), |(columns, _)| Some(usize::from(columns)).filter(|c| *c > 0))
    })
}

impl<W: Write + IsTerminal> Out<W> {
    pub fn new(to: W) -> Out<W> {
        let terminal = to.is_terminal();
        let plain = set("NO_COLOR") || env::var("TERM").is_ok_and(|t| t == "dumb");
        Out {
            colored: (terminal || set("FORCE_COLOR")) && !plain,
            columns: terminal.then(columns).flatten(),
            to,
        }
    }
}

impl<W: Write> Out<W> {
    /// A line, in as many rows as it takes.
    pub fn line(&mut self, line: Line) -> io::Result<()> {
        self.lines([line])
    }

    /// Lines written together: a big plan has tens of thousands, and writing each alone takes longer than
    /// working them all out.
    pub fn lines(&mut self, lines: impl IntoIterator<Item = Line>) -> io::Result<()> {
        let mut said = String::new();
        for line in lines {
            let rows = match self.columns {
                Some(columns) => line.hung(columns),
                None => vec![line],
            };
            for row in rows {
                for (style, text) in row.spans() {
                    self.paint(&mut said, style, text);
                }
                said.push('\n');
            }
            if said.len() > 1 << 16 {
                self.to.write_all(said.as_bytes())?;
                said.clear();
            }
        }
        self.to.write_all(said.as_bytes())?;
        self.to.flush()
    }

    fn paint(&self, out: &mut String, style: Style, text: &str) {
        let mut codes: Vec<&str> = Vec::new();
        codes.extend(style.bold.then_some("1"));
        codes.extend(style.dim.then_some("2"));
        codes.extend(style.strike.then_some("9"));
        codes.extend(style.color.map(|c| match c {
            Color::Red => "31",
            Color::Green => "32",
            Color::Yellow | Color::Orange => "33",
            Color::Blue => "34",
            Color::Magenta => "35",
            Color::Cyan => "36",
        }));
        if codes.is_empty() || !self.colored {
            out.push_str(text);
        } else {
            *out += &format!("\x1b[{}m{text}\x1b[0m", codes.join(";"));
        }
    }

    /// A line in no style. Whatever it holds, it's one line: only what's written here starts one.
    pub fn text(&mut self, text: impl AsRef<str>) -> io::Result<()> {
        self.line(Line::plain(text))
    }

    pub fn dim(&mut self, text: impl AsRef<str>) -> io::Result<()> {
        self.line(Line::dim(text))
    }

    /// Several lines, all of hark's own making: what they hold of the plan's was made one line before.
    pub fn page(&mut self, text: impl AsRef<str>) -> io::Result<()> {
        text.as_ref().split('\n').try_for_each(|l| self.line(Line::plain(l)))
    }

    /// What someone else wrote, of any number of lines, each marked as theirs, and so is each row of one that
    /// doesn't fit.
    pub fn quoted(&mut self, text: &str) -> io::Result<()> {
        for line in text.split('\n') {
            let line = Line::plain(line);
            let rows = match self.columns {
                Some(columns) => line.wrapped(columns.saturating_sub(2).max(1)),
                None => vec![line],
            };
            self.lines(rows.into_iter().map(|row| Line::dim("│ ").join(row)))?;
        }
        Ok(())
    }

    /// A heading, after a blank line, with what follows it on its line.
    pub fn heading(&mut self, heading: &str, rest: impl AsRef<str>) -> io::Result<()> {
        self.blank()?;
        self.line(Line::styled(Style::BOLD, heading).and(rest))
    }

    pub fn blank(&mut self) -> io::Result<()> {
        self.line(Line::default())
    }

    /// `warning: ...`, with the word in its colour.
    pub fn marked(&mut self, word: &str, style: Style, text: impl AsRef<str>) -> io::Result<()> {
        let mut lines = text.as_ref().split('\n');
        self.line(
            Line::styled(style, word)
                .and(": ")
                .and(lines.next().unwrap_or_default()),
        )?;
        // Further lines are part of this one, and show it.
        lines.try_for_each(|l| {
            self.line(Line::plain(if l.starts_with("  ") {
                l.to_owned()
            } else {
                format!("  {l}")
            }))
        })
    }

    pub fn error(&mut self, text: impl fmt::Display) -> io::Result<()> {
        self.marked("error", RED, text.to_string())
    }

    pub fn warning(&mut self, text: impl fmt::Display) -> io::Result<()> {
        self.marked("warning", YELLOW, text.to_string())
    }

    pub fn note(&mut self, text: impl fmt::Display) -> io::Result<()> {
        self.marked("check", YELLOW, text.to_string())
    }

    /// For a script to read: never wrapped, nor coloured.
    pub fn raw(&mut self, text: &str) -> io::Result<()> {
        self.to.write_all(harmless(text).as_bytes())?;
        self.to.write_all(b"\n")?;
        self.to.flush()
    }

    pub fn json(&mut self, data: &impl serde::Serialize) -> io::Result<()> {
        // What can't be seen is written as \u202E, say, which is the same JSON: it may be read in a terminal.
        let said = serde_json::to_string_pretty(data)?;
        let mut to = BufWriter::new(&mut self.to); // unbuffered, stdout is written a line at a time
        let mut at = 0;
        for (n, c) in hidden(&said) {
            to.write_all(text::slice(&said, at, n).as_bytes())?;
            c.encode_utf16(&mut [0; 2])
                .iter()
                .try_for_each(|unit| write!(to, "\\u{unit:04X}"))?;
            at = n + c.len_utf8();
        }
        to.write_all(text::slice_from(&said, at).as_bytes())?;
        to.write_all(b"\n")?;
        to.flush()
    }

    pub fn bytes(&mut self, data: &[u8]) -> io::Result<()> {
        self.to.write_all(data)?;
        self.to.flush()
    }

    /// Everything a check found. Many files with the same wrong are said once.
    pub fn report(&mut self, report: &Report) -> io::Result<()> {
        /// This many warnings that say the same of different files are said once, and this many of the
        /// files are named.
        const TOGETHER: usize = 4;
        const NAMED: usize = 20;
        let warnings = report.warnings();
        let mut alike: HashMap<&str, Vec<&Problem>> = HashMap::new();
        for warning in &warnings {
            alike.entry(&warning.message).or_default().push(warning);
        }
        for warning in &warnings {
            match alike.get(warning.message.as_str()).map(Vec::len) {
                None => {} // said already
                Some(n) if n < TOGETHER => self.warning(warning)?,
                Some(n) => {
                    self.warning(format!("{n} files: {}", warning.message))?;
                    let all = alike.remove(warning.message.as_str()).unwrap_or_default();
                    let short = |p: &&Problem| p.id().unwrap_or(&p.place).to_owned();
                    let more = if n > NAMED {
                        format!(" and {} more", n - NAMED)
                    } else {
                        String::new()
                    };
                    self.dim(format!(
                        "  {}{more}",
                        text::join(all.iter().take(NAMED).map(short), " ")
                    ))?;
                }
            }
        }
        report.errors().iter().try_for_each(|e| self.error(e))
    }
}

/// Whether someone is at a terminal, to answer a question or use the terminal UI.
pub fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

/// Ask whoever is at the terminal. None if there's no more to read.
pub fn ask(question: &str) -> Option<String> {
    let mut out = io::stdout();
    out.write_all(question.as_bytes()).and_then(|()| out.flush()).ok()?;
    let mut answer = String::new();
    match io::stdin().lock().read_line(&mut answer) {
        Ok(1..) => Some(answer.trim_end_matches(['\r', '\n']).to_owned()),
        _ => None,
    }
}

/// What a repeatable option was given, where each may hold several, separated by commas.
pub fn words_in<S: AsRef<str>>(chunks: &[S]) -> Vec<String> {
    let words = chunks.iter().flat_map(|c| c.as_ref().split(','));
    words
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}
