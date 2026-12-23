---
id: T00020
title: Ship the notices of the libraries hark is built from
kind: task
status: done
parent: T00001
labels: [release, chore]
assignees: [zach]
started: 2026-12-21
finished: 2026-12-21
---

# T00020: Ship the notices of the libraries hark is built from

The `hark` program has other people's libraries compiled into it, and most of their licenses (MIT, ISC, Unicode-3.0, and
others) ask that their notices come with it. A wheel has hark's own license and none of theirs. The crates are only
hark's source, so they need nothing.

[`cargo-about`](https://github.com/EmbarkStudios/cargo-about) writes such a file from `Cargo.lock`.

## Done when

- Every wheel holds the notices of all that's compiled into it, for its own platform or for them all.
- The file is made from `Cargo.lock`, and CI fails if a library was added or changed and it wasn't made again.
- A library under a license that hark can't ship with fails CI too, by a list of those that are fine.
