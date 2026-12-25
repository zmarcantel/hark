---
id: T00070
title: Let an item wait for something at an address
kind: task
status: done
parent: T00035
labels: [feature, core, cli]
assignees: [zach]
started: 2026-12-24
finished: 2026-12-24
---

# T00070: Let an item wait for something at an address

"This needs PR 1234 in that library" is a common reason to wait, and so is a parcel that's on its way or a permit that's applied for. None of them is an item, nor quite an event: each is at an address, and has a status of its own that others decide. Today it would be an event with the address in its text, which nothing could follow later.

## How it's written

```yaml
requires:
  - T00012
  - link:
      url: https://www.ups.com/track?tracknum=1Z999AA10123456784
      what: "the new boards"
      expected: 2027-01-08
```

- `url` is what it's known by, and always the whole address, so that no setting changes what a file means. It has to be `https`, with no name or password in it.
- `what` and `expected` may be left out. With no day expected, the item has no likely date, as with an event.
- It's over when someone says so, as with an event. Following its status is [T00071](T00071-8d-follow-the-status-of-what-s-waited-for-elsewhere.md).

## How it's typed and shown

`ups:1Z999AA10123456784`, by sites that `.plan/config.yml` names:

```yaml
sites:
  ups:                  # ups:1Z999AA10123456784
    url: https://www.ups.com/track?tracknum={parcel}
  permits:              # permits:ca/oakland#B-2291
    url: https://permits.example.gov/{state}/{city}/applications/{permit}
    shorthand: "{state}/{city}#{permit}"
  forge:                # forge:acme/parser#pr/12
    url:
      issue: https://forge.example.com/{repo}/issues/{number}
      pr: https://forge.example.com/{repo}/pulls/{number}
  work:                 # work:acme/parser#12
    service: github
    url: https://github.example.com
  parser:               # parser:1234
    service: github
    repo: acme/parser
default_site: parser    # so 1234 alone will do
```

- The names in braces are the project's own. One may be in an address more than once, with the same value each time.
- `shorthand` says how the values are typed: every name once, with `/`, `#`, or `:` between them. Not `?`, which zsh takes for a pattern. A value can't contain a separator that touches it there. With no `shorthand`, one value is all that's typed, and two have `#` between them, in the address's order; three or more need one.
- With several kinds of address, the kind goes just before the last value.
- `service` is what a site runs, which gives its addresses: `github`, `gitlab`, `forgejo`, or `jira`. The sites `github`, `gitlab`, and `codeberg` are always there.
- GitHub and Forgejo number issues and pull requests together, so a number alone will do, and `/pull/12` and `/issues/12` are one link. GitLab doesn't, so it has to be told which.
- An address is shown short only if what's shown would be read back as that very address.

## Done when

- An item can wait for one, from the command line and the terminal UI, and `hark waiting`, `forecast`, and the rest treat it as they do an event.
- It can be typed short or whole, and is shown short where a site has it. `hark show` and JSON give the whole address.
- Two branches that change it merge as they do for an event, and the sample plan in the tests has it.
- The format, the skill, and the guide say how it's written. The release notes will too, with [v0.4](T00035-j1-release-v0-4.md).
