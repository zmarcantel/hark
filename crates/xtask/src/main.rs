//! Work on hark that isn't hark: the README's pictures, and how long a big plan takes. `cargo xtask`
//! runs it (see `.cargo/config.toml`); `cargo test` and `cargo build` leave it be.
//!
//! - `cargo xtask media`: the README's pictures and the TUI's tour, in docs/images, from a made-up project, and
//!   the plugin's icon. Needs python3, rsvg-convert, and ffmpeg.
//! - `cargo xtask screens PLAN`: every screen of the TUI over a plan, in target/screens. KEYS instead gives
//!   the keys to press, with a comma between pictures, SIZE the size, and OUT where to.
//! - `cargo xtask commands PLAN [COMMAND,...]`: what commands print, as pictures.
//! - `cargo xtask times PLAN`: how long the TUI takes over a plan, step by step. Build with --release.

use std::{
    env::{args, var},
    error::Error,
    io,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use hark_core::{
    change::workspace::Loaded,
    show::style::{Color, Style},
};
use hark_files::files::{Scratch, create_dir_all, write_own};
use hark_tui::{App, DARK, Key, LIGHT, Theme, picture};
use ratatui::{buffer::Buffer, layout::Rect, style::Style as Drawn};
use xtask::screen::{Screen, env};

type Done<T = ()> = Result<T, Box<dyn Error>>;

fn top() -> io::Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize()
}

fn main() -> Done {
    let given: Vec<String> = args().skip(1).collect();
    let directory = || given.get(1).map(PathBuf::from).ok_or("which plan? Name its directory");
    match given.first().map(String::as_str) {
        Some("media") => media(),
        Some("screens") => screens(&directory()?.join(".plan")),
        Some("commands") => {
            let list = given.get(2).map_or("next,show T00006,check", String::as_str);
            commands(
                &hark(false)?,
                &directory()?,
                list,
                &out_or(top()?.join("target/screens"))?,
                100,
            )
        }
        Some("times") => times(&directory()?.join(".plan")),
        _ => {
            eprintln!("cargo xtask media | screens PLAN | commands PLAN [COMMAND,...] | times PLAN");
            std::process::exit(2);
        }
    }
}

fn out_or(default: PathBuf) -> io::Result<PathBuf> {
    let out = var("OUT").map_or(default, PathBuf::from);
    create_dir_all(&out)?;
    Ok(out)
}

/// The program, built if it must be.
fn hark(release: bool) -> Done<PathBuf> {
    let mut cargo = Command::new(var("CARGO").unwrap_or("cargo".to_owned()));
    cargo.args(["build", "--package", "hark-tasks"]).current_dir(top()?);
    if release {
        cargo.arg("--release");
    }
    if !cargo.status()?.success() {
        return Err("hark didn't build".into());
    }
    let profile = if release { "release" } else { "debug" };
    Ok(top()?.join("target").join(profile).join("hark"))
}

fn run(program: &str, args: &[&str]) -> Done {
    let done = Command::new(program).args(args).status();
    if done.is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err(format!("{program} {args:?} failed: is it installed?").into())
    }
}

// -- the README's pictures ------------------------------------------------------------------------

/// The README's pictures, from Driftwood, a made-up podcast player with a lived-in plan.
fn media() -> Done {
    let hark = hark(true)?;
    let scratch = Scratch::new()?;
    let project = scratch.path().join("driftwood");
    let made = Command::new("python3")
        .arg(top()?.join("docs/media/demo.py"))
        .arg(&project)
        .env("HARK", &hark)
        .status()?;
    if !made.success() {
        return Err("the made-up project wasn't made".into());
    }
    let images = out_or(top()?.join("docs/images"))?;
    // The plugin's icon, which has to be a PNG.
    let icon = |path: &str| top().map(|t| t.join(path).display().to_string());
    run(
        "rsvg-convert",
        &[
            "-w",
            "1024",
            &icon("docs/images/icon.svg")?,
            "-o",
            &icon(".claude-plugin/icon.png")?,
        ],
    )?;
    commands(&hark, &project, "next,show T00006,check", &images, 100)?;
    let who = env(Some("ana"));
    let shot = |name: &str, keys: &str| {
        let mut s = Screen::started(
            App::new(Loaded::load(&project.join(".plan"), &who), DARK, None, None),
            (120, 32),
        );
        s.press(keys);
        write_own(&images.join(format!("tui-{name}.svg")), s.picture(&DARK).as_bytes())
    };
    shot("outline", "3")?;
    shot("gantt", "6")?;
    shot("browse", "4")?;
    shot("item", ": 7 enter")?;
    tour(&project, &who, &images, scratch.path())?;
    println!("pictures in {}", images.display());
    Ok(())
}

/// A walk through the TUI as a GIF: a few seconds on each screen.
fn tour(project: &Path, who: &std::sync::Arc<hark_core::config::Env>, images: &Path, scratch: &Path) -> Done {
    // What's pressed, and how long what it shows stays, in tenths of a second.
    let steps: [(&str, u32); 11] = [
        ("1", 25),
        ("2", 25),
        ("3", 25),
        ("/ o f f l i n e", 20),
        ("enter", 25),
        ("4", 25),
        ("6", 30),
        ("3", 10),
        (": 6 enter", 30),
        // To its commits, and into the one that started it.
        ("shift+tab down", 12),
        ("enter", 30),
    ];
    // A flurry of vim's keys in an item's body: five seconds of it at most.
    let vim: [(&str, u32); 14] = [
        ("e", 8),
        ("j j", 3),
        ("w w", 3),
        ("d w", 4),
        ("c w", 3),
        ("r a n g e s", 4),
        ("escape", 2),
        ("V j", 5),
        ("y", 2),
        ("p", 4),
        ("u", 3),
        ("d d", 3),
        (".", 2),
        (": w q", 4),
    ];
    let last: [(&str, u32); 3] = [("escape escape 2", 15), (": e enter", 20), ("s", 30)];
    let frames = scratch.join("frames");
    let start = |who| {
        Screen::started(
            App::new(Loaded::load(&project.join(".plan"), who), DARK, None, None),
            (120, 32),
        )
    };
    let settings = scratch.join("hark.yml");
    write_own(&settings, b"tui: {editor: vim}\n")?;
    let vims = std::sync::Arc::new(hark_core::config::Env {
        config: Some(settings),
        ..(**who).clone()
    });
    let (mut plain, mut edited) = (start(who), start(&vims));
    edited.press(": 7 enter");
    let all = steps
        .iter()
        .map(|step| (step, false))
        .chain(vim.iter().map(|step| (step, true)))
        .chain(last.iter().map(|step| (step, false)));
    let mut list = String::new();
    let mut many = 0;
    for (n, ((keys, tenths), in_vim)) in all.enumerate() {
        many = n + 1;
        let s = if in_vim { &mut edited } else { &mut plain };
        s.press(keys);
        if in_vim {
            call_out(s, keys);
        }
        let svg = frames.join(format!("{n:02}.svg"));
        let png = frames.join(format!("{n:02}.png"));
        write_own(&svg, s.picture(&DARK).as_bytes())?;
        run(
            "rsvg-convert",
            &["-w", "1200", &svg.to_string_lossy(), "-o", &png.to_string_lossy()],
        )?;
        list += &format!("file '{}'\nduration {}\n", png.display(), f64::from(*tenths) / 10.0);
    }
    // The last frame again, as ffmpeg's concat wants, so that its duration counts.
    list += &format!(
        "file '{}'\n",
        frames.join(format!("{:02}.png", many.max(1) - 1)).display()
    );
    let listed = frames.join("list.txt");
    write_own(&listed, list.as_bytes())?;
    let gif = images.join("tour.gif");
    run(
        "ffmpeg",
        &[
            "-loglevel",
            "error",
            "-y",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            &listed.to_string_lossy(),
            "-vf",
            "split[a][b];[a]palettegen=max_colors=64[p];[b][p]paletteuse=dither=none",
            &gif.to_string_lossy(),
        ],
    )
}

/// Say over the body editor that it takes vim's keys, and which were just pressed; and show the cursor, which
/// is the terminal's own while typing.
fn call_out(s: &mut Screen, keys: &str) {
    if let Some(cursor) = s.typing {
        s.buffer
            .set_style(Rect::new(cursor.x, cursor.y, 1, 1), Drawn::new().bg(DARK.cursor));
    }
    let pressed: String = keys.split(' ').map(|k| if k == "escape" { "esc" } else { k }).collect();
    let lines = [
        String::new(),
        "  Prefer vim's keys?".to_owned(),
        "  Set tui.editor: vim".to_owned(),
        String::new(),
        format!("  {pressed}"),
        String::new(),
    ];
    let wide: u16 = 34;
    let x = s.buffer.area.width.saturating_sub(wide + 4);
    for (y, line) in (18..).zip(&lines) {
        let style = Drawn::new()
            .bg(DARK.lines)
            .fg(if y == 22 { DARK.accent } else { DARK.text })
            .bold();
        s.buffer
            .set_string(x, y, format!("{line:<0$}", usize::from(wide)), style);
    }
}

// -- pictures of what commands print --------------------------------------------------------------

/// What each command prints in `directory`, as a terminal with the TUI's dark colours shows it, in
/// `out` as `cli-NAME.svg`: the commands are a list with a comma between them.
fn commands(hark: &Path, directory: &Path, list: &str, out: &Path, wide: u16) -> Done {
    for command in list.split(',').map(str::trim) {
        // In a terminal, as a person sees it: lines are fitted to its width only there. `script` gives it
        // one, and echoes the end of its input as ^D and two backspaces first, and a carriage return at each line's end.
        let mut terminal = Command::new("script");
        if cfg!(target_os = "macos") {
            terminal
                .args(["-q", "/dev/null"])
                .arg(hark)
                .args(command.split_whitespace());
        } else {
            terminal.args(["-qec", &format!("{} {command}", hark.display()), "/dev/null"]);
        }
        let done = terminal
            .current_dir(directory)
            .env("COLUMNS", wide.to_string())
            .stdin(std::process::Stdio::null())
            .output()?;
        let said = String::from_utf8(done.stdout)?.replace(['\u{8}', '\r'], "");
        let said = said.strip_prefix("^D").unwrap_or(&said).to_owned();
        let mut lines = vec![vec![(
            Style {
                dim: true,
                ..Style::default()
            },
            format!("$ hark {command}"),
        )]];
        lines.extend(said.trim_end().lines().map(painted));
        let mut buffer = Buffer::empty(Rect::new(0, 0, wide + 2, u16::try_from(lines.len() + 2)?));
        buffer.set_style(buffer.area, DARK.plain());
        for (row, line) in (1..).zip(&lines) {
            let mut column = 1;
            for (style, text) in line {
                column = buffer.set_stringn(column, row, text, usize::MAX, DARK.drawn(*style)).0;
            }
        }
        let name = command.split_whitespace().next().ok_or("an empty command")?;
        println!("== {name}\n{said}");
        write_own(&out.join(format!("cli-{name}.svg")), picture(&buffer, &DARK).as_bytes())?;
    }
    Ok(())
}

/// A line that the command line printed, in pieces as it styled them.
fn painted(line: &str) -> Vec<(Style, String)> {
    let mut out = Vec::new();
    let mut style = Style::default();
    let mut rest = line;
    while let Some((before, (codes, after))) = rest
        .split_once("\x1b[")
        .and_then(|(before, after)| Some((before, after.split_once('m')?)))
    {
        out.push((style, before.to_owned()));
        style = Style::default();
        for code in codes.split(';') {
            match code {
                "1" => style.bold = true,
                "2" => style.dim = true,
                "9" => style.strike = true,
                "31" => style.color = Some(Color::Red),
                "32" => style.color = Some(Color::Green),
                "33" => style.color = Some(Color::Yellow),
                "34" => style.color = Some(Color::Blue),
                "35" => style.color = Some(Color::Magenta),
                "36" => style.color = Some(Color::Cyan),
                _ => {} // 0, which ends it
            }
        }
        rest = after;
    }
    out.push((style, rest.to_owned()));
    out
}

// -- the TUI's screens ----------------------------------------------------------------------------

fn screens(plan: &Path) -> Done {
    let who = env(Some(&var("WHO").unwrap_or("ana".to_owned())));
    let out = out_or(top()?.join("target/screens"))?;
    let draw = |name: &str, theme: Theme, size, keys: &str| -> io::Result<()> {
        let app = App::new(Loaded::load(plan, &who), theme, None, None);
        let mut s = Screen::started(app, size);
        s.press(keys.trim());
        println!("== {name}: {keys}\n{}", s.text());
        write_own(&out.join(format!("{name}.svg")), s.picture(&theme).as_bytes())
    };
    if let Ok(keys) = var("KEYS") {
        let size = var("SIZE").unwrap_or("140x36".to_owned());
        let (wide, high) = size.split_once('x').ok_or("SIZE is like 140x36")?;
        let theme = if var("LIGHT").is_ok() { LIGHT } else { DARK };
        for (n, keys) in keys.split(',').enumerate() {
            draw(&format!("look{n}"), theme, (wide.parse()?, high.parse()?), keys)?;
        }
        return Ok(());
    }
    let all = [
        ("for-me", "1"),
        ("now", "2"),
        ("outline", "3"),
        ("browse", "4"),
        ("stack", "5"),
        ("gantt", "6"),
        ("decisions", "7"),
        ("coverage", "8 down down down"),
        ("item", "2 enter"),
        ("needs", ": 8 enter ["),
        ("document", "8 down down enter c"),
        ("editor", ": 6 enter e"),
        ("new-item", "3 n"),
        ("search", "/ i s :"),
        ("commands", "ctrl+p"),
        ("keys", "?"),
        ("problems", "!"),
        ("message", "3 u"),
    ];
    for (name, keys) in all {
        draw(&format!("{name}-wide-dark"), DARK, (140, 36), keys)?;
    }
    for (name, keys) in all
        .into_iter()
        .filter(|(n, _)| ["now", "outline", "gantt", "item", "new-item"].contains(n))
    {
        draw(&format!("{name}-wide-light"), LIGHT, (140, 36), keys)?;
        draw(&format!("{name}-narrow-dark"), DARK, (80, 24), keys)?;
    }
    draw("now-very-narrow-dark", DARK, (48, 24), "2")?;
    draw("item-very-narrow-light", LIGHT, (48, 24), "2 enter")?;
    Ok(())
}

// -- how long it takes ----------------------------------------------------------------------------

fn times(plan: &Path) -> Done {
    let who = env(Some("ana"));
    let took = |what: &str, run: &mut dyn FnMut()| {
        let began = Instant::now();
        run();
        println!("{what:>40} {:8.1} ms", began.elapsed().as_secs_f64() * 1000.0);
    };
    let mut loaded = Loaded::load(plan, &who);
    took("read the plan", &mut || loaded = Loaded::load(plan, &who));
    let mut s = Screen::started(App::new(loaded, DARK, None, None), (160, 50));
    took("first screen", &mut || s.draw());
    took("  and all that arrives after it", &mut || s.settle());
    for key in [
        "1", "2", "3", "4", "5", "6", "7", "8", "3", "space", "down", "end", "up", "pageup", ".", ".", "home", "enter",
        "escape", "/", "i", "escape",
    ] {
        let pressed = Key::parse(key).ok_or("no such key")?;
        took(&format!("{key}: shown"), &mut || {
            s.app.key(pressed);
            s.draw();
        });
        let began = Instant::now();
        s.settle();
        if began.elapsed() > Duration::from_millis(5) {
            println!(
                "{:>40} {:8.1} ms",
                "  the rest arrived",
                began.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
    Ok(())
}
