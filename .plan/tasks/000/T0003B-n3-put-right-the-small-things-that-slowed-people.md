---
id: T0003B
title: Put right the small things that slowed people down
kind: task
status: done
parent: T00028
labels: [cli, feature]
assignees: [zach]
started: 2026-12-22
finished: 2026-12-22
---

# T0003B: Put right the small things that slowed people down

From trying hark on real work:

- `move`, `require`, and `title` take what to set and the items in another order than `assign` and `owner`.
- `label swap`, for a label that's in no group, only adds it, and doesn't say that nothing was taken out.
- `since` and `review` show an item that was renumbered as one removed and another added.
- The skill doesn't say how to commit when the hooks aren't installed, or that trailers then do nothing.
- In the terminal UI, `n` on the page of an item just made puts the next one under it, where one beside it was meant.

## Done when

- Each is put right, with a test where it's code, or dropped with a reason here.

## Notes

- `move --to` and `require --on` stay as they are. They take items in either order already, since the other item is
  named by its option; two ids side by side wouldn't say which is which, and a wrong guess would change the wrong one.
  Leaving the option out says how it's written. `title` takes either order now.
- `since` and `review` did follow an item to a higher id, which is all a merge gives. It was one renumbered by hand to
  a lower id that they lost.
