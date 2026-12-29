//! Keys typed one by one, and what they come to. Those that comparing with vim has found are here too.

#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::disallowed_methods
)]
use super::*;

fn typed(text: &str, keys: &str) -> Typed {
    let mut t = Typed::lines(text).with_vim();
    t.columns = 80;
    for key in keys.split(' ').filter(|k| !k.is_empty()) {
        let key = Key::parse(key).unwrap_or_else(|| panic!("no key {key}"));
        t.key(key);
    }
    t
}

fn said_after(text: &str, keys: &str) -> Option<Said> {
    typed(text, keys).said().cloned()
}

fn told(what: &str) -> Option<Said> {
    Some(Said::Told(what.to_owned()))
}

fn refused(what: &str) -> Option<Said> {
    Some(Said::Refused(what.to_owned()))
}

/// Keys typed into text in normal mode, one by one, and where the cursor is after them: `|` marks it in
/// what's expected.
fn after_keys(text: &str, keys: &str) -> (String, Mode) {
    let t = typed(text, keys);
    let mut lines = t.lines.clone();
    if let Some(line) = lines.get_mut(t.at.line) {
        line.insert(t.at.byte, '|');
    }
    (lines.join("\n"), t.mode().unwrap_or_default())
}

#[track_caller]
fn check(cases: &[(&str, &str, &str)]) {
    for (text, keys, want) in cases {
        assert_eq!(after_keys(text, keys).0, *want, "{text:?} after {keys}");
    }
}

#[test]
fn motions() {
    check(&[
        ("one two three", "w", "one |two three"),
        ("one two three", "w w", "one two |three"),
        ("one two three", "2 w", "one two |three"),
        ("one two three", "$ b", "one two |three"),
        ("one two three", "e", "on|e two three"),
        ("one two three", "e e", "one tw|o three"),
        ("one.two three", "w", "one|.two three"),
        ("one.two three", "W", "one.two |three"),
        ("one.two three", "E", "one.tw|o three"),
        ("one\n\ntwo", "w", "one\n|\ntwo"),
        ("one\n\ntwo", "w w", "one\n\n|two"),
        ("one\ntwo", "$ w", "one\n|two"),
        ("one\ntwo", "j b", "|one\ntwo"),
        ("  one", "$ 0", "|  one"),
        ("  one", "$ ^", "  |one"),
        ("one", "$", "on|e"),
        ("one", "l l l l", "on|e"),
        ("one", "$ h h h", "|one"),
        ("long line\nab\nlong line", "$ j", "long line\na|b\nlong line"),
        ("long line\nab\nlong line", "$ j j", "long line\nab\nlong lin|e"),
        ("a\nb\nc\nd", "G", "a\nb\nc\n|d"),
        // `o` is at the other end, and goes on from the column there.
        ("long\nab\nlong", "$ g j v j o j", "long\nab\nl|ong"),
        ("a\nb\nc\nd", "G g g", "|a\nb\nc\nd"),
        ("a\nb\nc\nd", "3 G", "a\nb\n|c\nd"),
        ("a\nb\n\nc\nd", "}", "a\nb\n|\nc\nd"),
        ("a\nb\n\nc\nd", "} }", "a\nb\n\nc\n|d"),
        ("a\nb\n\nc", "G {", "a\nb\n|\nc"),
        ("a\nb\nc", "1 0 j", "a\nb\n|c"),
    ]);
}

#[test]
fn operators_with_motions() {
    check(&[
        ("one two three", "d w", "|two three"),
        ("one two three", "2 d w", "|three"),
        ("one two three", "d 2 w", "|three"),
        ("one two three", "w d e", "one | three"),
        ("one two three", "w d b", "|two three"),
        ("one two three", "w d $", "one| "),
        ("one two three", "w D", "one| "),
        ("one two\nthree", "w d w", "one| \nthree"),
        ("one two three", "c w X escape", "|X two three"),
        ("one two three", "w C X escape", "one |X"),
        ("one two three", "w c i w X escape", "one |X three"),
        ("one two three", "w d a w", "one |three"),
        ("one two three", "w d i w", "one | three"),
        ("one two", "x", "|ne two"),
        ("one two", "3 x", "| two"),
        ("one", "$ X", "o|e"),
        ("one", "s X escape", "|Xne"),
        ("one", "$ x x x x", "|"),
        ("a\nb\nc", "d j", "|c"),
        ("a\nb\nc", "j d k", "|c"),
        ("a\nb\nc", "j d G", "|a"),
        ("a\nb\nc", "d g g", "|b\nc"),
        ("a\nb\nc", "G d g g", "|"),
    ]);
}

#[test]
fn whole_lines() {
    check(&[
        ("a\nb\nc", "d d", "|b\nc"),
        ("a\nb\nc", "2 d d", "|c"),
        ("a\nb\nc", "G d d", "a\n|b"),
        ("a", "d d", "|"),
        ("  a\nb", "j d d", "  |a"),
        ("a\nb", "c c X escape", "|X\nb"),
        ("a\nb", "S X escape", "|X\nb"),
        ("a\nb", "y y p", "a\n|a\nb"),
        ("a\nb", "y y P", "|a\na\nb"),
        ("a\nb", "Y j p", "a\nb\n|a"),
        ("a\nb", "d d p", "b\n|a"),
        ("a\nb\nc", "y j G p", "a\nb\nc\n|a\nb"),
        ("one\ntwo", "l y y", "o|ne\ntwo"),
        ("one\ntwo", "$ V j y", "|one\ntwo"),
        ("a\nb", "y y 2 p", "a\n|a\na\nb"),
        ("one\ntwo", "J", "one| two"),
        ("one\n  two\nthree", "3 J", "one two| three"),
    ]);
}

#[test]
fn pasting_characters() {
    check(&[
        ("one two", "d w p", "tone| wo"),
        ("one two", "d w P", "one| two"),
        ("one two", "y w $ p", "one twoone| "),
        ("ab", "x p", "b|a"),
        ("ab", "r X", "|Xb"),
    ]);
}

#[test]
fn inserting() {
    check(&[
        ("one", "i X escape", "|Xone"),
        ("one", "a X escape", "o|Xne"),
        ("one", "A X escape", "one|X"),
        ("  one", "$ I X escape", "  |Xone"),
        ("one\ntwo", "o X escape", "one\n|X\ntwo"),
        ("one\ntwo", "O X escape", "|X\none\ntwo"),
        ("one two", "A space t h r e e ctrl+w escape", "one two| "),
        ("one", "A enter t w o escape", "one\ntw|o"),
    ]);
    // Out of insert mode, a letter is never typed in.
    check(&[("one", "q z Q", "|one")]);
    assert_eq!(after_keys("one", "i").1, Mode::Insert);
    assert_eq!(after_keys("one", "i escape").1, Mode::Normal);
}

#[test]
fn visual() {
    check(&[
        ("one two three", "v e d", "| two three"),
        ("one two three", "w v e y $ p", "one two threetw|o"),
        ("one two three", "v w c X escape", "|Xwo three"),
        ("one two three", "$ v b d", "one two| "),
        ("one two three", "w v o e d", "one | three"),
        ("a\nb\nc", "V j d", "|c"),
        ("a\nb\nc", "j V d", "a\n|c"),
        ("a\nb\nc", "V y G p", "a\nb\nc\n|a"),
        ("abc\ndef", "l v j d", "a|f"),
        ("abc\ndef", "l v j D", "|"),
        ("abc", "v escape x", "|bc"),
        ("abc", "v v x", "|bc"),
        ("one two three", "w l v i w d", "one | three"),
        ("one two three", "w l v a w d", "one |three"),
        ("ab\ncd", "l v j r X", "a|X\nXX"),
        ("ab\ncd\ne", "V j r X", "|XX\nXX\ne"),
    ]);
    assert_eq!(after_keys("a", "v").1, Mode::Visual);
    assert_eq!(after_keys("a", "v V").1, Mode::VisualLine);
    assert_eq!(after_keys("a", "V escape").1, Mode::Normal);
}

#[test]
fn a_count_too_big_is_only_a_big_one() {
    check(&[
        ("a b\nc", "9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 w", "a b\n|c"),
        ("a\nb", "9 9 9 9 9 9 9 9 d 9 9 9 9 9 9 9 9 9 9 9 9 9 9 d", "|"),
    ]);
    let (text, _) = after_keys("ab", "y l 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 p");
    assert_eq!(text.len(), "ab|".len() + MOST);
}

#[test]
fn what_does_nothing_keeps_what_was_copied() {
    check(&[
        ("one\n", "y w j x p", "one\non|e"),
        ("one", "y w d h p", "oon|ene"),
        ("one two", "w y y d i z", "one |two"),
    ]);
}

#[test]
fn undo_and_redo() {
    check(&[
        ("one two", "d w u", "|one two"),
        ("one two", "d w x u", "|two"),
        ("one two", "d w x u u", "|one two"),
        ("one two", "d w u ctrl+r", "|two"),
        ("one two", "c w X Y escape u", "|one two"),
        ("a\nb", "d d u", "|a\nb"),
    ]);
}

/// What's pasted from outside goes in where the cursor is, whatever the mode, and leaves it on a character.
#[test]
fn pasting_from_outside() {
    for (keys, after, mode) in [
        ("$", "abxyz|c", Mode::Normal),
        ("v l", "axyz|bc", Mode::Normal),
        ("i", "xyz|abc", Mode::Insert),
    ] {
        let mut t = Typed::lines("abc").with_vim();
        for key in keys.split(' ') {
            t.key(Key::parse(key).unwrap_or(Key::ESCAPE));
        }
        t.insert("xyz");
        let mut text = t.text();
        text.insert(t.at.byte, '|');
        assert_eq!(
            (text.as_str(), t.mode(), t.mark),
            (after, Some(mode), None),
            "after {keys}"
        );
    }
}

// What comparing with vim has found (see `against_vim`), with what vim does.

#[test]
fn a_motion_with_nowhere_to_go_drops_its_operator() {
    check(&[
        ("a\nb", "d k", "|a\nb"),
        ("a\nb", "G d j", "a\n|b"),
        ("a\nb", "G 2 d d", "a\n|b"),
        ("one two", "d {", "|one two"),
        ("one two", "c 3 b X escape", "|one two"),
        ("a b", "2 D", "|a b"),
    ]);
}

#[test]
fn counts_go_over_lines() {
    check(&[
        ("one\ntwo\nx", "2 $", "one\ntw|o\nx"),
        ("one two\nthree\nx", "w 2 D", "one| \nx"),
        ("one two\nthree", "2 C X escape", "|X"),
        ("one two three four", "2 d a w", "|three four"),
        ("one two three", "2 c i w X escape", "|Xtwo three"),
        ("one\ntwo\nx", "5 d d", "|"),
        ("one", "2 r x", "x|xe"),
        ("abc", "2 r x", "x|xc"),
    ]);
}

#[test]
fn words_and_paragraphs_at_the_edges() {
    check(&[
        ("\n\n", "e", "\n\n|"),
        ("\n\n", "}", "\n\n|"),
        ("a\n\n\nb\n\nc", "2 }", "a\n\n\nb\n|\nc"),
        ("ab \n  cd", "d w", "|\n  cd"),
        ("ab \n  cd", "2 d a w", "|"),
        ("a b", "w d a w", "|a"),
        ("  a", "d a w", "|"),
        ("a\n  b", "w d b", "|b"),
        ("a\n\nb", "d }", "|\nb"),
        ("  a\n\nb", "w d }", "|\nb"),
        ("one two\n\nx", "w d }", "one| \n\nx"),
    ]);
}

#[test]
fn over_the_ends_of_lines() {
    check(&[
        ("a\nb", "space", "a\n|b"),
        ("a\nb", "j backspace", "|a\nb"),
        ("\nab", "d space", "|ab"),
        ("ab\ncd", "l 2 d space", "|a\ncd"),
        ("ab\ncd", "j d backspace", "ab|cd"),
        ("a\ncd", "j d 3 backspace p", "cd\n|a"),
        ("\ncd", "j d backspace", "|cd"),
    ]);
}

#[test]
fn what_visual_mode_takes() {
    check(&[
        ("ab\ncd", "v $ d", "|cd"),
        ("ab\ncd", "v l l d", "|cd"),
        ("a\n\nb", "j v d", "a\n|b"),
        ("one two", "$ v a w d", "on|e"),
        ("one two three", "$ v h a w d", "one tw|o"),
        ("one\ntwo", "l V y", "|one\ntwo"),
        ("one\ntwo", "j l V k y", "o|ne\ntwo"),
        ("one two", "v 3 a w d", "|"),
    ]);
}

#[test]
fn where_the_cursor_is_left() {
    check(&[
        ("one\ntwo\nthree", "$ space k $ j", "one\ntw|o\nthree"),
        ("abc\nabc", "v $ escape j", "abc\nab|c"),
        ("abc\nx\nabc", "$ d d", "|x\nabc"),
        ("one\ntwo", "y j", "|one\ntwo"),
        ("one\ntwo", "j y k", "|one\ntwo"),
        ("ab\ncd\nef", "l v j y p", "ab|b\ncd\ncd\nef"),
        ("a \nb", "J", "a |b"),
        ("a\n\nb", "3 J", "a| b"),
        ("a\n)b", "J", "a|)b"),
        ("ab", "$ 3 J", "|ab"),
        // That forgets the column it was in, and what does nothing keeps it.
        ("one", "$ 3 J g j", "|one"),
        ("one", "$ 2 J g j", "on|e"),
        ("one", "$ J g j", "on|e"),
    ]);
}

#[test]
fn what_is_copied_when_theres_nothing() {
    check(&[
        ("one\n", "y w j x P", "one\non|e"),
        ("one\n", "y w j D P", "one\non|e"),
        ("one\n", "y w j C X escape P", "one\n|X"),
        ("one", "y w y h P", "|one"),
        ("one", "y y d d d d P", "|one\n"),
    ]);
}

#[test]
fn undoing_what_took_nothing() {
    check(&[
        ("one", "c 0 X escape u", "|one"),
        // Not as in vim, where this takes back the `r`, which changed nothing.
        ("one\n", "x j V r x u", "|one\n"),
    ]);
}

// -- finding ------------------------------------------------------------------------------------------

#[test]
fn letters_in_a_line() {
    check(&[
        ("a-b-c-d", "f -", "a|-b-c-d"),
        ("a-b-c-d", "2 f -", "a-b|-c-d"),
        ("a-b-c-d", "f - ; ;", "a-b-c|-d"),
        ("a-b-c-d", "f - ; ,", "a|-b-c-d"),
        ("a-b-c-d", "t - ;", "a-|b-c-d"),
        ("a-b-c-d", "$ F -", "a-b-c|-d"),
        ("a-b-c-d", "$ T - ;", "a-b-|c-d"),
        ("a-b-c-d", "d f -", "|b-c-d"),
        ("a-b-c-d", "d t -", "|-b-c-d"),
        ("a-b-c-d", "$ d F -", "a-b-c|d"),
        ("a-b", "d f x", "|a-b"),
        ("a-b", "f escape x", "|-b"),
        ("a-b-c", "v f - d", "|b-c"),
        // From the end of a line, in visual mode.
        ("abab", "v $ F a", "ab|ab"),
    ]);
}

#[test]
fn searching() {
    check(&[
        ("one\ntwo one\none", "/ o n e enter", "one\ntwo |one\none"),
        ("one\ntwo one\none", "/ o n e enter n", "one\ntwo one\n|one"),
        ("one\ntwo one\none", "/ o n e enter n n", "|one\ntwo one\none"),
        ("one\ntwo one\none", "/ o n e enter N", "|one\ntwo one\none"),
        ("one\ntwo one\none", "? o n e enter", "one\ntwo one\n|one"),
        ("one\ntwo one\none", "? o n e enter n", "one\ntwo |one\none"),
        ("one\ntwo one\none", "2 / o n e enter", "one\ntwo one\n|one"),
        ("one two three", "d / t h enter", "|three"),
        ("one two three", "v / t w enter d", "|wo three"),
        ("one\nones\none", "*", "one\nones\n|one"),
        ("one\nones\none", "* n", "|one\nones\none"),
        ("a b a b", "$ #", "a |b a b"),
        // Plain text, whatever it would mean in a pattern.
        ("ab a.b", "/ a . b enter", "ab |a.b"),
        ("x (a) [b]", "/ ( a ) enter", "x |(a) [b]"),
        ("one", "/ z enter x", "|ne"),
        ("one two", "/ t w backspace escape x", "|ne two"),
        ("one two", "/ backspace x", "|ne two"),
        ("one two", "d / escape x", "|ne two"),
        ("one one", "/ o n e enter 0 / enter", "one |one"),
    ]);
    assert_eq!(said_after("one", "/ z enter"), told("Not found: z"));
    assert_eq!(said_after("one", "n"), told("Nothing was searched for yet"));
    // What's said is gone with the next key.
    assert_eq!(said_after("one", "n l"), None);
}

// -- what `:` takes -----------------------------------------------------------------------------------

#[test]
fn lines_by_number() {
    check(&[
        ("a\n  b\nc", ": 2 enter", "a\n  |b\nc"),
        (
            "a\nb\nc",
            ": 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 enter",
            "a\nb\n|c",
        ),
        ("a\nb\nc", ": $ enter", "a\nb\n|c"),
        ("a\nb\nc", "G : 0 enter", "|a\nb\nc"),
        ("a\nb\nc", ": + 1 enter", "a\n|b\nc"),
        ("a\nb\nc", ": 2 escape", "|a\nb\nc"),
    ]);
}

#[test]
fn one_text_for_another() {
    check(&[
        ("a a\na", ": s / a / b enter", "|b a\na"),
        ("a a\na", ": s / a / b / g enter", "|b b\na"),
        ("a a\na", ": % s / a / b / g enter", "b b\n|b"),
        ("a\na\na", ": 2 , 3 s / a / b enter", "a\nb\n|b"),
        ("a\na\na", "V j : s / a / b enter", "b\n|b\na"),
        ("a\na\na", "2 : s / a / b enter", "b\n|b\na"),
        ("a/b", ": s / \\ / / - enter", "|a-b"),
        ("a/b", ": s # / # - enter", "|a-b"),
        ("a.b", ": s / . / - / g enter", "|a-b"),
        ("aba", ": s / b enter", "|aa"),
        ("a a", ": s / a / b / g enter u", "|a a"),
        ("ab", ": s / a / & & enter", "|&&b"),
        ("ab ab", "/ a b enter : s / / x enter", "|x ab"),
    ]);
    assert_eq!(said_after("a a", ": s / a / b / g enter"), told("2 replaced"));
    assert_eq!(said_after("a a", ": s / z / b enter"), told("Not found: z"));
    assert_eq!(
        said_after("a", ": 1 , 9 s / a / b enter"),
        told("There aren't so many lines")
    );
    // Flags that aren't here aren't passed over.
    assert_eq!(said_after("a", ": s / a / b / g c enter"), refused(":s/a/b/gc"));
}

#[test]
fn saving_and_closing_are_asked_for() {
    for (keys, wanted) in [
        (": w enter", Some(Ask::Save)),
        (": q enter", Some(Ask::Close)),
        (": q ! enter", Some(Ask::Discard)),
        (": w q enter", Some(Ask::SaveAndClose)),
        (": x enter", Some(Ask::SaveAndClose)),
        ("Z Z", Some(Ask::SaveAndClose)),
        ("Z Q", Some(Ask::Discard)),
        (": w", None),
        (": w escape", None),
        ("i : w enter", None),
        ("escape escape", None),
        ("ctrl+q", None),
    ] {
        let mut t = typed("one", keys);
        assert_eq!(t.asked(), wanted, "after {keys}");
        assert_eq!(t.asked(), None, "it's asked once");
    }
}

// -- what isn't here ----------------------------------------------------------------------------------

#[test]
fn what_isnt_here_is_refused_whole() {
    // Each with an x after it, which cuts a letter: so nothing before it did, and it ended there.
    for (keys, name) in [
        ("ctrl+v", "ctrl+v"),
        ("ctrl+q", "ctrl+q"),
        ("m a", "ma"),
        ("' a", "'a"),
        ("` a", "`a"),
        ("q a", "qa"),
        ("@ a", "@a"),
        ("@ @", "@@"),
        ("\" a y y", "\"ayy"),
        ("\" a d d", "\"add"),
        ("\" a 3 d d", "\"a3dd"),
        ("2 \" a d w", "2\"adw"),
        ("\" + p", "\"+p"),
        ("\" a c w X d escape", "\"acwXdescape"),
        ("g q i p", "gqip"),
        ("g q q", "gqq"),
        ("g q g q", "gqgq"),
        ("g U i w", "gUiw"),
        ("g ~ ~", "g~~"),
        ("= G", "=G"),
        ("= =", "=="),
        ("! i p", "!ip"),
        ("z f i p", "zfip"),
        ("z t", "zt"),
        ("g J", "gJ"),
        ("g r x", "grx"),
        ("g i d d escape", "giddescape"),
        ("R d d escape", "Rddescape"),
        ("] ]", "]]"),
        ("ctrl+w j", "ctrl+wj"),
        ("%", "%"),
        ("~", "~"),
        ("d %", "d%"),
        ("d i t", "dit"),
        ("d v j", "dvj"),
        ("d : 2 enter", "d:2enter"),
        ("U", "U"),
        ("&", "&"),
        (": % ! s o r t enter", ":%!sort"),
        (": g / o / d enter", ":g/o/d"),
        (": w q a enter", ":wqa"),
        (": w space f i l e enter", ":w file"),
        (": s e t space n u enter", ":set nu"),
        ("v g q", "gq"),
        ("v \" a y", "\"ay"),
        ("v I d d escape", "Iddescape"),
        ("v u", "u"),
        ("v ~", "~"),
    ] {
        assert_eq!(said_after("one two\nx", keys), refused(name), "{keys}");
        let (text, mode) = after_keys("one two\nx", &format!("{keys} x"));
        assert_eq!((text.as_str(), mode), ("|ne two\nx", Mode::Normal), "after {keys}");
    }
    // A register's a place to keep it, so nothing is kept.
    check(&[("one", "\" a y y p", "|one")]);
}

#[test]
fn a_command_thats_dropped_isnt_refused() {
    for keys in ["d escape", "2 escape", "g escape", "f escape", "escape", "v escape"] {
        assert_eq!(said_after("one", keys), None, "{keys}");
    }
}

#[test]
fn no_key_does_what_it_does_without_vim() {
    // In insert mode, where these would take back, cut, or paste.
    for key in [
        "ctrl+z",
        "ctrl+y",
        "ctrl+a",
        "ctrl+e",
        "ctrl+f",
        "ctrl+d",
        "ctrl+t",
        "f7",
        "alt+delete",
    ] {
        let keys = format!("A a {key}");
        assert_eq!(after_keys("one", &keys), ("onea|".to_owned(), Mode::Insert), "{keys}");
        assert_eq!(said_after("one", &keys), refused(key));
    }
    // These take another key, which isn't typed in.
    for key in ["ctrl+r", "ctrl+v", "ctrl+k", "ctrl+x", "ctrl+o"] {
        let keys = format!("A a {key} z");
        assert_eq!(after_keys("one", &keys), ("onea|".to_owned(), Mode::Insert), "{keys}");
        assert_eq!(said_after("one", &keys), refused(&format!("{key}z")));
    }
    // Shift with an arrow goes by words, and chooses nothing.
    check(&[("one two", "A shift+left X", "one X|two")]);
}

#[test]
fn whats_half_typed_is_told() {
    for (keys, half) in [
        ("2", "2"),
        ("2 d", "2d"),
        ("2 d 3", "2d3"),
        ("d i", "di"),
        ("\" a", "\"a"),
        ("2 d w", ""),
        ("i", ""),
        ("i a", ""),
        ("v", ""),
        ("v 3", "3"),
        ("d escape", ""),
    ] {
        assert_eq!(typed("one two", keys).half(), half, "after {keys}");
    }
    let t = typed("one", "d / a b");
    assert_eq!(
        t.prompt().map(|(kind, line)| (kind, line.text())),
        Some(('/', "ab".to_owned()))
    );
    let t = typed("one", "V :");
    assert_eq!(
        t.prompt().map(|(kind, line)| (kind, line.text())),
        Some((':', "'<,'>".to_owned()))
    );
}

#[test]
fn escape_and_a_letter_at_once_arent_alt() {
    check(&[("one two", "A X alt+0 x", "|ne twoX"), ("one", "A X ctrl+c x", "on|e")]);
}

// -- once more ----------------------------------------------------------------------------------------

#[test]
fn the_last_change_again() {
    check(&[
        ("a b c d", "d w .", "|c d"),
        ("a b c d e", "d w 2 .", "|d e"),
        ("a b c d e f", "d w 2 . .", "|f"),
        ("one two three", "c w X escape w .", "X |X three"),
        ("one two three", "c i w X escape w .", "X |X three"),
        ("a\nb", "A , escape j .", "a,\nb|,"),
        ("a\nb", "o X escape .", "a\nX\n|X\nb"),
        ("a\nb\nc", "d d .", "|c"),
        ("a\nb\nc", "J .", "a b| c"),
        ("abc", "x .", "|c"),
        ("abc", "r X l .", "X|Xc"),
        ("a-b-c-d", "d f - .", "|c-d"),
        ("a x b x c", "d / x enter . .", "|x c"),
        ("(a) (b)", "l c i ( X escape f ( .", "(X) (|X)"),
        ("one", "A a b backspace escape .", "onea|a"),
        ("one two", "A space x ctrl+w y escape .", "one two y |y"),
        ("a\nb", "> > j .", "    a\n    |b"),
        ("abcdef", "v l d .", "|ef"),
        ("a\nb\nc\nd", "V j d .", "|"),
        ("ab", "x p .", "ba|a"),
        // Only what was typed since the cursor was moved.
        ("one", "i a b left X escape $ .", "aXbon|Xe"),
        // A change with nowhere to be done isn't typed in, nor is it forgotten.
        ("(a)\nb", "c i ( X escape j . k .", "(|X)\nb"),
        ("one two", "d w y w .", "|"),
        ("one", ".", "|one"),
    ]);
    assert_eq!(said_after("(a)\nb", "c i ( X escape j ."), told(CANT_AGAIN));
    check(&[
        ("one two three", "d w . u", "|two three"),
        ("a b", "c w X escape w . u", "X |b"),
    ]);
}

#[test]
fn typed_so_many_times() {
    check(&[
        ("", "3 i a b escape", "ababa|b"),
        ("x", "2 A - escape", "x-|-"),
        ("x", "2 o a escape", "x\na\n|a"),
        ("x", "2 O a escape", "a\n|a\nx"),
        ("x", "2 o escape", "x\n\n|"),
        ("x", "3 i a b backspace escape", "aa|ax"),
        ("x", "3 i a b escape u", "|x"),
        ("x", "2 i a escape .", "aa|aax"),
        // Not once the cursor has been moved.
        ("", "3 i a left b escape", "|ba"),
    ]);
    let (text, _) = after_keys("", "9 9 9 9 i a b escape");
    assert_eq!(text.len(), "ab".len() * MOST + 1);
}

#[test]
fn what_was_typed_is_taken_back_as_one() {
    check(&[
        ("one", "A a enter b tab c backspace escape u", "on|e"),
        ("one", "A a enter b escape u ctrl+r", "onea\n|b"),
        ("one", "c w a enter b escape u", "|one"),
        ("one", "i escape u", "|one"),
        // But for a move of the cursor, which begins another.
        ("one", "A a left b escape u", "one|a"),
        ("one", "A a left b escape u u", "on|e"),
    ]);
}

// -- more to take in ----------------------------------------------------------------------------------

#[test]
fn paragraphs() {
    let text = "a\nb\n\n\nc";
    check(&[
        (text, "d i p", "|\n\nc"),
        (text, "d a p", "|c"),
        (text, "j d a p", "|c"),
        (text, "2 d i p", "|c"),
        (text, "2 j d i p", "a\nb\n|c"),
        (text, "2 j d a p", "a\n|b"),
        (text, "G d a p", "a\n|b"),
        (text, "v i p d", "|\n\nc"),
        (text, "V i p i p d", "|c"),
        (text, "c i p X escape", "|X\n\n\nc"),
        (text, "3 d a p", "|a\nb\n\n\nc"),
        ("a\n  \nb", "d i p", " | \nb"),
    ]);
    assert_eq!(after_keys(text, "v i p").1, Mode::VisualLine);
}

#[test]
fn brackets() {
    check(&[
        ("f(a, b)", "$ d i (", "f(|)"),
        ("f(a, b)", "f a d i )", "f(|)"),
        ("f(a, b)", "f a d a (", "|f"),
        ("f(a, b)", "f a d i b", "f(|)"),
        ("f(a(b)c)", "f b d i (", "f(a(|)c)"),
        ("f(a(b)c)", "f b 2 d i (", "f(|)"),
        ("f(a(b)c)", "f c d i (", "f(|)"),
        ("f(a(bb)c)", "f b v i ( i ( d", "f(|)"),
        ("[a]", "l d i [", "[|]"),
        ("{a}", "l d i B", "{|}"),
        ("<a>", "l d i <", "<|>"),
        ("()", "c i ( X escape", "(|X)"),
        ("()", "v i ( escape", "|()"),
        // From before one, the next.
        ("a (b)", "d i (", "a (|)"),
        ("a (b", "f b d i (", "a (|b"),
        ("{\n  a\n}", "j d i {", "{\n|}"),
        ("{\n  a\n  }", "j c i { X escape", "{\n|X\n  }"),
        ("(\n )", "c i ( X escape", "(\n|X )"),
        // Not one that's in quotes.
        ("(a \")\" b)", "l d i (", "(|)"),
    ]);
}

#[test]
fn quotes() {
    check(&[
        ("say \"a b\" now", "f a d i \"", "say \"|\" now"),
        ("say \"a b\" now", "f a d a \"", "say |now"),
        ("say \"a b\"", "f a d a \"", "sa|y"),
        ("say \"a b\" now", "d i \"", "say \"|\" now"),
        ("say \"a b\" now", "f a 2 d i \"", "say | now"),
        ("\"a\" b \"c\"", "f b d i \"", "\"a\"|\"c\""),
        ("\"a\" b \"c\"", "$ d i \"", "\"a\" b \"|\""),
        ("\"a\\\"b\"", "l d i \"", "\"|\""),
        ("'a'", "l c i ' X escape", "'|X'"),
        ("`a`", "l d i `", "`|`"),
        ("\"\"", "c i \" X escape", "\"|X\""),
        ("a", "d i \"", "|a"),
        ("\"a b\"", "l v i \" d", "\"|\""),
    ]);
}

#[test]
fn in_and_out() {
    check(&[
        ("a\n\nb", "> G", "    |a\n\n    b"),
        ("a\nb\nc", "2 > >", "    |a\n    b\nc"),
        ("      a", "< <", "  |a"),
        ("  a", "< <", "|a"),
        ("\ta", "< <", "|a"),
        ("a\nb", "V j 2 >", "        |a\n        b"),
        ("a\nb", "> j u", "|a\nb"),
        ("- a\n- b\n\nc", "> i p", "    |- a\n    - b\n\nc"),
        ("a\nb", "G > j", "a\n|b"),
    ]);
}

#[test]
fn pasting_over_whats_chosen() {
    check(&[
        ("one two", "y w w v e p", "one one| "),
        ("one two", "y w w v e p 0 P", "tw|oone one "),
        ("one two", "y w w v e P 0 P", "one| one one "),
        ("a\nb\nc", "y y j V p", "a\n|a\nc"),
        ("a\nb\nc", "y y j V p p", "a\na\n|b\nc"),
        ("a\nxyz", "y y j l v p", "a\nx\n|a\nz"),
        ("ab\nc", "y l j V p", "ab\n|a"),
        ("ab", "y l v l 2 p", "a|a"),
        ("a\nb", "V j J", "a| b"),
    ]);
}

// -- keys that move -----------------------------------------------------------------------------------

#[test]
fn an_operator_with_no_motion_to_go_by_does_nothing() {
    check(&[
        ("a\nb\nc", "d ctrl+d", "|a\nb\nc"),
        ("a\nb\nc", "G d ctrl+u", "a\nb\n|c"),
        ("a\nb", "G d g j", "a\n|b"),
        ("a\nb", "d g k", "|a\nb"),
        ("a\nb", "d pagedown", "|a\nb"),
    ]);
}

#[test]
fn keys_that_have_names() {
    check(&[
        ("a\n  b", "enter", "a\n  |b"),
        ("  a\nb", "j -", "  |a\nb"),
        ("abc", "delete", "|bc"),
        ("abc", "v right delete", "|c"),
        ("abc", "end home", "|abc"),
        ("a b\nc", "w r enter", "a \n|\nc"),
        ("ab cd", "2 l r enter", "ab\n|cd"),
        ("a\nb\nc", "pagedown pageup", "|a\nb\nc"),
        ("a\nb", "A up X", "aX|\nb"),
        ("one two", "A ctrl+left X", "one X|two"),
    ]);
}

#[test]
fn lines_as_theyre_shown() {
    // In ten columns: "one two ", "three ", "four".
    let at = |keys: &str| {
        let mut t = Typed::lines("one two three four\nx").with_vim();
        t.columns = 10;
        keys.split(' ')
            .for_each(|k| t.key(Key::parse(k).unwrap()).then_some(()).unwrap());
        (t.at.line, t.at.byte)
    };
    assert_eq!(at("l l g j"), (0, 10));
    assert_eq!(at("l l g j g j g j"), (1, 0));
    assert_eq!(at("j g k"), (0, 14));
    assert_eq!(at("l l j k"), (0, 2));
}

#[test]
fn words_in_scripts_without_blanks() {
    check(&[
        ("日本カナ", "w", "日本|カナ"),
        ("日本—a", "w", "日本|—a"),
        ("a😀b", "w", "a|😀b"),
        ("한글a", "d w", "|a"),
        ("日本\nab", "l j", "日本\na|b"),
        // A wide blank ends a word, and isn't an indent.
        ("\u{3000}a", "$ ^", "|\u{3000}a"),
        ("a\u{3000}b", "w", "a\u{3000}|b"),
    ]);
}

// -- what else changes the text -----------------------------------------------------------------------

#[test]
fn a_click_drops_whats_half_typed() {
    for keys in ["d", "2", "g", "f", "\" a", "d /", ":"] {
        let mut t = typed("one\ntwo", keys);
        t.pointed_at(1, 1);
        assert_eq!((t.half().as_str(), t.prompt().is_none()), ("", true), "{keys}");
        t.key(plain('x'));
        assert_eq!(t.text(), "one\nto", "{keys}");
    }
    // And so is the column that `j` and `k` keep to.
    let mut t = typed("one\na\ntwo", "$");
    t.pointed_at(0, 0);
    t.key(plain('j'));
    assert_eq!(t.at, At { line: 1, byte: 0 });
    t.key(plain('j'));
    assert_eq!(t.at, At { line: 2, byte: 0 });
}

#[test]
fn other_text_in_its_place_leaves_the_cursor_on_a_character() {
    let mut t = typed("one two", "$");
    t.replace_all("on");
    assert_eq!(t.at, At { line: 0, byte: 1 });
    let mut t = typed("one two", "$ v h");
    t.replace_all("on");
    assert_eq!((t.at.byte, t.mode(), t.mark), (1, Some(Mode::Normal), None));
}

#[test]
fn what_comes_from_elsewhere_is_part_of_whats_typed() {
    let mut t = typed("", "i a");
    t.insert("x\ny");
    t.key(plain('b'));
    t.key(Key::ESCAPE);
    assert_eq!(t.text(), "ax\nyb");
    t.key(plain('u'));
    assert_eq!(t.text(), "", "it's all taken back at once");

    let mut t = typed("", "i : s m i");
    t.complete(4, "😄");
    t.key(Key::ESCAPE);
    assert_eq!(t.text(), "😄");
    t.key(plain('u'));
    assert_eq!(t.text(), "");
    // `.` puts in the same.
    let mut t = typed("", "i : s m i");
    t.complete(4, "😄");
    t.key(Key::ESCAPE);
    t.key(plain('.'));
    assert_eq!(t.text(), "😄😄");

    let mut t = typed("one two", "/");
    t.insert("two");
    t.key(Key::ENTER);
    assert_eq!((t.at.byte, t.text().as_str()), (4, "one two"));

    // One letter pasted isn't taken back with what's typed next.
    let mut t = typed("", "");
    t.insert("x");
    for key in [plain('a'), plain('y'), Key::ESCAPE, plain('u')] {
        t.key(key);
    }
    assert_eq!(t.text(), "x");
}
