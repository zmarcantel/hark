# Plan

This directory is hark's own plan, kept with hark: what is being built, in what order, and why. Each task, milestone,
and decision is one file in [`tasks/`](tasks/), in hark's format. This page is the reasoning that connects them. It
isn't a list of every item, because hark prints that, worked out from the files:

```
hark list         # milestones in order, each with its items
hark next         # what can start now, and which decisions are owed
hark show T00001  # one item, what it requires, and what it blocks
hark check        # validate after editing
```

## The order, and why

Milestones are versions: each says what has to be true for that version to go out.

**[v0.1](tasks/000/T00001-w2-release-v0-1.md) gets hark to other people.** Nearly all of it is publishing, which can't
be tried until it's done, so it holds no new features. One fault is in it because it loses work: `init`
([T00002](tasks/000/T00002-3o-never-let-init-touch-a-plan-made-while-it-was.md)) could write over a plan made while it
was asking its questions.

**[v0.2](tasks/000/T0000A-6e-release-v0-2.md) is what could wait.** Two audits before v0.1 found small faults and
missing tests, none of which loses anything. What people run into once they use v0.1 goes here too, and may well matter
more.

**[v0.3](tasks/000/T00028-6l-release-v0-3.md) comes after.** It begins with writing down the terminal UI's rules
([T00029](tasks/000/T00029-q9-write-guidelines-for-the-terminal-ui.md)), so that what's added to it later keeps to them.
The rest is what came of trying hark on real work, as four people: someone new, a small team, a coding agent, and a team
of forty. It has the faults they ran into, and the two gaps that most of them did.

**[v0.3.1](tasks/000/T00053-6w-release-v0-3-1.md) lets the format grow.** v0.3.0 refuses a whole plan over one field it
doesn't know, so nothing could be added without everyone upgrading at once. It goes out before v0.4, to be what
people have by the time a plan has teams in it. The schedule that follows who has the work
([T00036](tasks/000/T00036-w4-schedule-work-by-who-does-it.md)) goes with it, since it was on main already.

**[v0.3.2](tasks/000/T00060-f0-release-v0-3-2.md) puts likely dates right.** A milestone that requires work elsewhere is
called on track when it can't be ([T00061](tasks/000/T00061-u8-count-what-a-milestone-requires-in-its-likely.md)). It
goes out by itself, because dates will move, and what v0.4 adds to them has to start from ones that are right. It also
has two faults that v0.4's lists would make common, one of which loses edits in a merge, and it's the first version that
stops at a format it doesn't know.

**[v0.4](tasks/000/T00035-j1-release-v0-4.md) lets work wait for more than another item:** something that has to happen
outside the plan, or a hold, until a day or until someone lifts it. In [its
design](tasks/000/T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md) an entry of `requires` can be an id or a
wait, so plans stay as they are, and nothing has to be migrated. Until 1.0 the format may break, and is then locked.
What's at an address, such as a pull request in another project, can be waited for too
([T00070](tasks/000/T00070-3e-let-an-item-wait-for-a-pull-request-or-an-issue.md)): how it's written comes now, so that
the format needn't change again for hark to follow its status later. It's before teams because work that's on hold still
takes people's time today, which makes every date wrong.

**[v0.5](tasks/000/T00050-9w-release-v0-5.md) is about who does the work.** Teams come first
([T00057](tasks/000/T00057-e0-add-teams-their-file-and-a-field-on-items.md)), to
[a design](tasks/000/T0004F-40-design-teams-and-projects.md) that makes a project only a milestone. How much work each
person has, people who are part-time or away, what one team waits for from another, and catching up after time away
([T00051](tasks/000/T00051-y1-say-what-happened-while-you-were-away.md)), are built on them or go with them.

**[v0.6](tasks/000/T00073-x4-release-v0-6.md) is for more than those who run hark.** It begins with [a
report](tasks/000/T00074-z3-report-where-a-plan-stands-to-people-without.md) for people who won't install it. The rest
is what eight people missed, who tried v0.5 on projects of every size: handing work off, picking up where you left off,
items that start the project's own way, and a check in CI for trailers that did nothing. Before it went out, four
experts read the code and then every test, and what they found that could mislead someone is in it too.

**[v0.6.1](tasks/000/T00092-c5-release-v0-6-1.md) is the rest of what they found.** None of it loses work, and each part
is better changed on its own than in a hurry before a release.

**[v0.7](tasks/000/T0007F-3z-release-v0-7.md)** starts with taking the next item in one step
([T00081](tasks/000/T00081-t5-take-the-next-item-in-one-step.md)): it's worth the most to agents, and is dropped if it
can't be relied on, which is best known early. Then the terminal UI's pages, starting a branch there, `--deep`, and
saying when a clone's hooks are out of date. A command that upgrades hark was dropped, as hark knows only the copy
that's running; so was a record of what was waited for, as handing off keeps one. Late in it a fault turned up that
could stop hark for good ([T000B8](tasks/000/T000B8-h3-never-stop-for-good-while-reading-branches.md)), there since
v0.6: it goes out with this version, which was all but done, and not by itself.

**[v0.8](tasks/000/T000B9-x3-release-v0-8.md) is about seeing what others are doing,** from what a clone already has: who
has started what as of the last fetch, and [whose word
counts](tasks/000/T000BC-27-let-only-people-the-project-knows-hold-up-work.md), since a stranger's branch could hold up
every item. That comes before following the server, which would bring such branches to everyone.

**[v0.9](tasks/000/T000C9-n2-release-v0-9.md) follows the server,** all in one release and straight after v0.8, which was
useful without it. The terminal UI [follows it
live](tasks/000/T00052-8z-follow-the-main-branch-live-in-the-terminal-ui.md), by plain git at first, and last comes
[Gerrit](tasks/000/T000C7-x6-follow-a-project-s-changes-in-gerrit.md) over SSH. Other ways to reach a server are planned
for in [the traits](tasks/000/T000C3-8o-ask-the-clone-and-the-server-through-separate.md) and not built yet.

**[The backlog](tasks/000/T00062-23-backlog.md) is what's wanted and in no version.** Something goes under a release
when it's chosen for it, so that it isn't moved from each release to the next. It's on hold, so that `hark next` offers
only what's in a release; what's chosen moves out from under the hold.
