# The body editor

`e` edits the body of an item, on its page or from any list. `tui.editor`, in your own [settings](settings.md), says
what it opens:

| `tui.editor` | |
| --- | --- |
| `default` | The editor built in, with the keys below |
| `vim` | The same one, with vim's keys |
| `external` | `$VISUAL`, or `$EDITOR`, with the whole file, as `E` always does |

```yaml
# ~/.hark.yml
tui:
  editor: vim
```

The editor built in has the body only: the title and the facts above it have keys and dialogs of their own. `@` offers
people to mention, and `:` and two letters or more offer emoji, such as `:tada:`; up and down choose one, and tab
puts it in.

## Its keys

| | Keys |
| --- | --- |
| Save and leave | ctrl+s saves; escape closes, and asks first if there are changes that aren't saved |
| Move | the arrows, home and end, page up and page down; ctrl or alt with ← or → goes by words; ctrl+home and ctrl+end go to the start and the end |
| Choose | shift with any of those; f7 for everything |
| Copy and paste | ctrl+c, ctrl+x, and ctrl+v |
| Undo and redo | ctrl+z and ctrl+y |
| Take out | ctrl+w the word before, ctrl+f the word after, ctrl+u to the start of the line, and ctrl+k to its end |

## Vim's keys

With `tui.editor: vim`, the body editor opens in normal mode, and hark's own keys step aside but for
two: ctrl+s saves, and tab completes a mention or an emoji.

| | Keys |
| --- | --- |
| Move | `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `{ }`, `f F t T ; ,`, `gj gk`, ctrl+d, ctrl+u, and counts |
| Search | `/ ? n N * #`, for plain text and not a pattern |
| Change | `d c y > <` with any motion or text object, `x X s S D C Y J p P r`, `.`, `u`, and ctrl+r |
| Text objects | `i` or `a` with `w`, `W`, `p`, a bracket, or a quote |
| Insert and choose | `i a I A o O`, `v`, and `V` |
| Lines | `:12`, `:s/old/new/g`, `:%s`, and `:2,5s`: plain text too |
| Save and leave | `:w`, `:q`, `:q!`, `:wq`, `:x`, `ZZ`, and `ZQ` |

Escape never closes the editor, and `:q` refuses while there are changes that aren't saved. What you copy can be pasted
in another item. A command that isn't here, such as ctrl+v, a macro, a mark, or a named register, says so at the bottom
of the screen and does nothing: `E` opens the file in your own editor for those.
