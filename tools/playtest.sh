#!/usr/bin/env bash
# Builds for the developer to double-click (ADR 0023; the Studio beside it as TechnoApeStudio.exe, ADR 0046):
# `bash tools/playtest.sh build` copies a `play`-profile build (release without fat LTO: links in a fraction of the
# time; benchmarks keep using `release`) to
# build/TechnoApe.exe, the newest one; `bash tools/playtest.sh` (or `playtest`) to playtest/TechnoApe.exe, the one
# handed over to play-test, which changes only then. Started without arguments either opens the title menu with
# the repository's saves/ and bugs/. target/ stays Claude's own.
set -euo pipefail
cd "$(dirname "$0")/.."
to="${1:-playtest}"
[[ "$to" == build || "$to" == playtest ]] || { echo "usage: tools/playtest.sh [build|playtest]" >&2; exit 2; }
export PATH="$HOME/Tools/rust/cargo/bin:$PATH" CARGO_HOME="$HOME/Tools/rust/cargo" RUSTUP_HOME="$HOME/Tools/rust/rustup"
source tools/dlss.sh
cargo build --profile play "${DLSS[@]}"
mkdir -p "$to"
cp target/play/technoape.exe "$to/TechnoApe.exe" || { echo "$to/TechnoApe.exe is in use: close the game first" >&2; exit 1; }
dlss_beside "$to"
cp crates/ffx/LICENSE.MIT "$to/FSR3-LICENSE.txt"
# the symbols beside it: a crash's backtrace (bugs/<UTC>-crash/) names its functions with them (the play profile
# keeps no line tables)
cp target/play/technoape.pdb "$to/technoape.pdb" || true
cp target/play/technoape-studio.exe "$to/TechnoApeStudio.exe" || { echo "$to/TechnoApeStudio.exe is in use: close the Studio first" >&2; exit 1; }
# its shaders compiled now, off-screen, so the first double-click does not wait a minute for them (cache/, ADR 0260; some
# 15 s when no shader changed)
timeout 300 "$to/TechnoApe.exe" run=stand quick=1 planet=768 seed=1 save=0 >/dev/null 2>&1 || echo "its shaders were not compiled ahead: the first start does it" >&2
echo "$to/TechnoApe.exe ($(git rev-parse --short HEAD)$(git diff --quiet HEAD -- || echo '+changes'))"
