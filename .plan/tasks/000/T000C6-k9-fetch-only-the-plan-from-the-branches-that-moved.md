---
id: T000C6
title: Fetch only the plan, from the branches that moved
kind: task
status: todo
parent: T000B9
labels: [feature, core]
requires:
  - T000C3
---

# T000C6: Fetch only the plan, from the branches that moved

What following needs from a server is every recent branch's plan, without its history or its other files.

## Design

- **A bare repository of its own under `.git/hark/`,** sharing nothing with the clone. Your branches, `origin/main`, and
  files are never touched.
- **First, the newest commit of every branch,** for its date. Then, for branches with a commit in the last 90 days, the
  commits since then without their files, and the `.plan` folder alone. The limit is the later of `branches.window_days`
  and the day the plan began.
- **After that, `git ls-remote`,** and a fetch of only what moved or is new.
- **What a branch changed** is counted from where it left main: by what was fetched, else by your clone, else from the
  branch's own recent commits, saying so if some may be missing.
- **A rewrite** is an old tip that isn't an ancestor of the new one. On a branch it needs nothing. For main it's said.
- **When something fails:** a branch that's deleted meanwhile is dropped and the rest tried again; there's a time limit;
  and what was fetched before stays, with its age. A host that refuses filters is named, and nothing more is downloaded.

## Measured

On a Mac with git 2.54.0, in seconds, asking for the branches included. Each was run by hand, so these are for the
design and not to be quoted.

| Repository | First | Nothing new | One push | A weekend | A week |
| --- | --- | --- | --- | --- | --- |
| gitlab-org/cli | 2.3 | 0.4 | 1.3 | 1.3 | 1.5 |
| grafana/grafana | 5.8 | 0.8 | 1.5 | 2.7 | 8.8 |
| home-assistant/core | 8.1 | 1.0 | 1.9 | 4.5 | |
| pytorch/pytorch | 39 | 0.9 | 1.8 | 4.0 | 5.7 |
| microsoft/vscode | 47 | 0.9 | 1.9 | | 5.2 |

The 90 days came to 0.1 to 1.5% of the full history's size. GitHub now and then stalled for 20 to 65 s.

## Done when

- Tests against a local server have a push, a new branch, a deleted one, and a rewrite of a branch and of main.
- Large files outside the plan are never downloaded, LFS or not.
- A script in `scripts/speed/` measures the table again.

## Links

- Requires: [T000C3: Ask the clone and the server through separate traits](T000C3-8o-ask-the-clone-and-the-server-through-separate.md)
