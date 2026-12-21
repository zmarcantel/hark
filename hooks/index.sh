#!/bin/sh
# As a Claude Code session starts, in the background: bring the plan's store up to date, so the first
# command doesn't wait for it. The first time, that fetches the skill's copy of hark. Where there's no
# plan, here or above, nothing of hark's runs. It says nothing, since what it said would go to Claude.
#
# Only what's built into the shell is used to look: with `.` in PATH, a cloned repository's own
# `dirname` would be run. The skill's script cleans PATH itself.
here=${0%/*}
dir=$(pwd -P)
while [ ! -d "$dir/.plan" ]; do
  [ -n "$dir" ] && [ "$dir" != / ] || exit 0
  dir=${dir%/*}
done
"$here/../skills/hark/scripts/hark" index --quiet >/dev/null 2>&1
exit 0
