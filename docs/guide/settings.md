# Settings

There are two files, and both are optional:

- **The project's**, `.plan/config.yml`: what everyone who works on the plan shares. It's committed with it.
- **Yours**, `~/.hark.yml`: what suits you, in every project. It can also be `~/.hark`, `~/.hark.yaml`,
  `~/.config/hark.yml`, or `~/.config/hark.yaml`, and the first there is counts; or any file that `HARK_CONFIG` names.

`hark config` shows every setting, its value now, and which file that came from. It also says when a setting is spelled
wrong, has a value it can't have, or is in the wrong file. A setting that goes in either file is taken from yours if
both have it.

A name with a dot in it is one inside another: `tui.editor` is `editor` under `tui`, as in the examples below.

## Every setting

<!-- made by the program: `just guide` writes it again -->

| Setting | What it does | Unless you set it | Whose |
| --- | --- | --- | --- |
| `id_prefix` | what every id starts with: 1-3 capital letters, and a hyphen if you like (ACE-); set when the plan starts, and never changed | `T` | the project's |
| `random_length` | random letters and digits after the id in a new file's name, 0 to 8, so that two people's items never share a file; 0 for none | `2` | the project's |
| `stale_days` | in-progress work untouched this many days is stale | `14` | the project's |
| `releases` | which tags are releases, as a pattern like v*; unset, any tag | none | the project's |
| `trailers` | commit trailers the hooks act on, and the status each sets (null: only mention) | `{"fixes": "done", "closes": "done", "verified": "done", "starts": "in-progress", "hands-off": "handed-off", "refs": null, "see": null}` | the project's |
| `label_groups` | sets of labels an item has at most one of, each by its name: {type: [bug, feature]}, or {type: {labels: [bug, feature], required: true}} for one every open task needs | none | the project's |
| `sites` | places that items wait for things at, each by its name: {bugs: {url: 'https://bugs.example.com/{number}'}} has `hark require --link bugs:1234`; github, gitlab, and codeberg are always there | none | the project's |
| `default_site` | the one of those sites that's meant when a link names none, as in --link 1234 | none | the project's |
| `work.hours_per_day` | the hours in a working day: what 1d is in an estimate. Changing it changes what the estimates there are come to | `8` | the project's |
| `work.days` | the days that are worked, from mon to sun: 1w in an estimate is this many, and nothing is scheduled on the others | `["mon", "tue", "wed", "thu", "fri"]` | the project's |
| `branches.main` | the main branch, for which commits are a branch's own; unset, the remote's default branch, else main, master, or trunk | none | the project's |
| `branches.window_days` | branches with no commit in this many days are taken as abandoned, and not read | `90` | either |
| `branches.trailer` | offer trailers for the current branch's items in the commit message editor | `true` | either |
| `branches.pattern` | the name `hark branch` gives a branch: {me} is your handle, {id} the item's id, {slug} its file's slug | `{me}/{id}-{slug}` | either |
| `gantt.workers` | how many people there are, for the Gantt chart and what's at risk: a number, assigned for as many as have open work or are members of a team, or all for as many as the work allows | `assigned` | either |
| `graph.direction` | TB, top to bottom, or LR, left to right | `TB` | either |
| `graph.detail` | draw every arrow between items, not boxes | `false` | either |
| `graph.theme` | light, or dark: which set of colours to draw with | `light` | either |
| `graph.colors` | your colours, a set per theme (light, dark), each over that theme's own: a fill, border, and text per status; background, lines, boxes | none | either |
| `graph.font` | the font to draw in; unset, the renderer's own | none | either |
| `graph.renderer` | for images: mermaid, graphviz, or auto (graphviz for dense graphs); unset, whichever is installed | none | either |
| `report.title` | what a report calls the project; unset, the repository's name, so that radio-app is Radio App | none | the project's |
| `report.logo` | a picture for the top of a report's page: an .svg, .png, or .jpg in .plan/, by its path from there | none | the project's |
| `report.colors` | a report's colours, a set per theme (light, dark), each over that theme's own: text, quiet, lines, background, panel, accent, late, good | none | the project's |
| `report.sort.milestones` | what order a report has milestones in: newest, for the latest worked on first; late, for the latest by its due date first; or plan, for the plan's own | `newest` | the project's |
| `report.sort.items` | what order a report has a milestone's finished items in: impact, for what matters the most first; newest; or plan | `impact` | the project's |
| `me` | your handle in people.yml, when git's user.email doesn't say | none | yours |
| `tui.opening_tab` | the tab the TUI opens on: auto (For me when it has something, else Now), forme, now, outline, browse, waiting, gantt, or decisions; or the page stack or coverage | `auto` | yours |
| `tui.opening_team` | whose work the TUI shows at first: mine for your teams', or a team; unset, everyone's | none | yours |
| `tui.hide_done` | start with finished items hidden | `false` | yours |
| `tui.fold_done` | start with finished branches folded in the outline | `true` | yours |
| `tui.catchup_days` | how many days the Catch-up page goes back when you've had no break, or nothing has changed since it; or as far as tui.catchup_commits, if that's further | `14` | yours |
| `tui.catchup_commits` | how many of your own commits it goes back then, if that's further than tui.catchup_days | `20` | yours |
| `tui.editor` | what edits an item's body: default, vim for the same with vim's keys, or external for \$VISUAL or \$EDITOR | `default` | yours |
| `timezone` | the time zone to show dates and times in, like Europe/Berlin or UTC; unset, this computer's | none | yours |
| `keys` | TUI key bindings, action: key; `hark config --keys` lists the actions | none | yours |

<!-- end -->

## A project's file

Every setting that can be in one, each with a value it might have:

```yaml
# .plan/config.yml
id_prefix: ACE-
random_length: 3
stale_days: 21
releases: v*
trailers: {fixes: done, starts: in-progress, refs: null}
label_groups:
  type: {labels: [bug, feature, chore], required: true}
  area: [cli, tui, core]
sites:
  parser: {service: github, repo: acme/parser}
default_site: parser
work:
  hours_per_day: 7.5
  days: [mon, tue, wed, thu]
branches:
  main: trunk
  window_days: 60
  trailer: false
  pattern: "{id}-{slug}"
gantt:
  workers: 3
graph:
  direction: LR
  detail: true
  theme: dark
  colors:
    dark:
      done: {fill: "#1f3d2b", border: "#4caf50", text: "#e8f5e9"}
      background: "#101418"
  font: Inter
  renderer: graphviz
report:
  title: Radio App
  logo: logo.svg
  colors:
    light: {accent: "#0b6bcb"}
    dark: {accent: "#58a6ff"}
  sort:
    milestones: late
    items: newest
```

Times are kept in UTC. How many hours make a day, and which days make a week, is the project's to say, since an
estimate of `1w` should mean the same to everyone.

## Yours

Every setting that can only be in yours, and one that can be in either:

```yaml
# ~/.hark.yml
me: ana
timezone: Europe/Berlin
tui:
  opening_tab: outline
  opening_team: mine
  catchup_days: 7
  catchup_commits: 50
  hide_done: true
  fold_done: false
  editor: vim
keys:
  status: S
  search: "/, ctrl+f"
gantt:
  workers: all
```

`tui.editor` has [a page of its own](editor.md), and so have [the keys](keys.md#changing-them).

## Which teams you're shown

`--team` shows the [teams](people.md#teams) you're in. To see another as well, or leave one out with all below it, say
so in the project:

```
hark teams show +payments -ux.mobile.ios
```

That isn't in either file. Yours is for every project, and two projects can each have a team `payments` when you want to
see only one of them. So it's in git's config, as `hark.teams`, and never committed:

| | Your own file | `hark teams show` |
| --- | --- | --- |
| Worktrees of one clone | share it | share it |
| Several clones of one project | share it | each has its own, unless you share it as below |
| Other projects | share it | have their own |

`hark teams show` says what's chosen and which teams that comes to, `hark teams show none` has only the teams you're in,
and `hark teams show --clear` takes out what this clone has. It moves no dates.

To choose once for every clone of a project, tell git to go by where they're cloned from (git 2.36 or later):

```ini
# ~/.gitconfig
[includeIf "hasconfig:remote.*.url:https://github.com/acme/app.git"]
    path = ~/.config/git/acme-app
[includeIf "hasconfig:remote.*.url:git@github.com:acme/app.git"]
    path = ~/.config/git/acme-app
```

```ini
# ~/.config/git/acme-app
[hark]
    teams = +payments -ux.mobile.ios
```

The address has to be as `git remote -v` shows it, so there's one for `https://` and one for `git@`. A clone's own
choice comes before the shared one. hark reads what git says, and never writes to `~/.gitconfig`.

## Groups of labels

A project can say that some labels go together, and that an item has at most one of each set:

```yaml
label_groups:
  type: {labels: [bug, feature, chore], required: true}
  area: [cli, tui, core]
```

Then `check` refuses an item with two from one group, and warns of an open task with none from a required group. The
TUI's new-item form and its labels dialog (`l`) give a choice for each group, and `--where 'type:bug'` or `type:none`
finds items by them. `hark label add feature T00012` on a `bug` is refused; `hark label swap feature T00012` puts it in
`bug`'s place.

## Sites that work waits for things at

An item can wait for something at an address, such as an issue in another project. A site says how to type its
addresses short:

```yaml
sites:
  parser: {service: github, repo: acme/parser}
  ups: {url: "https://www.ups.com/track?tracknum={parcel}"}
  permits:
    url: https://permits.example.gov/{state}/{city}/applications/{permit}
    shorthand: "{state}/{city}#{permit}"
default_site: parser
```

Then `hark require T00012 --link ups:1Z999AA10123456784` waits for a parcel, `--link permits:ca/oakland#B-2291` for a
permit, and `--link 1234` for an issue or a pull request of `acme/parser`. `github`, `gitlab`, and `codeberg` are there
without being named, as in `--link github:acme/parser#1234`, and so are the services `github`, `gitlab`, `forgejo`, and
`jira`, for servers of your own:

```yaml
sites:
  work: {service: github, url: "https://github.example.com"}
  bugs: {service: jira, url: "https://acme.example.net"}
```

The items' files always hold the whole address. All that a site can have is in [the
format](../../skills/hark/references/format.md#sites).
