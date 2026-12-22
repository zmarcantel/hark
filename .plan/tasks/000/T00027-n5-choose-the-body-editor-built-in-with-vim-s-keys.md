---
id: T00027
title: "Choose the body editor: built in, with vim's keys, or $EDITOR"
kind: task
status: done
parent: T0000A
labels: [tui, feature]
finished: 2026-12-21
---

# T00027: Choose the body editor: built in, with vim's keys, or $EDITOR

People edit in the way their hands know. `tui.editor`, a personal setting, says what `e` opens on an item's body.

## Scope

- `default`: the editor built in, as it was.
- `vim`: the same editor with vim's keys, as a layer over it, so that mentions, emoji, colors, the mouse, and saving
  over someone else's change work as they did. Normal, insert, visual, and visual line modes; motions with counts;
  operators; text objects; `/`, `f`, and `t`; `.`; and `:` for line numbers, `:s`, saving, and leaving. The README
  lists them all.
- Searching and `:s` are for plain text, not patterns.
- In vim's keys, hark's own keys stop but for ctrl+s and tab, and Escape never closes: `:q` does.
- A vim command that isn't here is refused whole, and named at the bottom of the screen.
- `external`: straight to `$VISUAL` or `$EDITOR` with the whole file, as `E` does.

## Out of scope

- Block selection (ctrl+v), macros, named registers, marks, `gq`, `:g`, and `.vimrc`: `E` covers them.
- Vim's keys in one-line fields and forms.

## Done when

- Each choice opens what it says, and a wrong one is reported.
- Every key listed has a test that types it, and commands put together by chance do what vim itself does.

## Notes

- No library fit: edtui and tui-textarea-2 would replace the editor and what's built on it, and modalkit brings a text
  buffer of its own.

## Links
