# How the terminal UI looks and behaves

The rules every screen keeps to, so that what you learn on one holds on the next. Each says what to do, and why. When a
screen needs something these don't cover, settle it here first, and then draw it.

## Color says one thing

| Color             | Means                                                      | For example                              |
| ----------------- | ---------------------------------------------------------- | ---------------------------------------- |
| orange, bold      | where you are, or what's chosen                            | the open tab, the field you're typing in |
| orange behind     | the button or choice that enter takes                      | **No** in a question                     |
| brown behind      | the row the cursor is on                                   | any list                                 |
| blue, underlined  | this takes you somewhere                                   | an id in an item's text                  |
| blue, bold        | a heading; over a list, that the keyboard is in it         | **Requires**, after tab                  |
| red, bold         | something's wrong, or late                                 | `overdue`, an error, a search's mistake  |
| red               | stopped                                                    | `blocked by T00012`                      |
| yellow            | look at this, though nothing's wrong                       | a warning, `holds up 3`                  |
| green             | under way, or good                                         | an item in progress, `None.`             |
| cyan              | ready, a due date in the chart, or work going on           | `ready`, the turning mark                |
| purple            | people; in the chart, the longest chain                    | `@ana`                                   |
| gray              | over, or not what you came for                             | a finished item, a hint, a date          |

- **Never color alone.** Some people can't tell these apart, and `NO_COLOR` takes them all away. A word, a mark, bold,
  an underline, or reversed text says it as well.
- **By meaning, not by color.** Code asks for "a warning", never for yellow, so that a meaning looks the same everywhere
  and can be changed in one place: `Style` in `hark-core` for lines the command line shows too, `theme.rs` in
  `hark-tui` for the rest, and `parts.rs` for what's drawn on more than one screen. A test fails if anything else
  names a color.
- **It can be read** in both themes, on whatever is behind it, the cursor's row included: a contrast of 4.5 to 1,
  which a test measures.

## Links

Blue and underlined means that a click takes you somewhere. Nothing else is underlined.

- In text, that's every reference: an item, a commit, a document, or a web page.
- Under an item's Requires, an address outside the plan: a click copies it, and enter opens it in the browser.
- In a list whose rows open something, it's the id or the hash. A view that's all items turns this off: every row opens
  there, so marking each says nothing.
- What's marked works, by mouse and by keyboard, and what leads nowhere isn't marked.
- Keys, tabs, and buttons do something rather than lead somewhere, so they don't look like links.

## Lists

- The row the cursor is on is filled from side to side, and only in the list the keyboard is in.
- Up and down move, page up and page down move by a screen, and home and end go to the ends. In a short list of choices,
  up from the first goes to the last.
- Enter opens the row. A click chooses it, and a click on the chosen one opens it. In a dialog of choices one click is
  enough, since choosing is all there is to do.
- A list longer than its room has a scroll bar.
- An empty one says so in gray, where its first row would be: `none` under a heading, and a sentence where it's all there
  is, with what to do about it if there's something.
- Columns that go off the side, as in Stack, say how many there are: `←→ 1–3 of 7 steps`.
- When the rows change, the cursor stays on the same item, not the same line.
- With several lists on a screen, tab goes to the next, and the bottom bar says so: `tab Next list`.

## Dialogs

- A **question** is bold, at the top, inside the box. A dialog that's a **place**, such as Problems or a form, has its
  name on the border.
- The last line says which keys do what, in gray, as `enter saves · escape cancels`. The verb is what will happen:
  `saves`, `creates`, or `applies`, not `ok`. In a narrow window it keeps what enter and escape do till last.
- Every dialog says so, a question included: `y or n · escape cancels`, or `escape says no` where that's what it does.
- Of **choices side by side**, as in a form or a question, the chosen one is filled and the rest are bare.
- One that's refused stays open, with what was typed, and says why.

### One after another

Dialogs that lead one to the next to do one thing are **one long form**: a new title, and then whether to change the
links that show it.

- Nothing is written until the last is answered.
- Escape in any of them gives up the whole thing, and says `Nothing changed.`

It's another matter when something is done, and that brings up a question about something else. That question is a form
of its own: escape there gives up only what it asks, and what's done stays done.

### Questions that lose something

If a yes loses work, or undo doesn't take it back, the question starts on **No**, and its **Yes** is red. Enter pressed by
habit then loses nothing. If undo does take it back, it starts on **Yes** and isn't red: asked everywhere, red means
nothing.

## Keys

- **Escape goes back one step, and changes nothing.** It closes what's in front, and in a question it's never an answer
  that writes. With vim's keys, it never closes the editor.
- **It asks before losing more than a line**: what's typed in the editor, what's typed or chosen in a form, or the
  answers before this one. A single line is as quick to type again as the question is to answer.
- **Enter** does the main thing, and **tab** goes to the next field or list.
- **Undo** on an item's page is for that item. On a screen of many, it's for the last change to any of them.
- Whatever has a key can be done with the mouse, and the other way around.

## Around every screen

- **The top bar** says what you're looking at. At the right, if there's room, it says how far the fetched main is ahead
  of what's checked out: `main: 3 ahead, 2 items`.
- **The bottom bar** has the keys that work here, most useful first, and `^p commands` at the right if there's
  room for them all: it's the first to go. The same thing has the same name on every screen, and two keys that do
  nearly the same share one, as `e/E Edit`.
- **The raised band** under the top bar is about the thing as a whole: an item's state, or the plan's.

## Telling you things

- A **message** is for something that happened, at the bottom right. It has a green edge for news, yellow for a warning,
  and red for an error, and an error stays until it's dismissed.
- What's wrong with something being typed is said beside it, not in a message.
- Work that takes a while says so where its result will be: a turning mark in cyan, then what's being done, in gray. The
  screen never waits for it, and what was there already stays until there's something newer.

## Words

- Sentence case: `Linked from`, not `Linked From`.
- Say what happened and what to do next. `Give the item a title.`, not `Invalid input`.
- A key is written as the config writes it: `ctrl+s`, `escape`. Only the bottom bar, which is short of room, has `^p`.
