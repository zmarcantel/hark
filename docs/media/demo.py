"""Driftwood: a made-up project with a lived-in plan, for hark's screenshots and recordings.

    python3 docs/media/demo.py DIRECTORY

HARK names the program to run, by default the debug build: `cargo build` first.

Makes DIRECTORY a git repository holding a plan for a self-hosted podcast player: milestones done,
under way and ahead; work in progress, ready, blocked and stale; decisions owed; estimates, due
dates and people; and a history of commits whose trailers name the items they finished. Dates are
counted back from today, so the plan always looks current, and everything else is fixed.
"""

from __future__ import annotations

import datetime as dt
import os
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

HARK = os.environ.get("HARK") or str(Path(__file__).resolve().parents[2] / "target" / "debug" / "hark")
TODAY = dt.date.today()

PEOPLE = {
    "ana": ("Ana Ruiz", "ana@driftwood.example"),
    "ben": ("Ben Okafor", "ben@driftwood.example"),
    "chi": ("Chi Nguyen", "chi@driftwood.example"),
}


def ago(days: int) -> dt.date:
    return TODAY - dt.timedelta(days=days)


def ahead(days: int) -> dt.date:
    return TODAY + dt.timedelta(days=days)


@dataclass
class Item:
    id: str
    title: str
    kind: str = "task"
    status: str = "todo"
    parent: str | None = None
    requires: list[str] = field(default_factory=list)
    labels: list[str] = field(default_factory=list)
    estimate: str | None = None
    due: dt.date | None = None
    started: dt.date | None = None
    finished: dt.date | None = None
    owner: str | None = None
    assignees: list[str] = field(default_factory=list)
    watchers: list[str] = field(default_factory=list)
    body: str = ""
    design: str | None = None  # a section of docs/design.md this item builds

    @property
    def file(self) -> str:
        slug = "".join(c if c.isalnum() else "-" for c in self.title.lower()).strip("-")
        while "--" in slug:
            slug = slug.replace("--", "-")
        return f"{self.id}-{slug[:40].rstrip('-')}.md"


ITEMS = [
    # -- M1: done ---------------------------------------------------------------------------------
    Item("T00001", "Feeds you can trust", "milestone", "done", labels=["feeds"], started=ago(60), finished=ago(29),
         body="Every feed Driftwood follows is fetched on time, parsed whatever dialect it speaks, and stored once."),
    Item("T00002", "Parse RSS 2.0 and Atom", status="done", parent="T00001", labels=["feeds"], estimate="{total: 3d}",
         started=ago(58), finished=ago(52), owner="ben", assignees=["ben"], design="feeds",
         body="One parser for both dialects, tolerant of the usual mistakes: missing GUIDs, relative enclosure URLs,\n"
              "dates in five formats."),
    Item("T00003", "Poll feeds with backoff", status="done", parent="T00001", requires=["T00002"], labels=["feeds"],
         estimate="{total: 2d}", started=ago(50), finished=ago(41), owner="ben", assignees=["ben"], design="feeds",
         body="Poll each feed on its own schedule, honor `ETag` and `Last-Modified`, and back off a host that fails."),
    Item("T00004", "Store episodes in SQLite", status="done", parent="T00001", requires=["T00002"],
         labels=["feeds", "storage"], estimate="{total: 2d}", started=ago(40), finished=ago(29),
         owner="chi", assignees=["chi"], design="storage",
         body="Episodes keyed by feed and GUID, so a republished feed doesn't duplicate its back catalog."),
    # -- M2: under way ----------------------------------------------------------------------------
    Item("T00005", "Listen offline", "milestone", "in-progress", labels=["offline"], due=ahead(18), started=ago(26),
         owner="ana", watchers=["ben"],
         body="Episodes download in the background and play with no network: on a plane, in a tunnel, on a hike.\n\n"
              "## Done when\n\n- A subscribed show's new episodes are on the phone before the commute.\n"
              "- Playback position survives switching devices offline."),
    Item("T00006", "Download queue with retries", status="in-progress", parent="T00005", labels=["offline"],
         estimate="{total: 3d, remaining: 1d}", started=ago(6), owner="ana", assignees=["ana"], design="downloads",
         body="A persistent queue that survives restarts, retries with jitter, and never downloads an episode twice.\n\n"
              "## Notes\n\n@ben's backoff from T00003 is reused for hosts that rate-limit."),
    Item("T00007", "Resume partial downloads", parent="T00005", requires=["T00006"], labels=["offline"],
         estimate="{total: 2d}", owner="ben", assignees=["ben"], design="downloads",
         body="Use HTTP range requests to pick up where a download stopped; fall back to starting over when a host\n"
              "ignores them."),
    Item("T00008", "Storage quota and cleanup", parent="T00005", requires=["T00006", "T00009"],
         labels=["offline", "storage"], estimate="{total: 1d4h}", assignees=["chi"], design="storage",
         body="Keep downloads under the quota the listener sets; delete played episodes oldest first."),
    Item("T00009", "Where do downloads live on mobile?", "decision", parent="T00005", labels=["offline", "mobile"],
         owner="ana", watchers=["chi"],
         body="## Options\n\n- **App storage.** Private and cleaned up on uninstall, but invisible to the user.\n"
              "- **Shared media folder.** Visible and portable, but other apps can delete files under us.\n\n"
              "## Recommendation\n\nApp storage, with an export action."),
    Item("T0000A", "Sync playback position offline", status="in-progress", parent="T00005", labels=["offline", "sync"],
         estimate="{total: 4d, remaining: 3d}", started=ago(25), owner="chi", assignees=["chi"], design="sync",
         body="Record positions locally and merge them when the device is back online: the latest listen wins."),
    Item("T0000B", "Feed fetches time out on slow hosts", status="todo", parent="T00005", labels=["feeds", "bug"],
         estimate="{total: 4h}", due=ago(2), assignees=["ben"],
         body="Some hosts take 40 seconds to answer. Raise the timeout for feeds known to be slow, and say so in the log."),
    # -- M3: the phone app ------------------------------------------------------------------------
    Item("T0000C", "Phone app", "milestone", labels=["mobile"], due=ahead(55), owner="chi",
         body="Driftwood on a phone: everything the web player does, plus lock-screen and car controls."),
    Item("T0000D", "Which framework for the phone app?", "decision", "done", parent="T0000C", labels=["mobile"],
         started=ago(20), finished=ago(12), owner="chi",
         body="## Outcome\n\nA native shell around the shared web player: one codebase for the UI, native audio."),
    # A task broken down, and a piece of that broken down again: the plan's deepest branch.
    Item("T0000E", "Player screen", parent="T0000C", requires=["T0000D"], labels=["mobile"],
         owner="chi", assignees=["chi"], design="player",
         body="What a listener looks at most. Broken into pieces that can each ship alone."),
    Item("T00016", "Playback controls", parent="T0000E", labels=["mobile"], estimate="{total: 1d}",
         assignees=["chi"], design="player"),
    Item("T00017", "Chapters", parent="T0000E", labels=["mobile"], assignees=["ben"], design="player",
         body="Shows that mark their chapters get them on the scrubber."),
    Item("T00018", "Read chapter marks from the feed", parent="T00017", labels=["feeds"], estimate="{total: 1d}",
         assignees=["ben"], design="feeds"),
    Item("T00019", "Show them on the scrubber", parent="T00017", requires=["T00018"], labels=["mobile"],
         estimate="{total: 2d}", assignees=["ben"], design="player"),
    Item("T0000F", "Lock-screen and headphone controls", parent="T0000C", requires=["T0000E"], labels=["mobile"],
         estimate="{total: 2d}", design="player"),
    Item("T00010", "Car mode", parent="T0000C", requires=["T0000E"], labels=["mobile"], estimate="{total: 3d}",
         design="player"),
    Item("T00011", "Ship to the app stores", parent="T0000C", requires=["T0000F", "T00010", "T00012"],
         labels=["mobile", "release"], estimate="{total: 2d}", owner="ana"),
    Item("T00012", "Do we need an account to sync?", "decision", parent="T0000C", labels=["mobile", "sync"],
         owner="ana", watchers=["ben", "chi"],
         body="Syncing between devices needs to know they belong to one listener. An account is the obvious answer,\n"
              "and the one self-hosters like least.\n\n## Options\n\n- **Accounts.**\n- **Pairing codes** between devices.\n"
              "- **Your own server** as the identity: whoever can log in to it."),
    # -- M4: further out --------------------------------------------------------------------------
    Item("T00013", "Smart playlists", "milestone", labels=["playlists"],
         body="Playlists that fill themselves from rules: unplayed episodes under 30 minutes, everything from one show\n"
              "this week. Not broken down yet."),
    Item("T00014", "Which rules ship first?", "decision", parent="T00013", labels=["playlists"], owner="ben"),
    Item("T00015", "Transcripts and search", "milestone", labels=["search"],
         body="Search inside episodes, from transcripts the server makes on its own hardware. Not broken down yet."),
]

DESIGN = """# Driftwood design

## Feeds

Feeds are polled, never pushed: a self-hosted server can't count on anyone calling it.

## Storage

One SQLite database per server.

## Downloads

A download is a row in a queue, so a restart loses nothing.

## Sync

Each device keeps its own log of listens and merges the others' when it can.

## Player

The web player is the only player; phones wrap it.

## Sharing

Clips and public profiles: not designed yet.
"""

README = """# Plan

Driftwood's plan: one file per task, milestone and decision in [`tasks/`](tasks/), in hark's format.
`hark next` says what can start now; this page says why the order is what it is.

**Feeds first** ([T00001](tasks/000/T00001-feeds-you-can-trust.md)). Nothing else matters if episodes don't arrive.

**Then offline** ([T00005](tasks/000/T00005-listen-offline.md)), because it's why people move off hosted players.

**Then the phone app** ([T0000C](tasks/000/T0000C-phone-app.md)), which needs offline to be worth installing.
"""

# The history: (days ago, author, message, files it touches beside the plan).
COMMITS = [
    (58, "ben", "Feed parser for RSS 2.0 and Atom", ["src/feeds/parse.py"]),
    (52, "ben", "Handle relative enclosure URLs\n\nFixes: T00002", ["src/feeds/parse.py"]),
    (41, "ben", "Poll feeds on their own schedules, with backoff\n\nFixes: T00003", ["src/feeds/poll.py"]),
    (29, "chi", "Episode store\n\nFixes: T00004", ["src/store/episodes.py"]),
    (23, "chi", "Record listens locally\n\nRefs: T0000A", ["src/sync/listens.py"]),
    (12, "chi", "Native shell around the web player\n\nFixes: T0000D", ["mobile/README.md"]),
    (6, "ana", "Persistent download queue\n\nStarts: T00006", ["src/downloads/queue.py"]),
    (1, "ana", "Retry downloads with jitter\n\nRefs: T00006", ["src/downloads/queue.py"]),
]
# Releases: the commit made that many days ago is tagged.
TAGS = {58: "v0.2", 52: "v0.3"}


def as_of(item: Item, day: dt.date) -> tuple[str, dt.date | None, dt.date | None]:
    """The item's status, started and finished dates on `day`: where it had got to by then."""
    if item.finished and item.finished <= day:
        return item.status, item.started, item.finished
    if item.started and item.started <= day:
        return "in-progress", item.started, None
    return "todo", None, None


def frontmatter(item: Item, day: dt.date) -> str:
    status, started, finished = as_of(item, day)
    lines = [f"id: {item.id}", f"title: {item.title}", f"kind: {item.kind}", f"status: {status}"]
    if item.parent:
        lines.append(f"parent: {item.parent}")
    if item.requires:
        lines += ["requires:", *(f"  - {id}" for id in item.requires)]
    if item.labels:
        lines.append(f"labels: [{', '.join(item.labels)}]")
    if item.estimate:
        lines.append(f"estimate: {item.estimate}")
    for name, value in (("due", item.due), ("started", started), ("finished", finished), ("owner", item.owner)):
        if value:
            lines.append(f"{name}: {value}")
    for name in ("assignees", "watchers"):
        if getattr(item, name):
            lines.append(f"{name}: [{', '.join(getattr(item, name))}]")
    return "\n".join(lines)


def write_plan(repo: Path, day: dt.date) -> None:
    """Every item's file as it stood on `day`; and, the first time, the plan's other files."""
    by_id = {item.id: item for item in ITEMS}
    tasks = repo / ".plan" / "tasks" / "000"
    tasks.mkdir(parents=True, exist_ok=True)
    for item in ITEMS:
        links = [f"[{r}: {by_id[r].title}]({by_id[r].file})" for r in item.requires]
        extra = []
        if links:
            extra.append(f"- Requires: {', '.join(links)}")
        if item.design:
            extra.append(f"- Design: [{item.design.title()}](../../../docs/design.md#{item.design})")
        text = f"---\n{frontmatter(item, day)}\n---\n\n# {item.id}: {item.title}\n"
        if item.body:
            text += f"\n{item.body}\n"
        if extra:
            text += "\n## Links\n\n" + "\n".join(extra) + "\n"
        (tasks / item.file).write_text(text)
    if not (repo / "docs").exists():
        (repo / ".plan" / "README.md").write_text(README)
        (repo / ".plan" / "people.yml").write_text(
            "".join(f"{h}:\n  name: {name}\n  emails: [{email}]\n" for h, (name, email) in PEOPLE.items()))
        (repo / "docs").mkdir()
        (repo / "docs" / "design.md").write_text(DESIGN)


def git(repo: Path, *args: str, who: str = "ana", when: dt.date | None = None) -> None:
    name, email = PEOPLE[who]
    stamp = f"{when or TODAY}T10:00:00"
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")} | {
        "GIT_AUTHOR_NAME": name, "GIT_AUTHOR_EMAIL": email, "GIT_COMMITTER_NAME": name,
        "GIT_COMMITTER_EMAIL": email, "GIT_AUTHOR_DATE": stamp, "GIT_COMMITTER_DATE": stamp,
    }
    subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True, env=env)


def main() -> int:
    repo = Path(sys.argv[1]).resolve()
    repo.mkdir(parents=True, exist_ok=False)
    git(repo, "init", "-q", "-b", "main")
    git(repo, "config", "user.name", PEOPLE["ana"][0])
    git(repo, "config", "user.email", PEOPLE["ana"][1])
    subprocess.run([HARK, "init", "--prefix", "T", "--no-hooks", "--no-me"], cwd=repo, check=True,
                   capture_output=True, stdin=subprocess.DEVNULL)
    (repo / "README.md").write_text("# Driftwood\n\nA self-hosted podcast player.\n")
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "Driftwood", when=ago(60))
    write_plan(repo, ago(59))
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "The plan", when=ago(59))
    # Then day by day: each commit carries the plan as it stood that day, as the git hooks make a
    # commit's trailers land in it; a day when work started with no commit gets a plan-only commit,
    # as `hark status` would make, by whoever owns the work.
    commits = {days: (who, message, files) for days, who, message, files in COMMITS}
    started = {(TODAY - item.started).days: item for item in ITEMS if item.started and item.started > ago(59)}
    for days in sorted(commits.keys() | started.keys(), reverse=True):
        if days in commits:
            who, message, files = commits[days]
        else:
            item = started[days]
            who = item.owner or (item.assignees or ["ana"])[0]
            message, files = f"Start {item.id}: {item.title}", []
        for name in files:
            path = repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("a") as f:
                f.write(f"# {message.splitlines()[0]}\n")
        write_plan(repo, ago(days))
        git(repo, "add", "-A")
        git(repo, "commit", "-q", "-m", message, who=who, when=ago(days))
        if days in TAGS:
            git(repo, "tag", TAGS[days], who=who, when=ago(days))
    return 0


if __name__ == "__main__":
    sys.exit(main())
