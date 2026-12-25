---
id: T00071
title: Follow the status of what's waited for elsewhere
kind: task
status: todo
parent: T00062
labels: [feature, core]
requires:
  - T00070
---

# T00071: Follow the status of what's waited for elsewhere

An item that waits for a pull request or an issue somewhere else ([T00070](T00070-3e-let-an-item-wait-for-a-pull-request-or-an-issue.md)) says so, but someone has to look whether it's merged. For services that hark knows, it can look.

## To settle first

- **Where the status is kept.** Proposed: beside the store in `.git/hark/`, never in the plan's files, so that looking makes no commits and no merges.
- **What a merged one does.** Proposed: hark says so and offers to end the wait, and the item goes on waiting until that's committed. Otherwise the same commit would be ready in one clone and blocked in another, and CI would need the network.
- **What closed without merging means.** It isn't met: someone has to look.
- **Merged or released.** A library's fix may be of use only once it's released.
- **When it looks, and as whom.** Only when asked, by a command of its own, with the credentials that `gh` and its like already have. No other command goes to the network.
- **Which services.** GitHub first, then another plan of hark's, then GitLab, Forgejo, and Jira. A company's own server is a site in the settings with a `service`, and a site with none has no status that can be looked up.

## Done when

- One command looks up what the plan waits for elsewhere, and says what's merged, closed, or changed since the last time.
- What isn't known or can't be reached says so, and changes nothing.

## Links

- Requires: [T00070: Let an item wait for something at an address](T00070-3e-let-an-item-wait-for-a-pull-request-or-an-issue.md)
