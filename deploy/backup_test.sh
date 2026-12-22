#!/usr/bin/env bash
# bash deploy/backup_test.sh: the backup holds the world, keeps 24 + 30, and gives up on a world that changes under it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; t="$(mktemp -d)"; trap 'rm -rf "$t"' EXIT
export SAVES="$t/saves" OUT="$t/out" RETRY_S=0
mkdir -p "$SAVES/server.regions" "$SAVES/bakes" "$OUT/hourly" "$OUT/daily"
echo head > "$SAVES/server.sav"; echo cells > "$SAVES/server.regions/a.r"; echo big > "$SAVES/bakes/x.map"
for h in $(seq 10 39); do touch "$OUT/hourly/world-2020-01-01_00$h.tgz"; done
for d in $(seq 1 31); do touch "$OUT/daily/world-2020-01-$(printf %02d "$d").tgz"; done
touch "$OUT/hourly/mine.tgz"
f="$(bash "$here/backup.sh")"
[[ "$(tar -tzf "$f" | sort | tr '\n' ' ')" == "server.regions/ server.regions/a.r server.sav " ]]
[[ $(ls "$OUT/hourly" | grep -c world-) == 24 && $(ls "$OUT/daily" | wc -l) == 30 ]]
[[ -e "$OUT/hourly/mine.tgz" && -e $f && ! -e "$OUT/hourly/world-2020-01-01_0010.tgz" ]]
# a save lands during every copy: no backup is kept, and the run says so
mkdir "$t/bin"; printf '#!/bin/bash\necho x >> "$SAVES/server.sav"\nexec "%s" "$@"\n' "$(command -v tar)" > "$t/bin/tar"; chmod +x "$t/bin/tar"
n=$(ls "$OUT/hourly" | wc -l)
if PATH="$t/bin:$PATH" bash "$here/backup.sh" 2> "$t/err"; then echo "a torn copy passed"; exit 1; fi
grep -q "kept changing" "$t/err"; [[ $(ls "$OUT/hourly" | wc -l) == "$n" && ! -e "$OUT/.new.tgz" ]]
# tar itself fails: its own words are in the message
printf '#!/bin/bash\necho "No space left on device" >&2; exit 2\n' > "$t/bin/tar"
if PATH="$t/bin:$PATH" bash "$here/backup.sh" 2> "$t/err"; then echo "a failed tar passed"; exit 1; fi
grep -q "No space left" "$t/err"
echo ok
