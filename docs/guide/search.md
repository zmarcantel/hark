# Searching

`/` in the terminal UI, and `--where` on the command line, take the same search:

```sh
hark list --where 'is:open impact:<M'
hark next --where 'label:cli or label:tui'
```

| Written | Finds items |
| --- | --- |
| `cache`, `"route cache"` | with that word or phrase in the id, title, labels, or text |
| `title:cache`, `text:cache` | with it in the title, or in the text |
| `label:cli`, `status:todo`, `kind:decision`, `id:T00004` | as they say |
| `in:T00001` | that's this one, or anything under it |
| `is:ready`, `is:blocked`, `is:open`, `is:overdue`, `is:at-risk`, `is:over`, `is:stale`, `is:waiting` | in that state; what's [started on a branch](git.md#branches) isn't ready |
| `impact:<M`, `estimate:>=3d`, `due:<2027-01-31` | with less, more, or as much: `<`, `<=`, `>`, `>=`, or `=` |
| `owner:ana`, `assignee:me`, `watcher:ana`, `mentions:ana`, `who:ana` | of a person; `who` is any of these |
| `team:ux.mobile`, `team:=ux.mobile`, `team:me`, `team:none` | of a team and all below it, or with `=` its own only; of your teams; of no team |
| `type:bug` | with that label from a [group](settings.md#groups-of-labels) |
| `due:none`, `owner:any` | without one, or with any |

A label, person, or team that the plan doesn't have is an error, which names the nearest: it's likelier a slip.

A field's name always has a colon after it, even before a `<`. To look for text that's written like a field, quote it:
`"impact<M"`.

Terms side by side must all hold. `or` takes either, `not` or a `-` before a term turns it around, and brackets group:
`is:open (label:cli or label:tui) -is:blocked`.
