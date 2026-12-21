//! Which characters may be where: see the top of crates/hark-core/src/format/characters.rs.
#![allow(
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::Repo;

fn one() -> Repo {
    let repo = Repo::new();
    repo.task("T00001");
    repo
}

/// The whole of the plan's one other item, once it's made.
fn made(title: &str) -> Result<String, String> {
    let repo = one();
    let done = repo.run(&["new", title]);
    if done.code != 0 {
        assert_eq!(repo.files().len(), 2, "refused, and made");
        return Err(done.err);
    }
    repo.run(&["check"]).fine();
    let (path, data) = repo
        .files()
        .into_iter()
        .find(|(p, _)| p.to_string_lossy().contains("T00002"))
        .unwrap();
    assert!(path.to_string_lossy().is_ascii(), "{path:?}");
    Ok(String::from_utf8(data).unwrap())
}

#[test]
fn titles_are_words_of_any_script() {
    for title in [
        "café",
        "日本語",
        "Привет, мир",
        "عنوان",
        "می\u{200C}خواهم",
        "किताब",
        "ภาษาไทย",
        "a → b ½ © ✓",
        "naïve “quotes” — dash",
    ] {
        let file = made(title).unwrap_or_else(|why| panic!("{title}: {why}"));
        assert!(file.contains(&format!("# T00002: {title}")), "{file}");
    }
}

#[test]
fn titles_have_no_emoji() {
    for (title, emoji) in [
        ("Ship it 🎉", "🎉"),
        ("⚠️ Careful", "⚠️"),
        ("👩\u{200D}💻 pairs", "👩\u{200D}💻"),
        ("🇫🇷", "🇫🇷"),
    ] {
        let why = made(title).unwrap_err();
        assert!(
            why.contains("emoji") && why.contains(emoji) && why.contains("body"),
            "{why}"
        );
        let repo = one();
        repo.run(&["title", "T00001", title]).refused();
    }
}

/// One that's there already, from an editor or someone else's hand, doesn't stop anything.
#[test]
fn an_emoji_in_a_title_thats_there_is_only_a_warning() {
    let repo = one();
    repo.item("T00002", "title: Ship 🎉\nkind: task\nstatus: todo", "");
    let said = repo.run(&["check"]).fine();
    assert!(
        format!("{}{}", said.out, said.err).contains("'title' has an emoji, 🎉"),
        "{said:?}"
    );
    repo.run(&["status", "in-progress", "T00002"]).fine();
    repo.run(&["title", "T00002", "Ship"]).fine();
}

#[test]
fn nothing_hidden_gets_into_a_line() {
    for c in [
        '\u{200B}',
        '\u{202E}',
        '\u{2066}',
        '\u{FEFF}',
        '\u{E0041}',
        '\u{200D}',
        '\u{9B}',
    ] {
        let code = format!("U+{:04X}", u32::from(c));
        let why = made(&format!("ad{c}min")).unwrap_err();
        assert!(why.contains(&code) && why.contains("after 'ad'"), "{why}");
        let repo = one();
        let why = repo
            .run(&["label", "add", &format!("ad{c}min"), "T00001"])
            .refused()
            .err;
        assert!(why.contains(&code), "{why}");
    }
}

/// It's shown for what it is, wherever it came from; and in JSON, as what it is.
#[test]
fn what_is_hidden_in_a_file_is_shown() {
    let repo = one();
    repo.item(
        "T00002",
        "title: \"Pay\\u202Eevil\"\nkind: task\nstatus: todo",
        "\nSome\u{202E}thing\u{200B} 🎉\n",
    );
    let shown = repo.run(&["show", "T00002"]).fine().out;
    assert!(shown.contains("Pay\u{FFFD}evil"), "{shown}");
    let json = repo.run(&["show", "T00002", "--format", "json"]).fine().out;
    assert!(
        !json.contains('\u{202E}') && json.contains("Pay\\u202Eevil") && json.contains("Some\\u202Ething\\u200B 🎉"),
        "{json}"
    );
    let data: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(data["title"], "Pay\u{202E}evil"); // and it says the same to a program
}

#[test]
fn labels_are_words_of_any_script() {
    for label in ["café", "バグ", "हिन्दी", "ภาษาไทย", "c++", "v1.2", "ui/keys"] {
        let repo = one();
        repo.run(&["label", "add", label, "T00001"]).fine();
        assert!(
            repo.run(&["list", "--where", &format!("label:{label}")])
                .fine()
                .out
                .contains("T00001"),
            "{label}"
        );
        repo.run(&["check"]).fine();
    }
    let repo = one();
    let why = repo.run(&["label", "add", "🎉", "T00001"]).refused().err;
    assert!(why.contains("emoji"), "{why}");
    for lines in ["two\nlines", "a\u{2028}b"] {
        repo.run(&["label", "add", lines, "T00001"]).refused();
    }
}

/// é can be one character or two, by the keyboard or system it was typed on.
#[test]
fn both_ways_to_type_a_letter_are_one() {
    let (one_part, two_parts) = ("café", "cafe\u{301}");
    for (kept, asked) in [(one_part, two_parts), (two_parts, one_part)] {
        let repo = one();
        repo.run(&["new", &format!("The {kept}"), "--label", kept]).fine();
        repo.item(
            "T00003",
            "title: Other\nkind: task\nstatus: todo",
            &format!("\nAt the {kept}.\n"),
        );
        for (search, found) in [
            ("", vec!["T00002", "T00003"]),
            ("label:", vec!["T00002"]),
            ("title:", vec!["T00002"]),
            ("text:", vec!["T00003"]),
        ] {
            let said = repo.run(&["list", "--where", &format!("{search}{asked}")]).fine().out;
            assert!(found.iter().all(|id| said.contains(id)), "{search}{asked}: {said}");
        }
        assert!(repo.run(&["list", "--label", asked]).fine().out.contains("T00002"));
        let again = repo.run(&["label", "add", asked, "T00002"]).fine().out;
        assert!(!again.contains(&format!("{one_part} {one_part}")), "{again}");
        repo.run(&["label", "remove", asked, "T00002"]).fine();
        assert!(!repo.run(&["show", "T00002"]).fine().out.contains("labels"));
    }
}

#[test]
fn people_are_one_line_each() {
    let repo = one();
    for name in ["\"Ana\\nerror: forged\"", "\"A\\u202Ena\""] {
        repo.write(".plan/people.yml", &format!("ana:\n  name: {name}\n"));
        let said = repo.run(&["check"]).refused();
        assert!(format!("{}{}", said.out, said.err).contains("'name'"), "{said:?}");
        assert!(
            !said
                .out
                .lines()
                .chain(said.err.lines())
                .any(|l| l.starts_with("error: forged"))
        );
    }
}

/// An argument that isn't UTF-8 is a mistake to say, not a crash: hark looked for the command typed among
/// all the arguments, with a way of reading them that panics on such a one.
#[test]
fn an_argument_that_isnt_utf8_is_an_error() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let repo = one();
    for args in [&[b"\xff".as_slice()][..], &[b"--dir", b"\xff", b"lsit"]] {
        let did: common::Did = repo
            .hark(&[])
            .args(args.iter().map(|a| OsStr::from_bytes(a)))
            .output()
            .unwrap()
            .into();
        assert_eq!(did.code, 2, "{}", did.err);
        assert!(did.err.contains("see hark"), "{}", did.err);
    }
}
