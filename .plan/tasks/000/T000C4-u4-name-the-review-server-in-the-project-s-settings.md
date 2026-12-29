---
id: T000C4
title: Name the review server in the project's settings
kind: task
status: todo
parent: T000C9
labels: [feature, core]
requires:
  - T000BB
---

# T000C4: Name the review server in the project's settings

Which kind of server a project uses, and where it is, is the same for everyone, so it goes in `.plan/config.yml`.

## Scope

- **The kind and the address.** With the address there, a clone of a mirror still asks the real server.
- **What can be seen only suggests a value:** `.gitreview`, port 29418, or `remote.<name>.review` in git's config.
- **Your own settings for a project come first,** for a fork that's a project of its own.
- **A file that someone committed can't make hark contact a server.** Following is off until you turn it on, and hark
  shows the address and asks before a login is first sent there. It asks again if the address changes.

## The settings

In `.plan/config.yml`:

```yaml
review:
  service: gerrit        # or github
  url: ssh://review.example.com:29418
  repo: acme/parser      # its name there
```

`service` and `repo` mean what they do under `sites`. `format` stays `v0`.

## Done when

- Tests have a mirror, a fork with its own setting, and an address that changes after it was allowed.

## Links

- Requires: [T000BB: Set your own settings for one project](T000BB-1p-set-your-own-settings-for-one-project.md)
