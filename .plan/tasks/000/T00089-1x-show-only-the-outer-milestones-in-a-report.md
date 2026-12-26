---
id: T00089
title: Show only the outer milestones in a report
kind: task
status: done
parent: T00073
labels: [feature, cli]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T00089: Show only the outer milestones in a report

`hark report --depth 1` shows only the outer milestones, `--depth 2` those right inside them too, for a plan with more of them than a sponsor wants to read.

## Scope

- What's hidden can't hide trouble: the outer one's row says how many inside it are overdue or likely to be late.
- The sentence at the top still counts every milestone, and says how many are shown.
- Without `--depth`, all are shown.

## Done when

- A late milestone that isn't shown is told of on the row of the one it's in, on the page, in Markdown, and in the JSON.

## Notes

All six at the summit on the report's design asked for this, and all but one wanted every milestone shown by default.
