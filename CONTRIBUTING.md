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

Every plan before 1.0 is in format v0, and says nothing of it. v0 may break, so that the format is right by 1.0:

- **What can be written in more than one shape is read in any of them.** An entry of `requires` is an id or a mapping,
  and each says which it is by what's written. Never try each shape until one fits: a mistake then couldn't be named.
- **hark writes one shape,** with an entry on each line and nothing in braces, and puts what it reads in that shape:
  `change/tidy.rs`. Otherwise it changes only the entry it's asked to, and the others stay as they were, comments and
  all.
- **Reading and writing change together.** A list that's read in a new shape and written in the old loses what's new.
- **What isn't known is kept, and never guessed at.** A field that isn't known is warned of. An entry of `requires` that
  isn't known holds its item back, and `check` fails.
- **The release notes say how each field changed,** well enough for an agent to change a plan by them. There's no code
  to migrate one.
- **A new field's name is more than a slip from any other's:** not one letter added, missing, or changed, nor two
  swapped. It would be taken for a mistyped name. A test compares the names there are.

At 1.0 the format is locked: what's redundant goes, and plans say `format: 1` in `config.yml`. From 0.3.2, hark stops at
a `format` that it doesn't know: no command shows or changes such a plan, and the hooks let through only what doesn't
change it. `OtherFormat` in `crates/hark-core/src/config.rs` is what tells.

A change goes in the [format](skills/hark/references/format.md), with tests in `crates/hark/tests/newer.rs` for what
isn't known, and in `crates/hark/tests/waits.rs` for the shapes in `requires`. Each shape of a field is also in the
sample plan in `crates/hark/tests/sample`, which `shapes.rs` puts through every command that writes:
`SAMPLE=new cargo test --test shapes` writes again what's kept beside it.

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

## Claims about speed

"Many times faster" makes people doubt it, and they should. So anything said of hark's speed, in the docs, release
notes, or a commit message, is measured and can be measured again:

- **Measure both versions**, on the same machine, with `scripts/speed/measure`. An estimate is never given as a result.
- **Say what was slow, what was changed, and what that costs**: the first run apart from later ones, and any space it
  takes.
- **Show that what it prints is the same**, or say why it isn't.
- **Say what the figure doesn't show**: which plans gain nothing, and what's made up.
- **Add it to [docs/speed.md](docs/speed.md)**, and what it takes to measure it to `scripts/speed`, if that isn't there.

## Pull requests

A pull request is rebased onto `main` with its commits as they are, so each has a message in the form above. Then its
branch is deleted. Nothing is squashed, or merged with a merge commit.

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
   that changed under the notes. It stops before any of that if the tag isn't the version or has no notes, or if a
   test fails.
5. Merge the pull request that it opens, which has the skill use the new version, once its tests pass.

What's published can't be taken back, but the notes on GitHub can be edited there. The tag keeps what it was made with.

## License

hark is under the [Functional Source License, Version 1.1, MIT Future License](LICENSE.md). What you contribute is
under it too.
