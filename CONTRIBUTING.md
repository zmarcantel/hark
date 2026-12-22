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
work.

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
- Windows builds, and isn't tested. Keep what's only for Unix behind `#[cfg(unix)]`.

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

## License

hark is under the [Functional Source License, Version 1.1, MIT Future License](LICENSE.md). What you contribute is
under it too.
