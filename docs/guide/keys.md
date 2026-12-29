# Keys

The keys of the terminal UI, `hark` with no command. `?` shows them there, and ctrl+p finds a command by its name.

## What each does

A key with a name in the last column can be [changed](#changing-them), and that's what your settings call it.

<!-- made by the program: `just guide` writes it again -->

### Views

| Key | What it does | Name |
| --- | --- | --- |
| `1` – `7` | For me, Now, Outline, Browse, Waiting, Gantt, Decisions | `tab-forme`, `tab-now`, `tab-outline`, `tab-browse`, `tab-waiting`, `tab-gantt`, `tab-decisions` |
| `g` | choose a page by its letter | `pages` |
| `g` then c s k v | Catch-up, Standup, Stack, Coverage; escape goes back | `page-catchup`, `page-standup`, `tab-stack`, `tab-coverage` |
| enter | open the selected item |  |
| `:` | go to an item by its id, like :5A23 | `go` |
| `/` | search: every view shows only what matches | `search` |
| ctrl+p | commands: people, teams, git hooks, archive, renumber, stale work |  |
| `z` / `Z` | show only what's under the selected item / the whole plan | `root-here`, `whole-plan` |
| `T` | show only what a team has: yours, or any there is | `team` |
| `.` | hide or show finished items | `hide-done` |
| `,` | Outline: fold or open every finished branch | `fold-done` |
| space ← → | Outline: fold or open a branch; shift with space: all that's under it |  |
| `W` | Gantt: how many people there are, for the schedule | `workers` |
| `+` / `-` | Gantt: zoom in or out | `zoom-in`, `zoom-out` |
| tab | the next list on the screen |  |

### Changes

| Key | What it does | Name |
| --- | --- | --- |
| `s` | status | `status` |
| `n` | new item, under the selected one | `new` |
| `N` | new item, at the top: under nothing | `new-top` |
| `u` / `ctrl+r` | undo / redo a change; on an item's page, only its own. Not people, git hooks, archive, or renumber | `undo`, `redo` |
| `e` | edit the body here, or as tui.editor says | `edit` |
| `E` | edit the whole file in your own editor: \$VISUAL, or \$EDITOR | `external-edit` |
| `t` | title | `title` |
| `x` | drop, saying why | `drop` |
| `X` | drop, as a duplicate of another item | `duplicate` |
| `m` | move under another item | `move` |
| `r` / `R` | add / remove a requirement | `require`, `unrequire` |
| `i` | impact, from XS to XL | `impact` |
| `p` | estimate: 3d, 3d/1d, or /4h | `estimate` |
| `d` | due date | `due` |
| `l` | labels | `labels` |
| `a` | assignees, with completion | `assign` |
| `o` | people: owner, assignees, or watchers; and teams | `people` |
| `w` | watch or stop watching it yourself | `watch` |
| `b` | make a branch for it, or go to the one it has | `branch` |

### On an item

| Key | What it does | Name |
| --- | --- | --- |
| `[` / `]` | everything it needs / everything waiting on it | `needs`, `unblocks` |
| click a link | open the item or the design doc it points to |  |
| `y` | under Requires: copy the link's address, as a click does; enter opens it | `copy-link` |
| `c` | in a design doc: its contents | `contents` |
| escape | back |  |

### Anywhere

| Key | What it does | Name |
| --- | --- | --- |
| `?` | every key there is | `keys` |
| `!` | problems check found: errors and warnings | `problems` |
| `M` | every message so far, newest first | `messages` |
| `ctrl+d` | dismiss the message; errors stay until you do | `dismiss` |
| `q` | quit | `quit` |
<!-- end -->

## Moving around

These are always the same.

| Where | Keys |
| --- | --- |
| Any list | ↑ and ↓, page up and page down, home and end; enter opens |
| Outline | → opens a branch, and ← folds it, or goes to its parent; space does either. With shift, ↑ and ↓ go to the item before and after at the same depth, and space folds or opens everything under it |
| Waiting, Catch-up, and Standup | ↑ and ↓ go from item to item, and tab to the next part; enter opens |
| Any page | escape goes back to where you were; `T`, `z`, and `/` narrow it as they do the tabs |
| Stack | the arrows go between columns and rows |
| Gantt | ← and → move through time |
| Browse and Coverage | ← and → go between the two sides, as tab does |
| An item | tab goes to the lists beside its text, and back; enter opens what's chosen; escape goes back |
| A dialog | escape leaves without changing anything; enter takes what's chosen; in a form, tab goes on and ctrl+s is done |
| Search | tab completes a word; enter searches |
| Everywhere | ctrl+q quits, also from a dialog |

The mouse works too: click to choose, and again to open. Blue and underlined means that it leads somewhere.

An item's body has [an editor with keys of its own](editor.md), or vim's.

## Changing them

In your own settings file, under `keys`: the action's name, and its key, or several with commas between.

```yaml
# ~/.hark.yml
keys:
  status: S
  search: "/, ctrl+f"
  undo: ctrl+z
```

A key is a character, such as `s`, `W`, or `?`, or a name: `space`, `delete`, `insert`, `f2`. `ctrl+` and `alt+` go
before it. Shift goes with a character by its case, so it's `W` and not `shift+w`. The keys under
[Moving around](#moving-around), and ctrl+c, ctrl+p, ctrl+q, and ctrl+s, already mean something everywhere, so they may
not work for anything else.

`hark config --keys` lists every action with its key now. `hark config` says if two have the same one, or if one may not
work.
