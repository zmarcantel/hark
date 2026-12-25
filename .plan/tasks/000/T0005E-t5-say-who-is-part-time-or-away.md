---
id: T0005E
title: Say who is part-time or away
kind: task
status: todo
parent: T00050
labels: [feature, core]
---

# T0005E: Say who is part-time or away

Everyone is scheduled as working every day in `work.days`. Someone there two days a week, or away for two, makes the dates wrong.

## Scope

Both are in `.plan/people.yml`, since everyone's dates depend on them:

```yaml
ana:
  name: Ana Silva
  work: {days: [mon, tue], hours_per_day: 6}
  away:
    - 2027-03-01..2027-03-12
    - 2027-05-14
```

- `work` has the same keys as the project's own setting, and what it leaves out is the project's.
- `1d` in an estimate is still the project's day: 8 hours of work takes someone who works 4 a day two days.
- `away` is days, or ranges with both their first and last day in them, always one to a line. It never says why, since the file may be public.
- `hark people edit ana --days mon,tue --hours 6` sets the one, and `hark people away 2027-03-01..2027-03-12 [ana]` adds to the other: for you, if nobody is named.
- Days that are over change no dates, and nothing removes them by itself. Adding some removes that person's that are over, but for the latest, which `hark catchup` ([T00051](T00051-y1-say-what-happened-while-you-were-away.md)) can take as when they left.

Holidays that everyone has aren't part of this.

## Done when

- Nothing is scheduled for someone on a day they're away or don't work, and what's likely late because of it says so.
- In a plan where nobody has either, no date moves.
- It's part of v0.5's format, with [teams](T00057-e0-add-teams-their-file-and-a-field-on-items.md), so that the format is raised only once.
