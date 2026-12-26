set positional-arguments

check: lint doctest test

##------------------------------------------------------------------------------
## testing
##------------------------------------------------------------------------------

[arg("no-capture", long, short='V', value="--no-capture")]
[arg("release", long, short='R', value="--release")]
[arg("with-long", long, value="all")]
test release="" with-long="default" no-capture="--failure-output=final":
    cargo nextest run --workspace \
        --no-fail-fast {{ release }} \
        --run-ignored {{ with-long }} \
        {{ no-capture }}

doctest:
    cargo test --workspace --doc

# Vim's keys in the editor against vim itself. PROPTEST_RNG_SEED=n runs one lot again, and PROPTEST_CASES=n sets
# how many there are.
vim:
    cargo test --package hark-tasks-tui --lib it_does_what_vim_does

# Redraw the TUI's snapshots after a change to how it looks, then read the diff.
looks:
    LOOKS=new cargo test --package hark-tasks --test looks

# Write the guide's tables of settings and keys again, from what the program says of them.
guide:
    GUIDE=new cargo test --package hark-tasks --test documents

##------------------------------------------------------------------------------
## linting
##------------------------------------------------------------------------------

lint *args:
    cargo fmt --check
    cargo clippy --workspace --all-targets --all-features {{ args }}

fmt:
    cargo fmt

##------------------------------------------------------------------------------
## releasing: see .github/workflows/release.yml
##------------------------------------------------------------------------------

# Write THIRD-PARTY-LICENSES.md again, after a dependency changes: needs cargo-about, as scripts/notices says.
notices:
    scripts/notices

# Set the version everywhere it's written, as in `just version 0.2.0`.
version new:
    scripts/set-version {{ new }}
    cargo check --workspace

# Tag the release that's committed, with its notes from a file, as in `just tag notes.md`. It pushes nothing.
tag notes:
    scripts/tag-release {{ notes }}

##------------------------------------------------------------------------------
## the README's pictures
##------------------------------------------------------------------------------

# Every picture in the README, from a made-up project: needs python3, rsvg-convert, ffmpeg, and a Mac with its developer tools.
media:
    cargo xtask media

##------------------------------------------------------------------------------
## benchmarks
##------------------------------------------------------------------------------

# How long the core's work takes on plans of 1,000 and 10,000 items, and what changed since the last run.
bench *filter:
    cargo bench --package hark-tasks-core -- {{ filter }}
