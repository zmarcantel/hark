//! The terminal UI: the plan's views, each item, and every change that a command can make, with the plan
//! kept as it is on disk whoever changes it.
//!
//! `App` is all of it but the terminal: it's given keys and draws into a buffer, which is how the tests
//! use it. `run` gives it a terminal.

mod acts;
mod body;
mod canvas;
mod commit;
mod dialogs;
mod doc;
mod edit_text;
mod forms;
mod frame;
mod item;
mod jobs;
mod keys;
mod links;
mod list;
mod main_screen;
mod markdown;
mod pages;
mod palette;
mod parts;
mod state;
mod svg;
mod theme;
mod views;
mod watch;

use std::{
    backtrace::{Backtrace, BacktraceStatus},
    io::{self, IsTerminal, Write},
    panic,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    buffer::Buffer,
    crossterm::{
        cursor,
        event::{
            self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
            MouseButton, MouseEventKind,
        },
        execute, terminal,
    },
    layout::{Position, Rect},
};

use self::{
    canvas::{Canvas, Hit, cells},
    commit::CommitScreen,
    dialogs::{Confirm, Palette, Problems, Reading},
    item::ItemScreen,
    jobs::{Found, Work},
    main_screen::{MainScreen, leads_here},
    pages::{PageScreen, Pages, is_page},
    state::{Layer, Outside, State, Step, Want, Wheel},
    theme::Depth,
    watch::Watch,
};
pub use self::{
    keys::{Code, EVERY_KEY, Key, Modifiers, Pressed},
    state::MessageLevel,
    svg::picture,
    theme::{Behind, DARK, LIGHT, Theme},
};
use hark_core::{
    NAME,
    change::workspace::Loaded,
    config::{Setting, Tab},
    format::item::ItemId,
    keys::{Action, Global, Look},
    plan::Plan,
    show::style::{Line, Style},
    text,
};

/// Something in front of the views, and for which state of things it was last made.
struct Over {
    layer: Box<dyn Layer>,
    made: u64,
}

pub struct App {
    state: State,
    main: MainScreen,
    over: Vec<Over>,
    hits: Vec<(Rect, Hit)>,
    watch: Watch,
    ticked: Instant,
    spun: Instant,
    screenshot: bool,
    /// Where a screenshot goes: the current directory, unless a test says otherwise.
    pictures: PathBuf,
    size: (u16, u16),
}

impl App {
    pub fn new(read: Loaded, theme: Theme, root: Option<ItemId>, item: Option<ItemId>) -> App {
        let mut state = State::new(read, theme);
        state.root = root;
        state.reshow();
        if let Some(id) = item.filter(|i| state.plan().get(i).is_some()) {
            state.open(ItemScreen::new(&id));
        } else {
            // They were tabs, and a config may have one from then.
            match state.plan().config.text(Setting::TuiOpeningTab).and_then(Tab::parse) {
                Some(Tab::Stack) => state.open(PageScreen::new(Look::Stack)),
                Some(Tab::Coverage) => state.open(PageScreen::new(Look::Coverage)),
                _ => {}
            }
        }
        let mut app = App {
            main: MainScreen::new(&state),
            state,
            over: Vec::new(),
            hits: Vec::new(),
            watch: Watch::nothing(),
            ticked: Instant::now(),
            spun: Instant::now(),
            screenshot: false,
            pictures: PathBuf::new(),
            size: (80, 24),
        };
        app.follow();
        app
    }

    /// Keep up with the plan's files, as whoever changes them does.
    pub fn watch(&mut self) {
        self.watch = Watch::new(self.state.plan());
        self.state.look_around(); // at what changed since the plan was read
    }

    /// How a web page is opened, and how a text is given to the person's own editor: for a test.
    pub fn with(
        mut self,
        browse: fn(&str) -> io::Result<()>,
        edit: fn(&str, &str, &str) -> Result<hark_core::editor::Written, hark_core::editor::EditorError>,
    ) -> App {
        (self.state.browse, self.state.edit) = (browse, edit);
        self
    }

    /// How text is put on the clipboard: for a test.
    pub fn copying(mut self, copy: fn(&str) -> io::Result<()>) -> App {
        self.state.copy = copy;
        self
    }

    /// Where screenshots are saved: for a test.
    pub fn saving_pictures_in(mut self, directory: PathBuf) -> App {
        self.pictures = directory;
        self
    }

    pub fn is_over(&self) -> bool {
        self.state.quit
    }

    pub fn plan(&self) -> &Plan {
        self.state.plan()
    }

    /// Every message so far, and how serious each was.
    pub fn messages(&self) -> impl DoubleEndedIterator<Item = (MessageLevel, &str)> {
        self.state.messages.all.iter().map(|m| (m.severity, m.text.as_str()))
    }

    /// The item that the keys would change.
    pub fn current(&self) -> Option<ItemId> {
        match self.over.last() {
            Some(over) => over.layer.current(&self.state),
            None => self.main.current(&self.state),
        }
    }

    // -- what's asked of it --------------------------------------------------------------------

    pub fn event(&mut self, event: &Event) {
        match event {
            Event::Key(pressed) => {
                if let Some(key) = keys::pressed(pressed) {
                    self.key(key);
                }
            }
            Event::Paste(text) => {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                if let Some(over) = self.over.last_mut() {
                    over.layer.paste(&mut self.state, &text);
                }
                self.follow();
            }
            Event::Mouse(mouse) => {
                let at = Position {
                    x: mouse.column,
                    y: mouse.row,
                };
                match mouse.kind {
                    MouseEventKind::Down(MouseButton::Left) => self.click(at),
                    MouseEventKind::ScrollDown => self.wheel(true, at),
                    MouseEventKind::ScrollUp => self.wheel(false, at),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn key(&mut self, key: Key) {
        self.deal_with(key);
        self.follow();
    }

    fn deal_with(&mut self, key: Key) {
        let state = &mut self.state;
        let masked = self.over.last().is_some_and(|o| o.layer.masks());
        if key == Key(Modifiers::CTRL, Code::Char('q')) && !masked {
            return self.quit();
        }
        // An error stays until it's dismissed, so that has to work from anywhere.
        let failed = state
            .messages
            .showing()
            .is_some_and(|m| m.severity == MessageLevel::Error);
        if failed
            && state
                .keymap
                .action(key, |a| a == Action::Global(Global::Dismiss))
                .is_some()
        {
            state.messages.dismiss();
            if !masked {
                return;
            }
        }
        match self.over.last_mut() {
            Some(over) => {
                let step = over.layer.key(state, key);
                let (fills, typing, edits) = (over.layer.fills(), over.layer.typing(), over.layer.edits());
                match step {
                    Step::Close => self.close(),
                    Step::Pass if fills && !typing => self.anywhere(key, edits),
                    _ => {}
                }
            }
            None => {
                if !self.main.key(state, key) {
                    self.anywhere(key, true);
                }
            }
        }
    }

    /// Quit, once whoever has text that isn't saved says to.
    fn quit(&mut self) {
        match self.over.iter().rposition(|o| o.layer.unsaved()) {
            None => self.state.quit = true,
            Some(n) if n + 1 == self.over.len() => self.state.open(
                Confirm::new(
                    "Quit without saving?",
                    "What you've typed will be lost.",
                    |state, yes| state.quit = yes,
                )
                .danger(),
            ),
            // What's in front asks about that text already.
            Some(_) => {}
        }
    }

    /// What a key does on any screen that isn't a dialog.
    fn anywhere(&mut self, key: Key, edits: bool) {
        match key {
            Key(Modifiers::CTRL, Code::Char('p')) => {
                let current = self.current();
                self.state.on_item(current);
                return self.state.open(Palette::new(&self.state));
            }
            Key(Modifiers::CTRL, Code::Char('c')) => {
                return self.state.tell(format!("{} quits.", self.state.key_for(Global::Quit)));
            }
            _ => {}
        }
        let action = self.state.keymap.action(key, |a| match a {
            Action::Global(_) => true,
            Action::Edit(_) => edits,
            Action::Look(view) => leads_here(view) || view == Look::Pages || is_page(view),
            Action::Detail(_) => false,
        });
        action.into_iter().for_each(|a| self.act(a));
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Global(global) => match global {
                Global::Quit => self.state.quit = true,
                Global::Keys => self.state.open(Reading::keys(&self.state)),
                Global::Problems => self.state.open(Problems::new(&self.state)),
                Global::Dismiss => self.state.messages.dismiss(),
                Global::Messages => {
                    self.state.messages.unread = 0;
                    self.state.open(Reading::messages(&self.state));
                }
            },
            Action::Edit(edit) => {
                let current = self.current();
                let page = self.over.last().and_then(|o| o.layer.page());
                self.state.on_page(page);
                let just_made = self.over.last().is_some_and(|o| o.layer.just_made());
                acts::act(&mut self.state, edit, current, just_made);
            }
            Action::Look(Look::Pages) => self.state.open(Pages::default()),
            Action::Look(view) if is_page(view) => self.state.open(PageScreen::new(view)),
            Action::Look(view) if leads_here(view) => {
                self.over.clear();
                self.main.act(&mut self.state, view);
            }
            Action::Look(view) if self.over.is_empty() => self.main.act(&mut self.state, view),
            // A key told of at the bottom of some other screen: as if it had been pressed.
            Action::Look(_) | Action::Detail(_) => {
                if let Some(key) = self.state.keymap.key(action) {
                    self.deal_with(key);
                }
            }
        }
    }

    fn close(&mut self) {
        self.over.pop();
        // What's in front now may have waited for that: to close because its item is gone, say.
        if let Some(over) = self.over.last_mut() {
            over.made = 0;
        }
    }

    fn click(&mut self, at: Position) {
        if self.state.messages.showing().is_some() && self.hit(at).is_some_and(|(_, h)| h == Hit::Dismiss) {
            return self.state.messages.dismiss();
        }
        let Some((place, hit)) = self.hit(at) else {
            return;
        };
        // Where in it, as rows and text count columns.
        let within = usize::from(at.x - place.x);
        let hit = match hit {
            Hit::Key(key) => return self.key(key),
            Hit::Do(action) => {
                self.act(action);
                return self.follow();
            }
            Hit::Item(id) => {
                if let Some(id) = self.state.plan().canonical(&id) {
                    self.state.open(ItemScreen::new(&id));
                }
                return self.follow();
            }
            Hit::Commit(sha) => {
                // From a dialog too, which is done with then.
                if self.over.last().is_some_and(|o| !o.layer.fills()) {
                    self.close();
                }
                self.state.open(CommitScreen::new(&sha));
                return self.follow();
            }
            Hit::Row { list, row, column } => Hit::Row {
                list,
                row,
                column: column.max(within),
            },
            Hit::Text { field, line, column } => Hit::Text {
                field,
                line,
                column: (column + within).saturating_sub(1),
            },
            hit => hit,
        };
        match self.over.last_mut() {
            Some(over) => {
                if over.layer.click(&mut self.state, &hit) == Step::Close {
                    self.close();
                }
            }
            None => self.main.click(&mut self.state, &hit),
        }
        self.follow();
    }

    /// The last thing drawn where this is.
    fn hit(&self, at: Position) -> Option<(Rect, Hit)> {
        self.hits.iter().rev().find(|(place, _)| place.contains(at)).cloned()
    }

    fn wheel(&mut self, down: bool, at: Position) {
        let at = Wheel {
            column: at.x,
            right: u32::from(at.x) * 3 > u32::from(self.size.0) * 2,
        };
        match self.over.last_mut() {
            Some(over) => over.layer.wheel(&mut self.state, down, at),
            None => self.main.wheel(&mut self.state, down, at),
        }
    }

    // -- what follows ----------------------------------------------------------------------------

    /// Do what was asked for, and bring what shows up to date.
    fn follow(&mut self) {
        loop {
            for want in std::mem::take(&mut self.state.wants) {
                match want {
                    Want::Open(layer) => {
                        // From one page to another, and escape is back to what was before both.
                        if layer.is_page() && self.over.last().is_some_and(|o| o.layer.is_page()) {
                            self.over.pop();
                        }
                        self.over.push(Over { layer, made: 0 });
                    }
                    Want::Home => self.over.clear(),
                    Want::Behind => {
                        let page = self.over.iter().rposition(|o| o.layer.is_page());
                        self.over.truncate(page.map_or(0, |n| n + 1));
                    }
                    Want::Screenshot => self.screenshot = true,
                    Want::Edit(what) => self.outside(&what),
                }
            }
            self.refresh();
            if self.state.wants.is_empty() {
                break;
            }
        }
    }

    fn refresh(&mut self) {
        let version = self.state.version;
        let shown = self.over.iter().rposition(|o| o.layer.fills());
        if shown.is_none() {
            self.main.refresh(&mut self.state);
        }
        let mut n = shown.unwrap_or(0);
        while n < self.over.len() {
            let top = n + 1 == self.over.len();
            let Some(over) = self.over.get_mut(n) else {
                break;
            };
            if over.made != version {
                over.made = version;
                if over.layer.refresh(&mut self.state, top) == Step::Close {
                    self.over.remove(n);
                    if let Some(under) = self.over.last_mut() {
                        under.made = 0;
                    }
                    return self.refresh();
                }
            }
            n += 1;
        }
    }

    fn outside(&mut self, what: &Outside) {
        // Left and come back to, if there's a terminal to leave.
        let held = io::stdout().is_terminal() && terminal::is_raw_mode_enabled().unwrap_or(false);
        if held {
            let _ = leave(&mut io::stdout());
        }
        acts::outside(&mut self.state, what);
        if held {
            let _ = enter(&mut io::stdout());
            self.size = (0, 0); // what's on the terminal isn't what was drawn: draw it all
        }
    }

    /// Take in what has been worked out or has changed on disk, waiting this long for something. Whether
    /// anything may look different.
    pub fn work(&mut self, wait: Duration) -> bool {
        let mut any = false;
        let mut wait = wait;
        while let Some(done) = self.state.jobs.arrived(wait) {
            wait = Duration::ZERO;
            any = true;
            let was_reading = done.work == Work::Reading;
            match self.state.arrived(done) {
                Some(Found::Archivable(found)) => palette::offer_to_archive(&mut self.state, found),
                Some(found) => {
                    self.main.arrived(&mut self.state, &found);
                    self.over
                        .iter_mut()
                        .for_each(|o| o.layer.arrived(&mut self.state, &found));
                }
                None => {}
            }
            if was_reading {
                self.state.read_changes(); // anything that arrived as it finished
            }
        }
        let changed = self.watch.changed();
        if !changed.is_empty() {
            self.changed(changed);
            any = true;
        }
        if self.ticked.elapsed() >= Duration::from_secs(3) {
            self.ticked = Instant::now();
            self.state.look_around();
            if let Some(over) = self.over.last_mut() {
                over.layer.tick(&mut self.state);
            }
        }
        if self.state.jobs.any() && self.spun.elapsed() >= Duration::from_millis(80) {
            self.spun = Instant::now();
            self.state.spin();
            any = true;
        }
        any |= self.state.messages.fade(Instant::now());
        self.follow();
        any
    }

    /// Told that the files in these places changed.
    pub fn changed(&mut self, places: impl IntoIterator<Item = String>) {
        self.state.heard(places);
    }

    /// Until nothing is being worked out: for a test.
    pub fn settle(&mut self) {
        while self.state.jobs.any() {
            self.work(Duration::from_millis(20));
        }
        self.follow();
    }

    // -- drawing ---------------------------------------------------------------------------------

    /// Draw it all. Gives back where typing goes, if it goes anywhere.
    pub fn draw(&mut self, buffer: &mut Buffer) -> Option<Position> {
        let area = buffer.area;
        self.size = (area.width, area.height);
        let mut canvas = Canvas::new(buffer, self.state.theme);
        if area.width < 20 || area.height < 8 {
            canvas.text(area.x, area.y, area.width, "Too small a window", canvas.theme.text());
            return None;
        }
        let shown = self.over.iter().rposition(|o| o.layer.fills());
        if shown.is_none() {
            self.main.draw(&self.state, &mut canvas);
        }
        for over in self.over.iter_mut().skip(shown.unwrap_or(0)) {
            over.layer.draw(&self.state, &mut canvas);
        }
        self.draw_message(&mut canvas);
        let (hits, typing) = canvas.into_hits();
        self.hits = hits;
        if std::mem::take(&mut self.screenshot) {
            let name = format!(
                "{}-{}.svg",
                hark_core::NAME,
                jiff::Timestamp::now()
                    .to_zoned_datetime(self.state.plan().zone.clone())
                    .strftime("%Y%m%d-%H%M%S")
            );
            let path = self.pictures.join(name);
            match hark_core::storage::files::create_new(&path, picture(buffer, &self.state.theme).as_bytes()) {
                Ok(()) => self.state.tell(format!("Saved {}.", path.display())),
                Err(e) => self.state.error(format!("Can't save {}: {e}", path.display())),
            }
        }
        typing
    }

    /// The last thing said, over the bottom right of whatever's on screen.
    fn draw_message(&self, canvas: &mut Canvas<'_>) {
        let Some(message) = self.state.messages.showing() else {
            return;
        };
        let (all, theme) = (canvas.area(), canvas.theme);
        let edge = theme.drawn(match message.severity {
            MessageLevel::Information => Style::GOOD,
            MessageLevel::Warning => Style::WARNING,
            MessageLevel::Error => Style::STOPPED,
        });
        let room = usize::from(all.width.saturating_sub(8)).min(70);
        let mut lines: Vec<Line> = message
            .text
            .lines()
            .flat_map(|l| Line::plain(l).wrapped(room))
            .collect();
        let most = usize::from(all.height / 2).max(1);
        if lines.len() > most {
            lines.truncate(most.saturating_sub(1));
            lines.push(Line::dim(format!(
                "… {} shows the rest",
                self.state.key_named(Global::Messages)
            )));
        }
        if message.severity == MessageLevel::Error {
            lines.push(Line::dim(format!(
                "{} dismisses",
                self.state.key_named(Global::Dismiss)
            )));
        }
        let wide = cells(lines.iter().map(Line::width).max().unwrap_or(0)) + 4;
        let high = cells(lines.len()) + 2;
        let area = Rect {
            x: all.right().saturating_sub(wide + 1),
            y: all.bottom().saturating_sub(high + 2),
            width: wide,
            height: high,
        };
        canvas.blank(area, Behind::Bar);
        for y in area.y..area.bottom() {
            canvas.text(area.x, y, 1, "▌", edge);
        }
        for (line, y) in lines.into_iter().zip(area.y + 1..) {
            canvas.line(area.x + 2, y, area.width.saturating_sub(3), line);
        }
        canvas.hit(area, Hit::Dismiss);
    }
}

// -- the terminal ------------------------------------------------------------------------------------

fn enter(out: &mut impl Write) -> io::Result<()> {
    terminal::enable_raw_mode()?;
    execute!(
        out,
        terminal::EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )
}

fn leave(out: &mut impl Write) -> io::Result<()> {
    execute!(
        out,
        DisableBracketedPaste,
        DisableMouseCapture,
        terminal::LeaveAlternateScreen,
        cursor::Show
    )?;
    terminal::disable_raw_mode()
}

/// The terminal as it was, however this ends. If that's in a crash, then what it said of itself: said while the
/// screen is up, it would go with the screen.
struct Restored {
    said: Arc<Mutex<Vec<String>>>,
}

impl Restored {
    /// What says so from here on is kept, whichever thread it's in. What's caught, and told on the screen, is too: it
    /// may have to do with a crash that comes after.
    fn when_dropped() -> Restored {
        let said = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&said);
        panic::set_hook(Box::new(move |why| {
            let trace = Backtrace::capture();
            let trace = match trace.status() {
                BacktraceStatus::Captured => format!("\n{trace}"),
                _ => String::new(),
            };
            let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
            kept.push(format!("{why}{trace}"));
        }));
        Restored { said }
    }
}

impl Drop for Restored {
    fn drop(&mut self) {
        let _ = leave(&mut io::stdout());
        if thread::panicking() {
            let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = writeln!(
                io::stderr(),
                "{NAME} {} crashed, which is a fault in {NAME}. What it was changing is whole or not made at all.\n\
                 Please report it, with what follows: {}/issues\n\n{}",
                env!("CARGO_PKG_VERSION"),
                env!("CARGO_PKG_REPOSITORY"),
                text::join(said.iter(), "\n")
            );
        }
    }
}

/// End the program if it's been told to stop, or its terminal has gone, and it's still waiting for its answer
/// a second later: crossterm reads from a terminal that was closed for ever, and never gives it back.
fn leave_if_stuck(stopped: Arc<AtomicBool>, listening: Arc<AtomicBool>) {
    const LOOK: Duration = Duration::from_millis(100);
    let had_terminal = io::stdout().is_terminal();
    thread::spawn(move || {
        let mut stuck = 0;
        loop {
            thread::sleep(LOOK);
            if had_terminal && (!io::stdout().is_terminal() || hark_core::storage::platform::is_hung_up()) {
                stopped.store(true, Ordering::Relaxed);
            }
            stuck = if stopped.load(Ordering::Relaxed) && listening.load(Ordering::Relaxed) {
                stuck + 1
            } else {
                0
            };
            if stuck >= 10 {
                let _ = leave(&mut io::stdout());
                std::process::exit(1);
            }
        }
    });
}

/// Run it in the terminal until it's left.
pub fn run(read: Loaded, root: Option<ItemId>, item: Option<ItemId>) -> io::Result<()> {
    let variable = |name: &str| std::env::var(name).ok();
    let depth = Depth::of_terminal(variable);
    let mut app = App::new(read, Theme::of_terminal(variable("COLORFGBG").as_deref()), root, item);
    app.watch();
    let stopped = Arc::new(AtomicBool::new(false));
    hark_core::storage::files::stops_on_signals_itself(); // after putting the terminal back
    for signal in hark_core::storage::platform::STOPS {
        signal_hook::flag::register(signal, Arc::clone(&stopped))?;
    }
    let _restored = Restored::when_dropped();
    enter(&mut io::stdout())?;
    let listening = Arc::new(AtomicBool::new(false));
    leave_if_stuck(Arc::clone(&stopped), Arc::clone(&listening));
    // Only while it waits for a key may it be ended from outside: not with an editor open, or a file half read.
    let listen = |wait: Duration| {
        listening.store(true, Ordering::Relaxed);
        let heard = event::poll(wait).and_then(|any| any.then(event::read).transpose());
        listening.store(false, Ordering::Relaxed);
        heard
    };
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut draws = true;
    while !app.is_over() && !stopped.load(Ordering::Relaxed) {
        if draws {
            if app.size == (0, 0) {
                listening.store(true, Ordering::Relaxed); // it asks where the cursor is, and waits to be told
                let cleared = terminal.clear();
                listening.store(false, Ordering::Relaxed);
                cleared?;
            }
            let theme = app.state.theme;
            terminal.draw(|frame| {
                let typing = app.draw(frame.buffer_mut());
                depth.show(frame.buffer_mut(), &theme);
                typing.into_iter().for_each(|at| frame.set_cursor_position(at));
            })?;
        }
        let busy = app.state.jobs.any() || app.watch.is_settling();
        draws = false;
        let mut heard = listen(Duration::from_millis(if busy { 30 } else { 100 }))?;
        // All that's waiting: holding a key down on a big plan must not leave a queue of them.
        while let Some(event) = heard {
            app.event(&event);
            draws = true;
            heard = if app.is_over() { None } else { listen(Duration::ZERO)? };
        }
        draws |= app.work(Duration::ZERO);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;
