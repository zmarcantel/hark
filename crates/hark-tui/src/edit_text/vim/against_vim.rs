//! Vim's keys here against vim itself: commands put together by chance, done by both, and what's left compared.
//!
//! The seed is new each time. A failure says the shortest commands that show it, and how to run it again; once
//! it's put right, those commands belong in the tables in `tests.rs`.

#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::{
    env, fs,
    hash::{BuildHasher, RandomState},
    panic::{AssertUnwindSafe, catch_unwind},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use proptest::{
    collection::vec,
    prelude::*,
    sample::select,
    strategy::ValueTree,
    test_runner::{RngSeed, TestCaseError, TestError, TestRunner},
};

use super::{CANT_AGAIN, Copied, Mode, Said, Typed, rest};
use crate::keys::{Code, Key, Modifiers};
use hark_core::text::width;

/// Keys that aren't characters, each with what a script of vim's calls it. A search's start is one of them: the
/// text after it is plain here, and vim has to be told so.
const KEYS: [(char, &str, Option<Key>); 13] = [
    (ESCAPE, "\\<Esc>", Some(Key::ESCAPE)),
    (CTRL_R, "\\<C-R>", Some(Key(Modifiers::CTRL, Code::Char('r')))),
    (BACKSPACE, "\\<BS>", Some(Key::BACKSPACE)),
    (ENTER, "\\<CR>", Some(Key::ENTER)),
    (PLAINLY, "\\\\V", None),
    ('\u{e001}', "\\<Left>", Some(Key::LEFT)),
    ('\u{e002}', "\\<Right>", Some(Key::RIGHT)),
    ('\u{e003}', "\\<Up>", Some(Key::UP)),
    ('\u{e004}', "\\<Down>", Some(Key::DOWN)),
    ('\u{e005}', "\\<Home>", Some(Key::HOME)),
    ('\u{e006}', "\\<End>", Some(Key::END)),
    ('\u{e007}', "\\<Del>", Some(Key::DELETE)),
    ('\u{17}', "\\<C-W>", Some(Key(Modifiers::CTRL, Code::Char('w')))),
];
const ESCAPE: char = '\u{1b}';
const CTRL_R: char = '\u{12}';
const BACKSPACE: char = '\u{8}';
const ENTER: char = '\r';
const PLAINLY: char = '\u{e000}';

/// How long vim has for one run: far longer than it takes, so that it's only ever stuck.
const LONGEST: Duration = Duration::from_secs(300);

/// Text, and the commands done to it. Each is whole, but for visual mode, which goes on from one to the next:
/// vim gives up on the rest of what it's told at once when a part of it can't be done.
#[derive(Debug, Clone)]
struct Case {
    text: String,
    commands: Vec<String>,
}

/// What a text comes to: the cursor is a line, and a byte in it; and what was copied last.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    text: String,
    line: usize,
    byte: usize,
    copied: String,
    lines: bool,
}

fn text() -> impl Strategy<Value = String> {
    let piece = select(vec![
        "a", "one", "é", "ünï", "_x9", ".", "--", "(", ")", "{", "}", "[", "]", "\"", "'", " ", "  ", "日本", "カナ",
        "かな", "한글", "😀", "—", "\u{3000}",
    ]);
    let common = select(vec!["a", "one", "x", ".", "(", ")", "\"", " ", "  "]);
    let blank = select(vec!["", "", " "]).prop_map(str::to_owned);
    let line = prop_oneof![
        3 => vec(prop_oneof![2 => common, 1 => piece], 0..8).prop_map(|p| p.concat()),
        1 => blank,
    ];
    vec(line, 1..8).prop_map(|l| l.join("\n"))
}

fn commands() -> impl Strategy<Value = Vec<String>> {
    let any = |all: &str| select(all.split(' ').map(str::to_owned).collect::<Vec<_>>());
    let count = || prop_oneof![4 => Just(""), 1 => select(vec!["2", "3", "12"])];
    let counted = |c: BoxedStrategy<String>| (count(), c).prop_map(|(n, c)| format!("{n}{c}"));
    let typed = || {
        let special = select(
            KEYS[5..]
                .iter()
                .map(|k| k.0)
                .chain([BACKSPACE, ENTER])
                .collect::<Vec<_>>(),
        );
        let bit = prop_oneof![
            3 => select(vec!["X", "a-b", "new words", " "]).prop_map(str::to_owned),
            1 => special.prop_map(String::from),
        ];
        prop_oneof![
            2 => select(vec!["X", "a-b", "new words", ""]).prop_map(str::to_owned),
            1 => vec(bit, 1..5).prop_map(|b| b.concat()),
        ]
        .prop_map(|t| format!("{t}{ESCAPE}"))
    };
    let one = |s: BoxedStrategy<String>| s.prop_map(|c| vec![c]);
    let sought = || select(vec!["a", "o", "one", "x", "(", " ", ".", "é", "none"]);

    let motion = || {
        prop_oneof![
            16 => counted(any("h j k l w b e W B E $ G { } gg gj gk + -").boxed()),
            2 => any("0 ^"),
            4 => (count(), any("f F t T"), select(vec!["a", "o", "x", "(", " ", ".", "z"]))
                .prop_map(|(n, how, c)| format!("{n}{how}{c}")),
            3 => counted(any("; , n N * #").boxed()),
            2 => (count(), any("/ ?"), sought())
                .prop_map(|(n, how, text)| format!("{n}{how}{PLAINLY}{text}{ENTER}")),
            // Vim passes over a space that what it's told to do starts with.
            1 => select(vec!["1 ", "3 ", "\u{8}", "3\u{8}"]).prop_map(str::to_owned),
        ]
        .boxed()
    };
    let object = || {
        (
            prop_oneof![3 => Just(""), 1 => Just("2")],
            any("i a"),
            any("w W p ( ) b { } B [ ] \" '"),
        )
            .prop_map(|(n, how, what)| format!("{n}{how}{what}"))
            .boxed()
    };
    let reach = || prop_oneof![3 => motion(), 2 => object()].boxed();
    let cut = prop_oneof![
        4 => (count(), any("d y > <"), reach()).prop_map(|(n, op, to)| format!("{n}{op}{to}")),
        2 => (count(), reach(), typed()).prop_map(|(n, to, new)| format!("{n}c{to}{new}")),
        3 => counted(any("dd yy Y x X D rz J p P >> <<").boxed()),
        1 => (count(), any("cc S C s"), typed()).prop_map(|(n, op, new)| format!("{n}{op}{new}")),
    ];
    let insert = (count(), any("i a I A o O"), typed()).prop_map(|(n, how, new)| format!("{n}{how}{new}"));
    // Where the cursor goes is left out: back to where it was, here, and in vim to what changed.
    let back = counted(prop_oneof![1 => Just("u".to_owned()), 1 => Just(CTRL_R.to_string())].boxed())
        .prop_map(|c| vec![c, "gg".to_owned()]);
    let within = prop_oneof![5 => motion(), 2 => object(), 1 => Just("o".to_owned())];
    let end = prop_oneof![
        1 => Just(ESCAPE.to_string()),
        5 => any("d x y D X Y rz J > < 2> p P"),
        2 => (any("c s C S"), typed()).prop_map(|(op, new)| op + &new),
    ];
    let visual = (any("v V vV Vv"), vec(within, 0..4), end)
        .prop_map(|(start, within, end)| [vec![start], within, vec![end]].concat());
    let lines = select(vec!["", "%", "1,2", ".,$", "2", "$", ".,+1", "9"]);
    let line = prop_oneof![
        // Without a screen, vim goes nowhere for a line past the last, where with one it goes to the last.
        1 => select(vec!["1", "$", "$-1"]).prop_map(|n| format!(":{n}{ENTER}")),
        2 => (lines, sought(), select(vec!["", "b", "a b"]), select(vec!["", "/", "/g"]))
            .prop_map(|(lines, old, new, end)| format!(":{lines}s/{PLAINLY}{old}/{new}{end}{ENTER}")),
    ];

    let command = prop_oneof![
        6 => one(motion()),
        8 => one(cut.boxed()),
        3 => one(insert.boxed()),
        3 => one(counted(Just(".".to_owned()).boxed()).boxed()),
        1 => one(line.boxed()),
        2 => back,
        3 => visual,
    ];
    vec(command, 1..7).prop_map(|c| c.concat())
}

fn case() -> impl Strategy<Value = Case> {
    (text(), commands()).prop_map(|(text, commands)| Case { text, commands })
}

/// What it comes to here; and all the way, the cursor is somewhere it can be.
/// None where a script of vim's can't tell; or if `.` had nowhere to do what it does again: vim goes on to take what was typed for commands.
fn here(case: &Case) -> Option<Outcome> {
    let mut t = Typed::lines(&case.text).with_vim().with_copied(Copied {
        text: "Q".to_owned(),
        lines: false,
    });
    // An arrow in insert mode starts another change to take back, but not in what a script does.
    let arrows = |c: &String| c.contains(|c| ('\u{e001}'..='\u{e006}').contains(&c));
    if let Some(n) = case.commands.iter().position(arrows)
        && case.commands[n..].iter().any(|c| c.ends_with(['u', CTRL_R]))
    {
        return None;
    }
    // Nor does up or down keep the right column there when what's typed has a count.
    if case
        .commands
        .iter()
        .any(|c| c.starts_with(|c: char| c.is_ascii_digit()) && c.contains(['\u{e003}', '\u{e004}']))
    {
        return None;
    }
    // Each key, with how many come after it in its command.
    // Each key, with how many come after it in its command, and whether that ends with something typed in.
    let keys = case.commands.iter().flat_map(|c| {
        let many = c.chars().count();
        let types = many > 1 && c.ends_with(ESCAPE);
        c.chars().enumerate().map(move |(n, key)| (many - 1 - n, types, key))
    });
    let mut begun = false;
    let undoes = case.commands.iter().any(|c| c.ends_with(['u', CTRL_R]));
    for (left, types, c) in keys.chain([(0, false, ESCAPE)]) {
        let key = match KEYS.iter().find(|k| k.0 == c) {
            Some((_, _, None)) => continue,
            Some((_, _, Some(key))) => *key,
            None if c == ' ' => Key::SPACE,
            None => Key(Modifiers::NONE, Code::Char(c)),
        };
        // Out of insert mode, it's for vim's windows.
        if key == Key(Modifiers::CTRL, Code::Char('w')) && t.mode() != Some(Mode::Insert) {
            return None;
        }
        // `.` for what `$` chose goes to the start of the line there, for want of room in a number.
        let last = t.vim.as_ref().and_then(|v| v.last.as_ref());
        if c == '.'
            && t.mode() == Some(Mode::Normal)
            && last.is_some_and(|l| l.chosen.is_some_and(|c| c.columns == usize::MAX))
        {
            return None;
        }
        // What's typed after a change with nowhere to be done is commands, and one step to take back there.
        if undoes && types && begun && t.mode() == Some(Mode::Normal) && t.half().is_empty() {
            return None;
        }
        // With some chosen already, vim's quotes go by which of the two ends is on one; here they're as from none.
        let in_quotes = t.half().ends_with(['i', 'a']) && matches!(c, '"' | '\'');
        if in_quotes && t.mark.is_some_and(|m| m != t.at) {
            return None;
        }
        t.key(key);
        begun = left > 0;
        assert_eq!(t.at, t.near(t.at), "the cursor is nowhere");
        // Vim goes on with the rest of a command that found nothing.
        if left > 0 && t.said().is_some() {
            return None;
        }
        // Vim has 80 columns, and breaks a line that's longer.
        if t.lines.iter().any(|l| width(l) >= 80) {
            return None;
        }
        if t.said() == Some(&Said::Told(CANT_AGAIN.to_owned())) {
            return None;
        }
    }
    assert_eq!(t.at, rest(&t, t.at), "the cursor is past the end");
    Some(Outcome {
        text: t.text(),
        line: t.at.line,
        byte: t.at.byte,
        copied: t.copied.text.clone(),
        lines: t.copied.lines,
    })
}

/// Does each case in vim, and writes what it comes to: whether it's to be compared, the cursor, whether what was
/// copied is whole lines, and then the lines, and those copied.
///
/// Three things are meant to differ. A cut of nothing is a step to undo in vim, and isn't here. Vim tells an empty
/// text from one whose characters have all been cut, which shows in what the clipboard has after. And undoing takes
/// the cursor to what changed there, and here to where it was.
///
/// With no screen to draw, vim can keep to a column that the cursor has left, as after `gj` and then `o`. `wincol` has it
/// look, as drawing does.
const SCRIPT: &str = r#"
set encoding=utf-8 nomore noautoindent nojoinspaces undolevels=1000 startofline
set backspace=indent,eol,nostop shiftwidth=4 expandtab paragraphs= sections= nogdefault report=9999
let out = []
function Try(text, commands)
  enew!
  call setreg('"', 'Q')
  let @/ = ''
  call setcharsearch({'char': ''})
  if a:text != ''
    let [levels, &undolevels] = [&undolevels, -1]
    call setline(1, split(a:text, "\n", 1))
    let &undolevels = levels
  endif
  call cursor(1, 1)
  let [same, had_text, cut_nothing] = [1, 0, 0]
  for command in a:commands
    if getline(1, '$') !=# ['']
      let had_text = 1
    elseif had_text || undotree().seq_last > 0
      let same = 0
    endif
    let &undolevels = &undolevels
    let [before, step] = [getline(1, '$'), undotree().seq_last]
    silent! execute 'normal! ' . command
    call wincol()
    if undotree().seq_last > step && getline(1, '$') ==# before
      let cut_nothing = 1
    endif
    if cut_nothing && command =~ "[u\x12]$"
      let same = 0
    endif
  endfor
  silent! execute "normal! \e"
  let copied = getreg('"', 1, 1)
  let head = [same, line('.') - 1, col('.') - 1, getregtype('"') ==# 'V', line('$'), len(copied)]
  call extend(g:out, [join(head)] + getline(1, '$') + copied)
endfunction
"#;

/// What they come to in vim, all in one run of it. None for those that are meant to differ.
fn in_vim(cases: &[Case]) -> Vec<Option<Outcome>> {
    let quoted = |text: &str| {
        let mut out = String::from("\"");
        for c in text.chars() {
            match KEYS.iter().find(|k| k.0 == c) {
                Some((_, name, _)) => out += name,
                None if c == '\n' => out += "\\n",
                None if c == '"' => out += "\\\"",
                None => out.push(c),
            }
        }
        out + "\""
    };
    let mut script = SCRIPT.to_owned();
    for case in cases {
        let commands: Vec<_> = case.commands.iter().map(|c| quoted(c)).collect();
        script += &format!("call Try({}, [{}])\n", quoted(&case.text), commands.join(", "));
    }
    script += "call writefile(out, 'out')\nqall!\n";

    let place = tempfile::tempdir().unwrap();
    fs::write(place.path().join("script"), script).unwrap();
    let mut vim = Command::new("vim")
        .args(["-N", "-u", "NONE", "-i", "NONE", "-n", "-es", "-S", "script"])
        .current_dir(place.path())
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let begun = Instant::now();
    while vim.try_wait().unwrap().is_none() {
        if begun.elapsed() > LONGEST {
            vim.kill().unwrap();
            panic!("vim never ended");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = fs::read_to_string(place.path().join("out")).expect("vim didn't get to the end");
    let mut lines = out.lines();
    let mut found = Vec::new();
    while let Some(head) = lines.next() {
        let numbers: Vec<usize> = head.split(' ').map(|n| n.parse().unwrap()).collect();
        let [same, line, byte, whole, many, copied] = numbers[..] else {
            panic!("vim said {head:?}");
        };
        let mut take = |many| lines.by_ref().take(many).collect::<Vec<_>>().join("\n");
        let outcome = Outcome {
            text: take(many),
            line,
            byte,
            copied: take(copied),
            lines: whole == 1,
        };
        found.push((same == 1).then_some(outcome));
    }
    assert_eq!(found.len(), cases.len());
    found
}

fn compared(case: &Case, vims: Option<Outcome>) -> Result<(), TestCaseError> {
    let here = catch_unwind(AssertUnwindSafe(|| here(case))).map_err(|why| {
        let why = why.downcast_ref::<String>().cloned().unwrap_or_default();
        TestCaseError::fail(format!("\n  it panicked here: {why}"))
    })?;
    match (vims, here) {
        (Some(vims), Some(here)) if vims != here => {
            Err(TestCaseError::fail(format!("\n  vim:  {vims:?}\n  here: {here:?}")))
        }
        _ => Ok(()),
    }
}

#[test]
fn it_does_what_vim_does() {
    if Command::new("vim").arg("--version").output().is_err() {
        assert!(env::var_os("CI").is_none(), "vim isn't installed");
        return eprintln!("not compared with vim, which isn't installed");
    }
    let number = |name: &str| {
        env::var(name).ok().map(|n| {
            n.parse::<u64>()
                .unwrap_or_else(|_| panic!("{name} isn't a number: {n}"))
        })
    };
    let many = number("PROPTEST_CASES").map_or(20_000, |n| u32::try_from(n).unwrap());
    let seed = number("PROPTEST_RNG_SEED").unwrap_or_else(|| RandomState::new().hash_one(0));
    let mut runner = TestRunner::new(ProptestConfig {
        failure_persistence: None,
        max_shrink_iters: 400,
        cases: many,
        rng_seed: RngSeed::Fixed(seed),
        ..ProptestConfig::default()
    });

    // Vim takes longer to start than to do a thousand of these, so it does them all at once; and only those that
    // differ again, one by one, to be made shorter.
    let trees: Vec<_> = (0..many).map(|_| case().new_tree(&mut runner).unwrap()).collect();
    let cases: Vec<_> = trees.iter().map(ValueTree::current).collect();
    let vims = in_vim(&cases);
    let left_out = |(case, vims): (&Case, &Option<Outcome>)| {
        vims.is_none() || catch_unwind(AssertUnwindSafe(|| here(case))).is_ok_and(|h| h.is_none())
    };
    let passed_over = cases.iter().zip(&vims).filter(|c| left_out(*c)).count();
    let wrong: Vec<_> = trees
        .into_iter()
        .zip(cases.iter().zip(vims))
        .filter_map(|(tree, (case, vims))| compared(case, vims).is_err().then_some(tree))
        .collect();
    let differ = wrong.len();
    let mut said = String::new();
    for tree in wrong.into_iter().take(5) {
        let again = |case: Case| compared(&case, in_vim(std::slice::from_ref(&case)).remove(0));
        if let Err(TestError::Fail(why, case)) = runner.run_one(tree, again) {
            said += &format!("\n{:?} after {:?}:{}\n", case.text, case.commands, why.message());
        }
    }
    let again = format!("Run it again: PROPTEST_RNG_SEED={seed} PROPTEST_CASES={many} just vim");
    assert!(
        differ == 0,
        "{differ} of {many} differ from vim. The first few, at their shortest:\n{said}\n{again}\n"
    );
    // Few enough that what's compared is nearly all of it.
    assert!(
        many < 1_000 || passed_over * 4 < cases.len(),
        "{passed_over} of {many} weren't compared. {again}"
    );
}
