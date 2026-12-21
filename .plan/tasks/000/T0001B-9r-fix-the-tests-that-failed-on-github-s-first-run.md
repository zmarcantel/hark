---
id: T0001B
title: Fix the tests that failed on GitHub's first run
kind: task
status: done
parent: T00003
labels: [bug, ci, tests]
assignees: [zach]
started: 2026-12-21
finished: 2026-12-21
---

# T0001B: Fix the tests that failed on GitHub's first run

The first run on GitHub, of `ccf5310`, failed five tests: all five on Linux, and the two about file handles on macOS too.
Each was a mistake in the test, not in hark.

- **Words split in a terminal** (`a_search_to_change_by_is_shown_and_asked_about`): Linux's `script` takes the command
  as one line for a shell, and the helper joined the words without quoting them. It quotes each now.
- **Arguments in the wrong order** (`an_editor_keeps_nobody_waiting`): it had its own call to `script`, which Linux
  refused. It uses the helper now, as every test that needs a terminal should.
- **Enough file handles after all** (`a_file_that_couldnt_be_read_is_tried_again`,
  `a_search_doesnt_keep_what_it_couldnt_read`): they need many files open at once, which was one for each core, and
  GitHub's machines have few. They always read with 16 threads now, whatever the machine.
- **Someone else's settings** (`everything_printed_looks_as_it_did`): GitHub sets `XDG_CONFIG_HOME`, which showed in
  what was printed. The helper clears it for every test.

To see what a machine with few cores would do, run the tests with `RAYON_NUM_THREADS=3`.
