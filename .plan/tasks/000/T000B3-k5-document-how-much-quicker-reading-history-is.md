---
id: T000B3
title: Explain every claim about speed, so that anyone can check it
kind: task
status: done
parent: T00092
labels: [docs]
finished: 2026-12-26
---

# T000B3: Explain every claim about speed, so that anyone can check it

"Many times quicker" makes people doubt it, and rightly. So nothing that hark says of its speed is only said: it's measured, explained, and can be measured again. That goes for the history work of v0.6.1, for what the README already claims, and for every claim after this.

## Done when

- The docs have a page on speed: for each improvement claimed, what was slow, what was changed, and what that costs, such as the first run in a clone and the space that what's kept takes.
- Every time given was measured, the older version's too, on a stated machine and repository, with the first run and later ones apart. None is an estimate.
- What both versions print was compared, on Linux and on vscode, and any difference is explained.
- It says what each figure doesn't show: that Linux's history was converted to use hark, and that small ones gain little.
- The scripts that fetch, convert, time, and compare are in the repository, and the page gives the commands.
- The README's claims are measured by them too, or taken out.
- CONTRIBUTING.md asks the same of any later claim, in release notes and commit messages too.
