# Plan

This directory is hark's own plan, kept with hark: what is being built, in what order, and why. Each task, milestone, and decision is
one file in [`tasks/`](tasks/), in hark's format. This page is the reasoning that connects them. It isn't a list of
every item, because hark prints that, worked out from the files:

```
hark list         # milestones in order, each with its items
hark next         # what can start now, and which decisions are owed
hark show T00001  # one item, what it requires, and what it blocks
hark check        # validate after editing
```

## The order, and why

Milestones are versions: each says what has to be true for that version to go out.

**[v0.1](tasks/000/T00001-w2-release-v0-1.md) gets hark to other people.** Nearly all of it is publishing, which can't be tried until it's
done, so it holds no new features. One fault is in it because it loses work: `init`
([T00002](tasks/000/T00002-3o-never-let-init-touch-a-plan-made-while-it-was.md)) could write over a plan made while it was
asking its questions.

**[v0.2](tasks/000/T0000A-6e-release-v0-2.md) is what could wait.** Two audits before v0.1 found small faults and missing tests, none of which
loses anything. What people run into once they use v0.1 goes here too, and may well matter more.

**[v0.3](tasks/000/T00028-6l-release-v0-3.md) comes after.** It begins with writing down the terminal UI's rules
([T00029](tasks/000/T00029-q9-write-guidelines-for-the-terminal-ui.md)), so that what's added to it later keeps to them.
The rest is what came of trying hark on real work, as four people: someone new, a small team, a coding agent, and a team
of forty. It has the faults they ran into, and the two gaps that most of them did.

**[v0.4](tasks/000/T00035-j1-release-v0-4.md) is about who does the work.** The schedule follows who has it now
([T00036](tasks/000/T00036-w4-schedule-work-by-who-does-it.md)). Teams and projects come next, and need a design first
([T0004F](tasks/000/T0004F-40-design-teams-and-projects.md)): how much work each person has, and catching up after time
away ([T00051](tasks/000/T00051-y1-say-what-happened-while-you-were-away.md)), wait for it.

**[v0.5](tasks/000/T00050-9w-release-v0-5.md) follows the main branch live,** without pulling
([T00052](tasks/000/T00052-8z-follow-the-main-branch-live-in-the-terminal-ui.md)).
