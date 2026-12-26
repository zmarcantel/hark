---
id: T00086
title: Say where an item came from
kind: task
status: todo
parent: T00062
labels: [feature, core, cli]
---

# T00086: Say where an item came from

Where an item came from isn't said: a bug that somebody reported on GitHub, or something found while doing another item. `require --link` is for what an item waits for, and a link in the text can't be told from any other.

## Scope

- **`source`,** a field for where an item came from: another item, or a link. A link is written as waits have it: `source: [github:acme/screws#1234, T00012]`. There may be several, as when three people report one bug.
- **`hark new "Screws come loose" --source github:acme/screws#1234`,** or `--source T00012`, and a way to change it later. `new --from` takes it too.
- **It's only where it came from:** nothing waits for it, and it isn't a parent.
- **`hark show`** and the terminal UI show it, and open it. On an item that others came from, `show` lists them, which is worked out and not written down.
- **Queries:** `source:T00012`, `source:github:acme/screws#1234`, `source:none`, and `source:any`.
- `hark renumber`, archiving, and merges follow the items it names.
- Two items may have the same source, as when one report becomes two pieces of work, so that's no mistake.
- The change to the format is shown before it's made.

## Out of scope

- Opening, closing, or copying issues elsewhere.

## Notes

It's best designed along with bringing in items from elsewhere, T00082, which would fill it in.

## Done when

- Tests have an item with each kind of source, and with both, through a renumbering and a merge.
