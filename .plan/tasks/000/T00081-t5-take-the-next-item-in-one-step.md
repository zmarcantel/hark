---
id: T00081
title: Take the next item in one step
kind: task
status: done
parent: T0007F
labels: [feature, cli, core]
assignees: [zach]
requires:
  - T0007B
  - T0007E
started: 2026-12-26
finished: 2026-12-26
---

# T00081: Take the next item in one step

Agents ask `hark next`, and then start what it says. Between the two, another can start it too: both are told that it worked, and the second takes it from the first without a word. Between worktrees neither sees the other's until it's committed.

**It's only worth having if it can be relied on** between all the worktrees and branches of a clone. If that can't be done, this is dropped.

## Scope

- **`hark next --take`** starts the first item that's ready, for whoever asks, and prints it. With nothing ready it fails, with an exit code of its own. `--label`, `--where`, and `--for` narrow it, as they do for `next`.
- **One wins,** in one checkout, and between worktrees of one clone, whatever branch each is on, and before anything is committed. The rest get the next item.
- **A claim is kept in what a clone's worktrees share,** and not in the plan: it says who has the item, and from which worktree. It isn't pushed.
- **`hark status in-progress`, `hark branch`, and a `Starts:` trailer** make and heed the same claims, or `--take` could give out what somebody started by hand. `next` shows them as started.
- **Starting what someone else has fails,** with who has it, unless it's said to be meant. It's now done without asking.
- **A claim ends** when its item is finished, handed off, or set back to todo, or when its worktree is gone. It doesn't expire. One that nothing has happened to is said to be stale, and can be released.
- **The guide says plainly** that this is for one clone. Two clones can take the same item until one has pushed and the other has fetched. The skill tells agents to use it.

## Out of scope

- Claims between clones, and a server for them.
- Claims that expire: someone who works a day a week hasn't given anything up.

## Notes

git makes a ref only if it isn't there yet, for all worktrees at once. Eight worktrees went for the same one 200 times, and each time one got it. That was git alone, and not hark.

**How it came out.** No claims are kept. Each worktree's own files say what's begun there, so hark reads those: what's changed there since the two parted, committed or not. One lock for the clone, held until the file is written, has worktrees take turns. So a claim ends by itself with its worktree, and none can be stale or left by a program that died. What's finished in another worktree and isn't merged isn't given out again.

It goes by worktree and by person, as agents may all be the same person to git. `--force` starts an item all the same. The terminal UI's status dialog shows who has an item, so someone else's can be started there.

## Done when

- A test has many processes in several worktrees take items at once, over and over: none is given out twice, and none is missed.
- Tests have a claim end in each of those ways, one whose process died while making it, and a worktree that was removed.

## Links

- Requires: [T0007B: Mean one thing by started and ready](T0007B-5c-mean-one-thing-by-started-and-ready.md),
  [T0007E: Hand work off before it's done](T0007E-5j-hand-work-off-before-it-s-done.md)
