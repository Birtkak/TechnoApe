#!/usr/bin/env bash
# Claude Code Stop hook (.claude/settings.json): a session that edited code under crates/ may not end its
# turn while `cargo test` fails for the crates changed since the last pass and those that depend on them.
# Exit 2 sends the failures back to the session; exit 0 lets it stop.
# It stays out of the way of sessions that only wrote docs, of a running benchmark or build, and of a tree that
# already passed. Self-test: bash tools/stop-check.sh selftest
cd "$(dirname "$0")/.." || exit 0
# (a cloud session's Linux machine has its Rust in the usual place)
[ -d "$HOME/Tools/rust" ] && export PATH="$HOME/Tools/rust/cargo/bin:$PATH" CARGO_HOME="${CARGO_HOME:-$HOME/Tools/rust/cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/Tools/rust/rustup}"

# 0 = run the tests, 1 = skip. $1 is the hook's JSON input.
wanted() {
  # already sent back once this turn: never loop
  echo "$1" | grep -Eq '"stop_hook_active": *true' && return 1
  # only a session whose own transcript shows an edit under crates/ (the checkout is shared)
  local t
  t=$(echo "$1" | sed -n 's/.*"transcript_path": *"\([^"]*\)".*/\1/p' | sed 's/\\\\/\//g')
  [ -f "$t" ] && grep -Eq '"name":"(Edit|Write|MultiEdit)","input":\{"file_path":"[^"]*crates[/\\]' "$t" || return 1
  return 0
}

# Changed paths on stdin -> cargo test's crate arguments: each changed crate and every crate that depends on
# it (a `path = "../<crate>"` in its Cargo.toml, transitively); the root manifests -> the whole workspace.
pick() {
  local files sel prev c
  files=$(cat)
  echo "$files" | grep -Eq '^Cargo\.(toml|lock)$' && { echo --workspace; return; }
  sel=$(echo "$files" | sed -n 's#^crates/\([^/]*\)/.*#\1#p' | sort -u)
  while [ "$sel" != "$prev" ]; do
    prev=$sel
    for c in $prev; do sel+=$'\n'$(grep -l "path *= *\"\.\./$c\"" crates/*/Cargo.toml | cut -d/ -f2); done
    sel=$(echo "$sel" | grep . | sort -u)
  done
  echo $(for c in $sel; do echo "-p $c"; done)
}

# cargo test's crate arguments -> those a Linux machine can build: not the client and the Studio (Windows only)
on_linux() { sed -E 's/--workspace/-p bot -p engine -p server/; s/-p (client|studio|ffx)( |$)//g; s/ +$//'; }

# A process list on stdin (tasklist's or ps's) -> 0 when a build or test run is already going: another session's
# or an agent's cargo. Running beside it only ran this check out of its time and named tests that had not failed.
busy() { grep -Eqi '(^|[/\\ ])(cargo|rustc)(\.exe)?( |$)'; }

if [ "$1" = selftest ]; then
  printf 'explorer.exe  1 Console\nrustc.exe  2 Console\n' | busy || { echo "FAIL: a running rustc was not seen"; exit 1; }
  printf 'explorer.exe  1 Console\ncargo-fmt-helper  3\n' | busy && { echo "FAIL: an idle PC was called busy"; exit 1; }
  d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
  echo '{"type":"tool_use","name":"Edit","input":{"file_path":"C:\\\\x\\\\crates\\\\engine\\\\src\\\\mesh.rs"}}' >"$d/code.jsonl"
  echo '{"type":"tool_use","name":"Edit","input":{"file_path":"C:\\\\x\\\\docs\\\\a.md","content":"about crates/engine"}}' >"$d/docs.jsonl"
  wanted "{\"transcript_path\":\"$d/code.jsonl\",\"stop_hook_active\":false}" || { echo "FAIL: a code session was skipped"; exit 1; }
  wanted "{\"transcript_path\":\"$d/docs.jsonl\",\"stop_hook_active\":false}" && { echo "FAIL: a docs session was checked"; exit 1; }
  wanted "{\"transcript_path\":\"$d/code.jsonl\",\"stop_hook_active\":true}" && { echo "FAIL: it would loop"; exit 1; }
  # $1 the changed paths, $2 the cargo test arguments they must pick
  sel() { local got; got=$(printf '%s\n' "$1" | pick); [ "$got" = "$2" ] || { echo "FAIL: '$1' picked '$got', not '$2'"; exit 1; }; echo "picks '$2' for '$1'"; }
  sel "crates/studio/src/main.rs" "-p studio"
  sel "crates/engine/src/mesh.rs" "-p bot -p client -p engine -p server -p studio"
  sel "crates/server/src/lib.rs" "-p bot -p client -p server -p studio"
  sel "Cargo.lock" "--workspace"
  sel "" ""
  lin() { local got; got=$(echo "$1" | on_linux); [ "$got" = "$2" ] || { echo "FAIL: on Linux '$1' became '$got', not '$2'"; exit 1; }; echo "on Linux '$2' for '$1'"; }
  lin "-p bot -p client -p engine -p server -p studio" "-p bot -p engine -p server"
  lin "--workspace" "-p bot -p engine -p server"
  lin "-p client -p studio" ""
  echo "selftest ok"; exit 0
fi

wanted "$(cat)" || exit 0
# compiling would spoil a running benchmark's numbers (tools/bench.sh, tools/check.sh hold out/.lock)
[ -d out/.lock ] && exit 0

# the same code as the last pass needs no second run
sum=$({ git rev-parse HEAD:crates; git diff HEAD -- crates Cargo.toml Cargo.lock; git ls-files -o --exclude-standard -z crates | xargs -0 -r cat; } 2>/dev/null | sha1sum | cut -d' ' -f1)
stamp=target/.stop-check-ok
[ "$(head -1 $stamp 2>/dev/null)" = "$sum" ] && exit 0

# only the crates changed since the last pass (its commit is the stamp's second line) and their dependents;
# without a pass to compare against, the whole workspace
base=$(sed -n 2p $stamp 2>/dev/null)
# (Linux never stamps: what the branch changed)
[ "$(uname -s)" = Linux ] && base=$(git merge-base HEAD origin/main 2>/dev/null)
if [ -n "$base" ] && git cat-file -e "$base^{commit}" 2>/dev/null; then
  args=$({ git diff --name-only "$base" -- crates Cargo.toml Cargo.lock; git ls-files -o --exclude-standard crates; } | pick)
else
  args=--workspace
fi
pass() { printf '%s\n%s\n' "$sum" "$(git rev-parse HEAD)" >$stamp; exit 0; }
[ -z "$args" ] && pass
run="cargo test"
if [ "$(uname -s)" = Linux ]; then
  # a cloud session's 4 cores need 19 minutes for these tests, far past this hook's time: it only builds them, and
  # the session runs `bash tools/linux-test.sh` itself
  args=$(echo "$args" | on_linux) run="bash tools/linux-test.sh --no-run"
  [ -z "$args" ] && exit 0
fi

{ tasklist 2>/dev/null || ps -e; } | busy && exit 0

mkdir -p out
timeout 280 $run $args >out/stop-check.log 2>&1; rc=$?
# (built is not passed: no stamp on Linux)
[ $rc = 0 ] && [ "$run" != "cargo test" ] && exit 0
[ $rc = 0 ] && pass
# out of time is no verdict (124): nothing failed, nothing passed, so no stamp and the next turn tries again
[ $rc = 124 ] && exit 0
{ echo "$run $args fails (out/stop-check.log). Fix it, or say plainly why it cannot pass, before ending the turn:"
  grep -E '^test .* FAILED$|^error|panicked at' out/stop-check.log | head -15; } >&2
exit 2
