---
id: T00070
title: Let an item wait for a pull request or an issue elsewhere
kind: task
status: todo
parent: T00035
labels: [feature, core, cli]
---

# T00070: Let an item wait for a pull request or an issue elsewhere

"This needs PR 1234 in that library" is a common reason to wait, and it isn't an item, nor quite an event: it's at an address, it has a status of its own that others decide, and there's seldom a date. Today it would be an event with the address in its text, which nothing could follow later.

Proposed, and not agreed yet:

```yaml
requires:
  - T00012
  - link:
      url: https://github.com/acme/parser/pull/1234
      what: streaming support
      expected: 2027-03-03
```

- `url` is what it's known by. It has to be `https`, with no name or password in it.
- `what` and `expected` may be left out. With no day expected, the item has no likely date, as with an event.
- Which service it is follows from the address, so it isn't written.
- It's over when someone says so, as with an event. Following its status is [T00071](T00071-8d-follow-the-status-of-what-s-waited-for-elsewhere.md).

## Done when

- An item can wait for one, from the command line and the terminal UI, and `hark waiting`, `forecast`, and the rest treat it as they do an event.
- It's shown short where the service is known, as `acme/parser#1234`, and can be given so.
- Two branches that change it merge as they do for an event, and the sample plan in the tests has it.
- The format, the skill, and the release notes say how it's written.
