# Contributing to hark

Thanks for helping. This covers how the work is planned, what a change needs before it's committed, and how commit
messages are written. How the code is laid out, and the commands that build and test it, are in the README's
[Developing](README.md#developing) section.

## The plan

What's being worked on, and what comes next, is in [.plan](.plan/README.md): hark's own plan, kept with hark.
`cargo run -- next` lists what can start now. Change the plan with hark's commands, and install the hooks in your
clone so that commits move it:

```sh
cargo install --path crates/hark
hark hooks install
```

Something you'd like to work on that isn't in the plan can be added with `hark new`, in its own commit or with the
work. Every task has a type, one of these labels, as in `hark new "Title" --label bug`:

| Type      | For                                                            |
|-----------|----------------------------------------------------------------|
| `bug`     | something does the wrong thing                                 |
| `feature` | something new, or better than it was                           |
| `test`    | only tests: a gap closed, or a flaky one put right             |
| `docs`    | the guide, the README, the skill's text, and guidelines        |
| `chore`   | what users don't see: tidying, CI, publishing, and licenses    |

`hark list --where type:bug` finds them. Any other label may go beside it.

## Before you commit

- `just check` passes: formatting, lints, doctests, and every test.
- A fix comes with a test that fails without it.
- No lint is allowed outside tests. A `#[allow(...)]` in the program's own code needs a reason that's been agreed.
- No `unsafe`.
- `cargo test` compares the editor's vim keys with vim itself, on commands put together by chance, if vim is
  installed: `just vim` runs only that. A failure gives the shortest commands that show it, and the seed to run it
  again. Put those commands in the tables in `crates/hark-tui/src/edit_text/vim/tests.rs` with the fix.
- A test doesn't wait on the clock if it can wait on what it's waiting for. If it has to, give it a long limit: CI
  machines are slower and busier than yours.
- A change to the terminal UI keeps to [its guidelines](docs/tui.md), or changes them first. `just looks` redraws its
  snapshots, and `cargo xtask media` the README's pictures.
- Windows builds, and isn't tested. Keep what's only for Unix behind `#[cfg(unix)]`.

## How the format grows

People who share a plan don't all upgrade at once, so what a new version writes must never stop an older one, from 0.3.1
on, or be lost by it. hark warns of a field or a setting that it doesn't know, leaves it out of what it shows, and keeps
it through every change. That holds only if what's added keeps to this:

- **Add a field, not a value.** A new `kind` or `status` stops every older hark, which can't guess whether such an item
  is open. An older hark takes a new value of a setting for an error: its `check` fails, and it goes by the default.
- **A field is safe to leave out.** An older hark may show less, or work out another date, but nothing it does without
  the field may harm the plan. If it could, the field is the wrong way to say it.
- **Its name is more than a slip from any other's:** not one letter added, missing, or changed, nor two swapped. Older
  versions take that for a mistyped name, and `check` fails. A test compares the names there are.
- **What a field holds doesn't grow.** `estimate` has `total` and `remaining`, and a third part would be an error.
- **What can't keep to this** is read by one release and written only by a later one, and the notes of both say so.

From 0.3.2, `format` in `config.yml` says which format a plan is in, and none means 0.3's. hark stops at any that it
doesn't know, or can't read: no command shows or changes such a plan, and the hooks let through only what doesn't change
it. `OtherFormat` in `crates/hark-core/src/config.rs` is what tells.

A new field goes in the [format](skills/hark/references/format.md), and a test in `crates/hark/tests/newer.rs` has what
older versions are held to.

## Commit messages

```text
<verb>[/<category>]: <one line summary>

<long description>

<trailers>
```

The verb says what the commit does, and the category, if there is one, what it does it to: `add/test`,
`remove/task`, `update/tui`. A commit that's all over the place has no category.

### The verb

One of these:

| Verb       | For                                                          |
| ---------- | ------------------------------------------------------------ |
| `add`      | something that wasn't there                                  |
| `update`   | something that was, done differently on purpose              |
| `fix`      | a fault: it did what it shouldn't, or didn't do what it should |
| `remove`   | something that's no longer there                             |
| `refactor` | the code, with no change in what it does                     |
| `release`  | a version: setting it, and closing its milestone             |

### The category

What the commit is mostly about, if it's one thing:

| Category | For                                                                 |
| -------- | ------------------------------------------------------------------- |
| `cli`    | the commands, in `hark-cli`                                         |
| `tui`    | the terminal UI, in `hark-tui`                                      |
| `core`   | plans, their format, and their history, in `hark-core`              |
| `files`  | what's written to disk, in `hark-files`                             |
| `hooks`  | the git hooks and the merge driver                                  |
| `skill`  | the skill and the plugin                                            |
| `docs`   | the README, guides like this one, and comments                      |
| `test`   | tests, and nothing else                                             |
| `task`   | items in the plan, and nothing else                                 |
| `ci`     | GitHub's workflows, and the scripts they run                        |
| `deps`   | dependencies, and the notices that come with them                   |

A commit that changes the plan along with other work is categorized by the work: its trailers say what it did to the
plan.

### The summary

What the verb was done to, lowercase, with no full stop: `add/test: a merge with plan changes that aren't committed`,
or `fix/tui: a new item can't be put at the top`. Keep the whole first line to 72 characters.

### The description

Why the change was made, and anything a reviewer wouldn't see from the diff: what was tried, what it rules out, what
it leaves for later. Wrap it at 72 columns. A one-line change can leave it out.

### The trailers

What the commit does to the plan, one id or several:

| Trailer                 | Effect                                                                    |
| ----------------------- | ------------------------------------------------------------------------- |
| `Fixes: T00012`         | this commit did the work: the item is done                                |
| `Closes: T00012`        | the same                                                                  |
| `Verified: T00012`      | earlier commits did the work, and it's been seen to hold: the item is done |
| `Verified: T00012 abc1234` | the same, naming the commit that was checked                           |
| `Starts: T00012`        | the item is in progress                                                   |
| `Refs: T00012`          | the commit has to do with it, and changes nothing                         |

With the hooks installed, each takes effect as you commit, in that commit.

### An example

```text
fix/cli: a rename that changes only a title's spaces

A rename trimmed the title before it was compared, so one that
differed only in its spaces was taken as unchanged and not written.
It's compared as typed now, and trimmed only when it's saved.

Fixes: T00042
```

## Pull requests

A pull request with one commit is rebased onto `main`; one with several is squashed into one, whose message follows
the form above. Nothing is merged with a merge commit.

## Releases

A release's notes are the message of its tag, and in no file here. `git show v0.2.0` prints them, and they're what its
page on GitHub says.

1. `just version 0.2.0` sets the version. Commit that as `release: 0.2.0`, with `Fixes:` and the milestone's id.
2. Write the notes in a file outside the repository, starting from `hark since last-release`. They're for people who
   use hark: what they can do now, what's fixed, and what to do when upgrading, under `##` headings. Leave out what
   changes nothing for them, such as tests and tidying. The title is put in for you.
3. Once CI passes on that commit, `just tag notes.md` makes the tag. A tag made by hand loses its headings, since git
   takes a line that starts with `#` for a comment.
4. `git push origin v0.2.0` publishes it: to PyPI, to crates.io, and as a release on GitHub, with a link to everything
   that changed under the notes. It stops before any of that if the tag isn't the version, or has no notes.
5. Merge the pull request that it opens, which has the skill use the new version, once its tests pass.

What's published can't be taken back, but the notes on GitHub can be edited there. The tag keeps what it was made with.

## License

hark is under the [Functional Source License, Version 1.1, MIT Future License](LICENSE.md). What you contribute is
under it too.
