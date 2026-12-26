//! The README's clips: a made-up podcast player, from its first task to an agent working on it. What commands print and
//! what the terminal UI shows is real; only the captions, the keys called out, and the project's path are put in.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

use hark_core::{
    change::workspace::Loaded,
    config::Env,
    show::style::{Color, Style},
};
use hark_files::files::{create_dir_all, write_own};
use hark_tui::{App, Behind, DARK, picture};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
};
use xtask::screen::{Screen, env};

use super::{Done, driftwood, page, painted, run};

/// The dark theme's page, under a last row that's only part of a pixel high.
const PAGE: &str = "#121416";

/// Lines above the terminal: the caption's.
const ABOVE: u16 = 3;
/// How long a few typed letters are shown, in hundredths of a second.
const TYPING: u32 = 6;
const TYPED_AT_ONCE: usize = 3;

type Words = Vec<(Style, String)>;

fn bold(color: Color) -> Style {
    Style {
        color: Some(color),
        bold: true,
        ..Style::default()
    }
}

/// One GIF, a frame at a time.
struct Clip {
    frames: PathBuf,
    list: String,
    many: usize,
    caption: String,
    /// The terminal's columns and lines. All clips are as wide in pixels, so fewer make larger letters.
    size: (u16, u16),
}

impl Clip {
    fn new(scratch: &Path, name: &str, size: (u16, u16)) -> Done<Clip> {
        let frames = scratch.join(format!("clip-{name}"));
        create_dir_all(&frames)?;
        Ok(Clip {
            frames,
            list: String::new(),
            many: 0,
            caption: String::new(),
            size,
        })
    }

    /// A frame under the caption, for some hundredths of a second; `keys` are called out, if there are any.
    fn show(&mut self, screen: &Buffer, keys: &str, hundredths: u32) -> Done {
        let (wide, high) = self.size;
        let mut all = Buffer::empty(Rect::new(0, 0, wide, high + ABOVE));
        all.set_style(all.area, DARK.on(Behind::Page));
        all.set_string(2, 1, &self.caption, DARK.on(Behind::Page).patch(DARK.bold()));
        all.set_string(0, ABOVE - 1, "─".repeat(wide.into()), DARK.edge());
        if !keys.is_empty() {
            let said = format!("  {keys}  ");
            let x = wide.saturating_sub(u16::try_from(said.chars().count())? + 2);
            all.set_string(x, 1, said, DARK.choice(true, false, false).patch(DARK.chosen()));
        }
        for at in screen.area.positions() {
            let there = Position::new(at.x, at.y + ABOVE);
            if let (Some(from), Some(to)) = (screen.cell(at), all.cell_mut(there)) {
                *to = from.clone();
            }
        }
        let (svg, png) = (
            self.frames.join(format!("{:03}.svg", self.many)),
            self.frames.join(format!("{:03}.png", self.many)),
        );
        write_own(&svg, picture(&all, &DARK).as_bytes())?;
        run(
            "rsvg-convert",
            &[
                "-w",
                "1200",
                "-b",
                PAGE,
                &svg.to_string_lossy(),
                "-o",
                &png.to_string_lossy(),
            ],
        )?;
        self.list += &format!(
            "file '{}'\nduration {:.2}\n",
            png.display(),
            f64::from(hundredths) / 100.0
        );
        self.many += 1;
        Ok(())
    }

    /// The top of a web page under the caption, in the place of the terminal.
    fn page(&mut self, png: &Path, hundredths: u32) -> Done {
        let (wide, high) = self.size;
        self.show(&Buffer::empty(Rect::new(0, 0, wide, high)), "", hundredths)?;
        let frame = self.frames.join(format!("{:03}.png", self.many - 1));
        let made = self.frames.join(format!("{:03}-page.png", self.many - 1));
        let below = format!("[0][1]overlay=0:H*{ABOVE}/{}", high + ABOVE);
        run(
            "ffmpeg",
            &[
                "-loglevel",
                "error",
                "-y",
                "-i",
                &frame.to_string_lossy(),
                "-i",
                &png.to_string_lossy(),
                "-filter_complex",
                &below,
                "-pix_fmt",
                "rgba",
                &made.to_string_lossy(),
            ],
        )?;
        self.list = self
            .list
            .replace(&frame.display().to_string(), &made.display().to_string());
        Ok(())
    }

    fn save(mut self, gif: &Path) -> Done {
        // The last frame again, as ffmpeg's concat wants, so that its duration counts.
        let last = self.frames.join(format!("{:03}.png", self.many.max(1) - 1));
        self.list += &format!("file '{}'\n", last.display());
        let listed = self.frames.join("list.txt");
        write_own(&listed, self.list.as_bytes())?;
        run(
            "ffmpeg",
            &[
                "-loglevel",
                "error",
                "-y",
                // One frame that says another thing of its colours would have it begin the clip again.
                "-reinit_filter",
                "0",
                "-f",
                "concat",
                "-safe",
                "0",
                "-i",
                &listed.to_string_lossy(),
                "-vf",
                "split[a][b];[a]palettegen=max_colors=64[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
                &gif.to_string_lossy(),
            ],
        )
    }
}

/// A command line in a directory, where hark is the one that was just built.
struct Shell {
    directory: PathBuf,
    hark: PathBuf,
    home: PathBuf,
    lines: Vec<Words>,
    size: (u16, u16),
    /// The columns left of what a command prints.
    margin: u16,
}

impl Shell {
    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        let own = self.hark.parent().map(|p| p.display().to_string()).unwrap_or_default();
        command
            .current_dir(&self.directory)
            .env("PATH", format!("{own}:{}", std::env::var("PATH").unwrap_or_default()))
            .env("HOME", &self.home)
            .env("HARK_CONFIG", "")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("COLUMNS", (self.size.0 - 2 - self.margin).to_string())
            .stdin(Stdio::null());
        command
    }

    /// Done between scenes, and not shown.
    fn quietly(&self, line: &str) -> Done {
        let done = self.command("sh").args(["-ec", line]).output()?;
        if done.status.success() {
            return Ok(());
        }
        Err(format!("{line}: {}", String::from_utf8_lossy(&done.stderr)).into())
    }

    /// What a command prints in a terminal, as hark's own commands know it.
    fn said(&self, line: &str) -> Done<Vec<Words>> {
        let mut terminal = self.command("script");
        if cfg!(target_os = "macos") {
            terminal.args(["-q", "/dev/null", "sh", "-c", line]);
        } else {
            terminal.args(["-qec", line, "/dev/null"]);
        }
        let done = terminal.output()?;
        let said = String::from_utf8(done.stdout)?.replace(['\u{8}', '\r'], "");
        let said = said.strip_prefix("^D").unwrap_or(&said);
        // A scratch directory's path says nothing to anybody. It's long, so it may be over two lines, or on one of its own.
        let mut said = said.to_owned();
        for path in [self.directory.canonicalize()?, self.directory.clone()] {
            let path = path.display().to_string();
            said = said.replace(&path, "~/podcasts");
            for (at, _) in path.char_indices().skip(1) {
                let (start, end) = path.split_at(at);
                said = said.replace(&format!("{start}\n    {end}"), "~/podcasts");
            }
        }
        let said = said.replace(" \n    ~/podcasts", " ~/podcasts");
        if said.contains("/podcasts/") && !said.contains("~/podcasts/") {
            return Err(format!("{line} shows a scratch directory: {said}").into());
        }
        if !done.status.success() {
            return Err(format!("{line}: {said}").into());
        }
        Ok(said.trim_end().lines().map(painted).collect())
    }

    fn picture(&self) -> Result<Buffer, Box<dyn std::error::Error>> {
        let mut buffer = Buffer::empty(Rect::new(0, 0, self.size.0, self.size.1));
        buffer.set_style(buffer.area, DARK.on(Behind::Page));
        let fits = usize::from(self.size.1) - 1;
        let from = self.lines.len().saturating_sub(fits);
        for (row, line) in (1..).zip(self.lines.iter().skip(from)) {
            let mut column = 2;
            for (style, text) in line {
                let room = usize::from(self.size.0.saturating_sub(column + 1));
                column = buffer.set_stringn(column, row, text, room, DARK.drawn(*style)).0;
            }
        }
        Ok(buffer)
    }

    /// Type a command, with `mark` standing out; run it; and show what it says for this long.
    fn runs(&mut self, clip: &mut Clip, prompt: &str, typed: &str, mark: &str, hundredths: u32) -> Done {
        let who = Style::DIM;
        let start = self.lines.len();
        let letters: Vec<char> = typed.chars().collect();
        for shown in (0..letters.len()).step_by(TYPED_AT_ONCE).chain([letters.len()]) {
            let text: String = letters.iter().take(shown).collect();
            self.lines.truncate(start);
            for (n, line) in text.split('\n').enumerate() {
                let mut words = vec![(
                    who,
                    if n == 0 {
                        format!("{prompt} ")
                    } else {
                        "    ".to_owned()
                    },
                )];
                match line.split_once(mark).filter(|_| !mark.is_empty()) {
                    Some((before, after)) => words.extend([
                        (Style::PLAIN, before.to_owned()),
                        (bold(Color::Yellow), mark.to_owned()),
                        (Style::PLAIN, after.to_owned()),
                    ]),
                    None => words.push((Style::PLAIN, line.to_owned())),
                }
                self.lines.push(words);
            }
            clip.show(&self.picture()?, "", TYPING)?;
        }
        clip.show(&self.picture()?, "", if mark.is_empty() { 25 } else { 110 })?;
        self.lines.extend(self.said(&typed.replace("\\\n", ""))?);
        clip.show(&self.picture()?, "", hundredths)?;
        self.lines.push(Vec::new());
        Ok(())
    }

    /// What the person types to their agent.
    fn asks(&mut self, clip: &mut Clip, said: &str) -> Done {
        let start = self.lines.len();
        let letters = said.chars().count();
        for shown in (0..letters).step_by(TYPED_AT_ONCE).chain([letters]) {
            self.lines.truncate(start);
            self.lines.push(vec![
                (bold(Color::Green), "You    ".to_owned()),
                (Style::PLAIN.strong(), said.chars().take(shown).collect()),
            ]);
            clip.show(&self.picture()?, "", TYPING)?;
        }
        self.lines.push(Vec::new());
        clip.show(&self.picture()?, "", 70)
    }

    /// A command that the agent runs, all at once as it does, and what it reads.
    fn calls(&mut self, clip: &mut Clip, line: &str, hundredths: u32) -> Done {
        let margin = || (Style::DIM, "       ".to_owned());
        let mark = (bold(Color::Magenta), "▸ ".to_owned());
        self.lines.push(vec![margin(), mark, (Style::PLAIN, line.to_owned())]);
        clip.show(&self.picture()?, "", 60)?;
        for mut words in self.said(line)? {
            words.insert(0, (Style::DIM, "         ".to_owned()));
            self.lines.push(words);
        }
        clip.show(&self.picture()?, "", hundredths)
    }

    /// What it does that isn't a command.
    fn does(&mut self, clip: &mut Clip, what: &str, hundredths: u32) -> Done {
        let mark = (bold(Color::Magenta), "       ▸ ".to_owned());
        self.lines.push(vec![mark, (Style::DIM, what.to_owned())]);
        clip.show(&self.picture()?, "", hundredths)
    }

    fn answers(&mut self, clip: &mut Clip, said: &str, hundredths: u32) -> Done {
        self.lines.extend([
            Vec::new(),
            vec![
                (bold(Color::Magenta), "Agent  ".to_owned()),
                (Style::PLAIN, said.to_owned()),
            ],
        ]);
        clip.show(&self.picture()?, "", hundredths)
    }

    fn clear(&mut self) {
        self.lines.clear();
    }

    /// A clip as large as this is from now on.
    fn clip(&mut self, scratch: &Path, name: &str, size: (u16, u16)) -> Done<Clip> {
        self.clear();
        self.size = size;
        Clip::new(scratch, name, size)
    }

    /// That what's on screen tells the story: a date can come out another way on another day of the week.
    fn tells(&self, said: &str) -> Done {
        let all: String = self.lines.iter().flatten().map(|(_, text)| text.as_str()).collect();
        if all.contains(said) {
            return Ok(());
        }
        Err(format!("the tour was to say {said:?}, and says: {all}").into())
    }
}

/// Keys in the terminal UI, called out as `said`.
fn press(clip: &mut Clip, screen: &mut Screen, keys: &str, said: &str, hundredths: u32) -> Done {
    if !keys.is_empty() {
        screen.press(keys);
    }
    if let Some(cursor) = screen.typing {
        // The terminal's own while typing.
        screen
            .buffer
            .set_style(Rect::new(cursor.x, cursor.y, 1, 1), DARK.behind(Behind::Cursor));
    }
    clip.show(&screen.buffer, said, hundredths)
}

fn opened(plan: &Path, who: &Arc<Env>, size: (u16, u16)) -> Screen {
    let app = App::new(Loaded::load(&plan.join(".plan"), who), DARK, None, None);
    Screen::started(app, size)
}

/// The five clips, in `images` as `tour-NAME.gif`. `lived_in` is Driftwood, some weeks on.
pub fn tour(hark: &Path, lived_in: &Path, images: &Path, scratch: &Path) -> Done {
    let home = scratch.join("home");
    let project = scratch.join("podcasts");
    create_dir_all(&home)?;
    create_dir_all(&project)?;
    let mut shell = Shell {
        directory: project,
        hark: hark.to_owned(),
        home,
        lines: Vec::new(),
        size: (80, 24),
        margin: 0,
    };
    shell.quietly(
        "git init -q -b main; git config user.name 'Ana Ruiz'; git config user.email ana@driftwood.example; \
         echo '# Podcasts' > README.md; git add -A; git commit -qm 'Start'",
    )?;
    start(&mut shell, scratch, images)?;
    look(lived_in, scratch, images)?;
    dates(&mut shell, scratch, images)?;
    agent(&mut shell, scratch, images)?;
    report(&mut shell, scratch, images)
}

fn start(shell: &mut Shell, scratch: &Path, images: &Path) -> Done {
    let mut clip = shell.clip(scratch, "start", (74, 13))?;
    clip.caption = "Start a plan in any repository.".to_owned();
    shell.runs(&mut clip, "$", "hark init --yes --hooks", "", 130)?;
    shell.quietly("git add -A; git commit -qm 'Start a plan'")?;
    shell.clear();
    clip.caption = "Write down what needs doing. Each one is a Markdown file.".to_owned();
    shell.runs(&mut clip, "$", "hark new \"Play a podcast\"", "", 70)?;
    shell.runs(&mut clip, "$", "hark new \"Skip 30 seconds\"", "", 160)?;
    shell.clear();
    clip.caption = "Skipping needs playing first. Say so.".to_owned();
    shell.runs(&mut clip, "$", "hark require T2 --on T1", "", 60)?;
    shell.runs(&mut clip, "$", "hark next", "", 200)?;
    shell.tells("Play a podcast")?;
    shell.quietly("git add -A; git commit -qm 'Plan the player'; echo 'play()' > player.js; git add player.js")?;
    shell.clear();
    clip.caption = "Commit the work. The task closes itself.".to_owned();
    let commit = "git commit -q -m \"Play audio in the browser\" -m \"Fixes: T1\"";
    shell.runs(&mut clip, "$", commit, "Fixes: T1", 180)?;
    shell.tells("T00001 done")?;
    clip.caption = "And what waited for it is next.".to_owned();
    shell.runs(&mut clip, "$", "hark next", "", 260)?;
    shell.tells("Skip 30 seconds")?;
    shell.clear();
    clip.caption = "Stop losing your TODOs. Commit them.".to_owned();
    shell.lines.push(vec![
        (Style::DIM, "$ ".to_owned()),
        (Style::PLAIN, "uv tool install hark-tasks".to_owned()),
    ]);
    clip.show(&shell.picture()?, "", 260)?;
    clip.save(&images.join("tour-start.gif"))
}

fn look(lived_in: &Path, scratch: &Path, images: &Path) -> Done {
    let settings = scratch.join("hark.yml");
    write_own(&settings, b"tui: {editor: vim}\n")?;
    let who = Arc::new(Env {
        config: Some(settings),
        ..(*env(Some("ana"))).clone()
    });
    let size = (100, 25);
    let mut s = opened(lived_in, &who, size);
    let mut clip = Clip::new(scratch, "look", size)?;
    clip.caption = "Your whole plan, on one screen: just run hark.".to_owned();
    press(&mut clip, &mut s, "3", "", 320)?;
    clip.caption = "Find anything.".to_owned();
    press(&mut clip, &mut s, "/", "/", 40)?;
    for letter in "retries".chars() {
        press(&mut clip, &mut s, &letter.to_string(), "/", 10)?;
    }
    press(&mut clip, &mut s, "enter", "enter", 170)?;
    clip.caption = "Open it: what it says, what waits for it, its commits.".to_owned();
    press(&mut clip, &mut s, "enter", "enter", 340)?;
    clip.caption = "Edit it here. Vim's keys, if you like them.".to_owned();
    for (keys, said, hundredths) in [
        ("e", "e", 100),
        ("w", "w", 30),
        ("c w", "cw", 50),
        ("d u r", "cw", 15),
        ("a b l e", "cw", 60),
        ("escape", "esc", 50),
        (": w q", ":wq", 70),
        ("enter", ":wq", 160),
    ] {
        press(&mut clip, &mut s, keys, said, hundredths)?;
    }
    clip.caption = "Finish it, and what waited for it is ready.".to_owned();
    press(&mut clip, &mut s, "escape", "", 5)?;

    press(&mut clip, &mut s, "s", "s", 110)?;
    press(&mut clip, &mut s, "down", "↓", 30)?; // past handed-off
    press(&mut clip, &mut s, "down", "↓", 60)?;
    press(&mut clip, &mut s, "enter", "enter", 380)?;
    if !s.text().contains("Resume partial downloads  ready") {
        return Err(format!("the tour was to free what waited, and shows: {}", s.text()).into());
    }
    clip.save(&images.join("tour-look.gif"))
}

fn dates(shell: &mut Shell, scratch: &Path, images: &Path) -> Done {
    let plan = Loaded::load(&shell.directory.join(".plan"), &env(Some("ana"))).plan;
    let on = |days| plan.week.days_on(plan.today, days);
    let due = on(10);
    shell.quietly(&format!(
        "hark people add ben --name 'Ben Okafor' --email ben@driftwood.example; \
         hark new 'First release' --milestone --due {due}; hark move T1 T2 --to T3; hark estimate 3d T2; \
         hark assign ana T2; hark new 'Works offline' --parent T3 --estimate 1w --assign ben; \
         git add -A; git commit -qm 'Plan the first release'"
    ))?;
    let mut clip = shell.clip(scratch, "dates", (92, 17))?;
    clip.caption = "Estimates become dates.".to_owned();
    let mut s = opened(&shell.directory, &env(Some("ana")), clip.size);
    press(&mut clip, &mut s, "6", "", 300)?;
    shell.clear();
    shell.runs(&mut clip, "$", "hark forecast T3", "", 180)?;
    clip.caption = "Ben's away. Will you still ship?".to_owned();
    let away = format!("hark people away {}..{} ben", on(1), on(7));
    shell.runs(&mut clip, "$", &away, "", 60)?;
    shell.runs(&mut clip, "$", "hark forecast T3", "", 320)?;
    shell.tells("after it's due, for the days ben doesn't work")?;
    shell.quietly("git add -A; git commit -qm 'Ben is away'")?;
    shell.clear();
    clip.caption = "Waiting on someone else's fix? Say so.".to_owned();
    let wait = format!(
        "hark require T4 --link github:acme/player#1234 \\\n--what \"seeking works in Safari\" --expected {due}"
    );
    shell.runs(&mut clip, "$", &wait, "github:acme/player#1234", 120)?;
    shell.runs(&mut clip, "$", "hark forecast T3", "", 220)?;
    clip.caption = "See everything you're waiting for, and who to ask.".to_owned();
    shell.runs(&mut clip, "$", "hark waiting", "", 340)?;
    shell.quietly("git add -A; git commit -qm 'Wait for Safari'")?;
    clip.save(&images.join("tour-dates.gif"))
}

/// A conversation: what's said is written here, and the commands are run.
fn agent(shell: &mut Shell, scratch: &Path, images: &Path) -> Done {
    shell.quietly(
        "hark new 'Store downloads' --parent T3 --estimate 2d; git add -A; git commit -qm 'Store downloads'",
    )?;
    let mut clip = shell.clip(scratch, "agent", (96, 16))?;
    shell.margin = 10;
    clip.caption = "Talk to your coding agent. It works from the same plan.".to_owned();
    shell.asks(&mut clip, "What's next for the release?")?;
    shell.calls(&mut clip, "hark next", 170)?;
    shell.tells("Store downloads")?;
    shell.answers(
        &mut clip,
        "\"Skip 30 seconds\" is yours. Shall I take \"Store downloads\"?",
        230,
    )?;
    shell.clear();
    clip.caption = "What isn't its to decide, it asks.".to_owned();
    shell.asks(&mut clip, "Yes, go ahead.")?;
    shell.calls(&mut clip, "hark branch T5", 110)?;
    shell.calls(
        &mut clip,
        "hark new \"Keep Opus, or convert to MP3?\" --decision --owner ana --ids",
        70,
    )?;
    shell.calls(&mut clip, "hark require T5 --on T6", 90)?;
    shell.answers(
        &mut clip,
        "Before I store any: keep Opus as it comes, or convert it to MP3?",
        250,
    )?;
    shell.clear();
    clip.caption = "Your answer goes in the plan, and so does the finished work.".to_owned();
    shell.asks(&mut clip, "Keep Opus.")?;
    shell.calls(&mut clip, "hark status done T6 --answer T6=\"Keep Opus\"", 130)?;
    shell.quietly("echo 'store()' > downloads.js")?;
    shell.does(&mut clip, "writes downloads.js", 90)?;
    shell.quietly("git add -A")?;
    let commit = "git commit -q -m \"Store downloads as Opus\" -m \"Fixes: T5\"";
    shell.calls(&mut clip, commit, 170)?;
    shell.tells("T00005 done")?;
    shell.answers(
        &mut clip,
        "Done: downloads are stored as Opus, and the plan is up to date.",
        400,
    )?;
    clip.save(&images.join("tour-agent.gif"))
}

/// A page for those who won't install hark, from Driftwood on a worse day: Chi is away, and a date moves. In `images` it's
/// `report-light.png` and `report-dark.png` too.
fn report(shell: &mut Shell, scratch: &Path, images: &Path) -> Done {
    let again = scratch.join("again");
    create_dir_all(&again)?;
    shell.directory = driftwood(&shell.hark, &again)?;
    shell.margin = 0;
    let plan = Loaded::load(&shell.directory.join(".plan"), &env(Some("ana"))).plan;
    let on = |days| plan.week.days_on(plan.today, days);
    shell.quietly(&format!(
        "hark status done T6; hark people away {}..{} chi; git add -A; git commit -qm 'Chi is away'",
        on(1),
        on(15)
    ))?;
    let mut clip = shell.clip(scratch, "report", (100, 25))?;
    clip.caption = "Not everyone will install hark. Send them a page.".to_owned();
    shell.runs(&mut clip, "$", "hark report --since 2w -o status.html", "", 130)?;
    let html = shell.directory.join("status.html");
    for look in ["light", "dark"] {
        page(&html, &images.join(format!("report-{look}.png")), 1600, look)?;
    }
    let shown = scratch.join("shown.png");
    page(&html, &shown, 1200, "dark")?;
    clip.caption = "What's late, by how much, and why.".to_owned();
    clip.page(&shown, 600)?;
    shell.clear();
    clip.caption = "Or paste it in an email.".to_owned();
    shell.runs(&mut clip, "$", "hark report --since 2w | head -n 19", "", 420)?;
    shell.tells("after it's due")?;
    clip.save(&images.join("tour-report.gif"))
}
