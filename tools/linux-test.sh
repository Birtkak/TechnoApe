#!/usr/bin/env bash
# The tests a Linux machine without a GPU can run (a cloud session): engine, server and bot; the client and the
# Studio are Windows only. Installs the compiler the repository is built with if it is missing.
#   bash tools/linux-test.sh                               all three crates (4 cores: 6 min of build once, then 19 min)
#   bash tools/linux-test.sh -p server                     any cargo test arguments instead
#   bash tools/linux-test.sh -p engine --lib -- caves::
# Accept a hash from here only for a new world (`tests/same_ground.rs`), never an older map's, nor a perf baseline (docs/decisions/process-gate-and-performance.md, "Sharing the PC").
cd "$(dirname "$0")/.." || exit 1
RUST=1.99.1
rustup run $RUST rustc -V >/dev/null 2>&1 || rustup toolchain install $RUST --profile minimal || exit 1
[ $# = 0 ] && set -- --no-fail-fast -p engine -p server -p bot
exec cargo +$RUST test --locked "$@"
