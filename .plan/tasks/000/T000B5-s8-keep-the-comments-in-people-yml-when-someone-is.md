---
id: T000B5
title: Keep the comments in people.yml when someone is changed
kind: task
status: done
parent: T00092
labels: [bug, files]
finished: 2026-12-26
---

# T000B5: Keep the comments in people.yml when someone is changed

Changing anything about someone, even their handle, wrote their name, emails, and username again, so what was said beside those went, and lists were laid out another way. Someone renamed in a team that's written in braces had the whole team written again.

Found by trying every command on the sample plan, for T000AA.

## Done when

- Only the lines of what changed are written again, and what's said beside the rest stays.
