//! Work on hark that isn't hark: the README's pictures, and how long a big plan takes. `cargo xtask`
//! runs it (see `.cargo/config.toml`); `cargo test` and `cargo build` leave it be.
//!
//! - `cargo xtask media`: the README's pictures and the TUI's tour, in docs/images, from a made-up project, and
//!   the plugin's icon. Needs python3, rsvg-convert, and ffmpeg.
//! - `cargo xtask screens PLAN`: every screen of the TUI over a plan, in target/screens. KEYS instead gives
//!   the keys to press, with a comma between pictures, SIZE the size, and OUT where to.
//! - `cargo xtask commands PLAN [COMMAND,...]`: what commands print, as pictures.
//! - `cargo xtask times PLAN`: how long the TUI takes over a plan, step by step. Build with --release.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "a tool for working on hark, run by hand: a failure is told, and that's all it needs"
)]

#[path = "../../hark/tests/common/screen.rs"]
mod screen;

use std::{
    env::{args, var},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use hark_core::{
    change::workspace::Loaded,
    show::style::{Color, Style},
};
use hark_tui::{App, DARK, Key, LIGHT, Theme, picture};
use ratatui::{buffer::Buffer, layout::Rect};
use screen::{Screen, env};

fn top() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn main() {
    let given: Vec<String> = args().skip(1).collect();
    let plan = || PathBuf::from(given.get(1).expect("the plan's directory")).join(".plan");
    match given.first().map(String::as_str) {
        Some("media") => media(),
        Some("screens") => screens(&plan()),
        Some("commands") => {
            let directory = PathBuf::from(&given[1]);
            let list = given.get(2).map_or("next,show T00006,check", String::as_str);
            commands(
                &hark(false),
                &directory,
                list,
                &out_or(top().join("target/screens")),
                100,
            );
        }
        Some("times") => times(&plan()),
        _ => {
            eprintln!("cargo xtask media | screens PLAN | commands PLAN [COMMAND,...] | times PLAN");
            std::process::exit(2);
        }
    }
}

fn out_or(default: PathBuf) -> PathBuf {
    let out = var("OUT").map_or(default, PathBuf::from);
    fs::create_dir_all(&out).unwrap();
    out
}

/// The program, built if it must be.
fn hark(release: bool) -> PathBuf {
    let mut cargo = Command::new(var("CARGO").unwrap_or("cargo".to_owned()));
    cargo.args(["build", "--package", "hark-tasks"]).current_dir(top());
    if release {
        cargo.arg("--release");
    }
    assert!(cargo.status().unwrap().success(), "hark didn't build");
    top()
        .join("target")
        .join(if release { "release" } else { "debug" })
        .join("hark")
}

fn run(program: &str, args: &[&str]) {
    let done = Command::new(program).args(args).status();
    assert!(
        done.is_ok_and(|s| s.success()),
        "{program} {args:?} failed: is it installed?"
    );
}

// -- the README's pictures ------------------------------------------------------------------------

/// The README's pictures, from Driftwood, a made-up podcast player with a lived-in plan.
fn media() {
    let hark = hark(true);
    let scratch = tempfile_dir();
    let project = scratch.join("driftwood");
    let made = Command::new("python3")
        .arg(top().join("docs/media/demo.py"))
        .arg(&project)
        .env("HARK", &hark)
        .status()
        .unwrap();
    assert!(made.success(), "the made-up project wasn't made");
    let images = out_or(top().join("docs/images"));
    // The plugin's icon, which has to be a PNG.
    let icon = |path: &str| top().join(path).display().to_string();
    run(
        "rsvg-convert",
        &[
            "-w",
            "1024",
            &icon("docs/images/icon.svg"),
            "-o",
            &icon(".claude-plugin/icon.png"),
        ],
    );
    commands(&hark, &project, "next,show T00006,check", &images, 100);
    let who = env(Some("ana"));
    let shot = |name: &str, keys: &str| {
        let mut s = Screen::started(
            App::new(Loaded::load(&project.join(".plan"), &who), DARK, None, None),
            (120, 32),
        );
        s.press(keys);
        fs::write(images.join(format!("tui-{name}.svg")), s.picture(&DARK)).unwrap();
    };
    shot("outline", "3");
    shot("gantt", "6");
    shot("browse", "4");
    shot("item", ": 7 enter");
    tour(&project, &who, &images, &scratch);
    let _ = fs::remove_dir_all(&scratch);
    println!("pictures in {}", images.display());
}

/// A walk through the TUI as a GIF: a few seconds on each screen.
fn tour(project: &Path, who: &std::sync::Arc<hark_core::config::Env>, images: &Path, scratch: &Path) {
    // What's pressed, and how long what it shows stays, in tenths of a second.
    let steps: [(&str, u32); 12] = [
        ("1", 25),
        ("2", 25),
        ("3", 25),
        ("/ o f f l i n e", 20),
        ("enter", 25),
        ("4", 25),
        ("6", 30),
        ("3", 10),
        (": 6 enter", 30),
        ("escape 2", 15),
        (": e enter", 20),
        ("s", 30),
    ];
    let frames = scratch.join("frames");
    fs::create_dir_all(&frames).unwrap();
    let mut s = Screen::started(
        App::new(Loaded::load(&project.join(".plan"), who), DARK, None, None),
        (120, 32),
    );
    let mut list = String::new();
    for (n, (keys, tenths)) in steps.iter().enumerate() {
        s.press(keys);
        let svg = frames.join(format!("{n:02}.svg"));
        let png = frames.join(format!("{n:02}.png"));
        fs::write(&svg, s.picture(&DARK)).unwrap();
        run(
            "rsvg-convert",
            &["-w", "1200", svg.to_str().unwrap(), "-o", png.to_str().unwrap()],
        );
        list += &format!("file '{}'\nduration {}\n", png.display(), f64::from(*tenths) / 10.0);
    }
    // The last frame again, as ffmpeg's concat wants, so that its duration counts.
    list += &format!(
        "file '{}'\n",
        frames.join(format!("{:02}.png", steps.len() - 1)).display()
    );
    let listed = frames.join("list.txt");
    fs::write(&listed, list).unwrap();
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
            listed.to_str().unwrap(),
            "-vf",
            "split[a][b];[a]palettegen=max_colors=64[p];[b][p]paletteuse=dither=none",
            gif.to_str().unwrap(),
        ],
    );
}

fn tempfile_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hark-media-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

// -- pictures of what commands print --------------------------------------------------------------

/// What each command prints in `directory`, as a terminal with the TUI's dark colours shows it, in
/// `out` as `cli-NAME.svg`: the commands are a list with a comma between them.
fn commands(hark: &Path, directory: &Path, list: &str, out: &Path, wide: u16) {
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
            .output()
            .unwrap();
        let said = String::from_utf8(done.stdout).unwrap().replace(['\u{8}', '\r'], "");
        let said = said.strip_prefix("^D").unwrap_or(&said).to_owned();
        let mut lines = vec![vec![(
            Style {
                dim: true,
                ..Style::default()
            },
            format!("$ hark {command}"),
        )]];
        lines.extend(said.trim_end().lines().map(painted));
        let mut buffer = Buffer::empty(Rect::new(0, 0, wide + 2, u16::try_from(lines.len() + 2).unwrap()));
        buffer.set_style(buffer.area, DARK.plain());
        for (row, line) in lines.iter().enumerate() {
            let mut column = 1;
            for (style, text) in line {
                column = buffer
                    .set_stringn(
                        column,
                        u16::try_from(row + 1).unwrap(),
                        text,
                        usize::MAX,
                        DARK.drawn(*style),
                    )
                    .0;
            }
        }
        let name = command.split_whitespace().next().unwrap();
        println!("== {name}\n{said}");
        fs::write(out.join(format!("cli-{name}.svg")), picture(&buffer, &DARK)).unwrap();
    }
}

/// A line that the command line printed, in pieces as it styled them.
fn painted(line: &str) -> Vec<(Style, String)> {
    let mut out = Vec::new();
    let mut style = Style::default();
    let mut rest = line;
    while let Some(at) = rest.find("\x1b[") {
        out.push((style, rest[..at].to_owned()));
        let after = &rest[at + 2..];
        let end = after.find('m').unwrap();
        style = Style::default();
        for code in after[..end].split(';') {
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
        rest = &after[end + 1..];
    }
    out.push((style, rest.to_owned()));
    out
}

// -- the TUI's screens ----------------------------------------------------------------------------

fn screens(plan: &Path) {
    let who = env(Some(&var("WHO").unwrap_or("ana".to_owned())));
    let out = out_or(top().join("target/screens"));
    let draw = |name: &str, theme: Theme, size, keys: &str| {
        let app = App::new(Loaded::load(plan, &who), theme, None, None);
        let mut s = Screen::started(app, size);
        s.press(keys.trim());
        println!("== {name}: {keys}\n{}", s.text());
        fs::write(out.join(format!("{name}.svg")), s.picture(&theme)).unwrap();
    };
    if let Ok(keys) = var("KEYS") {
        let size = var("SIZE").unwrap_or("140x36".to_owned());
        let (wide, high) = size.split_once('x').unwrap();
        let theme = if var("LIGHT").is_ok() { LIGHT } else { DARK };
        for (n, keys) in keys.split(',').enumerate() {
            draw(
                &format!("look{n}"),
                theme,
                (wide.parse().unwrap(), high.parse().unwrap()),
                keys,
            );
        }
        return;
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
        draw(&format!("{name}-wide-dark"), DARK, (140, 36), keys);
    }
    for (name, keys) in all
        .into_iter()
        .filter(|(n, _)| ["now", "outline", "gantt", "item", "new-item"].contains(n))
    {
        draw(&format!("{name}-wide-light"), LIGHT, (140, 36), keys);
        draw(&format!("{name}-narrow-dark"), DARK, (80, 24), keys);
    }
    draw("now-very-narrow-dark", DARK, (48, 24), "2");
    draw("item-very-narrow-light", LIGHT, (48, 24), "2 enter");
}

// -- how long it takes ----------------------------------------------------------------------------

fn times(plan: &Path) {
    let who = env(Some("ana"));
    let took = |what: &str, run: &mut dyn FnMut()| {
        let began = Instant::now();
        run();
        println!("{what:>40} {:8.1} ms", began.elapsed().as_secs_f64() * 1000.0);
    };
    let mut plan_read = None;
    took("read the plan", &mut || plan_read = Some(Loaded::load(plan, &who)));
    let mut s = Screen::started(App::new(plan_read.unwrap(), DARK, None, None), (160, 50));
    took("first screen", &mut || s.draw());
    took("  and all that arrives after it", &mut || s.settle());
    for key in [
        "1", "2", "3", "4", "5", "6", "7", "8", "3", "space", "down", "end", "up", "pageup", ".", ".", "home", "enter",
        "escape", "/", "i", "escape",
    ] {
        took(&format!("{key}: shown"), &mut || {
            s.app.key(Key::parse(key).expect("a key"));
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
}
