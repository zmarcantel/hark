---
id: T000C3
title: Ask the clone and the server through separate traits
kind: task
status: todo
parent: T000B9
labels: [feature, core]
---

# T000C3: Ask the clone and the server through separate traits

`History` answers from the clone and never uses the network. What others have under way on a server is another question,
and servers are asked in different ways.

## Design

- **`LocalHistory` is today's trait.** Nearly all of it only makes sense in a clone.
- **`GlobalHistory` is small, and answers one question:** what's under way elsewhere? It reads what was last fetched, so
  no command waits for the network. Something separate does the fetching.
- **`History` holds both** and joins what they say is under way. A branch that both know counts once, the newer of the
  two, with where it came from and how old it is.
- **What is asked is kept apart from how it's carried.** A handler knows a way of working: branches, or Gerrit's
  changes. A transport carries what it asks. At first there's one for each: branches by plain git, and Gerrit by its
  commands over SSH. `gh`, and Gerrit over HTTPS, can then be added without changing a handler or anything that calls
  it.

## Out of scope

- The transports that come later.

## Done when

- Everything prints as before, with nothing fetched.
- Tests put a made-up handler and transport behind the trait, with one branch that both sides know.
