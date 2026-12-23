#!/usr/bin/env bash
# bash deploy/backup_test.sh: the backup holds the world and its maps, keeps 24 + 30, and gives up on a world that changes under it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; t="$(mktemp -d)"; trap 'rm -rf "$t"' EXIT
export SAVES="$t/saves" OUT="$t/out" RETRY_S=0
mkdir -p "$SAVES/server.regions" "$SAVES/bakes" "$OUT/hourly" "$OUT/daily"
echo head > "$SAVES/server.sav"; echo cells > "$SAVES/server.regions/a.r"; echo big > "$SAVES/bakes/x.map"
for h in $(seq 10 39); do touch "$OUT/hourly/world-2020-01-01_00$h.tgz"; done
for d in $(seq 1 31); do touch "$OUT/daily/world-2020-01-$(printf %02d "$d").tgz"; done
touch "$OUT/hourly/mine.tgz"
f="$(bash "$here/backup.sh")"
[[ "$(tar -tzf "$f" | sort | tr '\n' ' ')" == "maps.sha256 server.regions/ server.regions/a.r server.sav " ]]
# each map is kept once, and one that changed under its name leaves the old one for the older backups
mkdir "$t/back"; tar -xzf "$f" -C "$t/back" # now: a backup in the same minute takes this one's name
echo big2 > "$SAVES/bakes/x.map"; echo half > "$SAVES/bakes/y.tmp"
bash "$here/backup.sh" > /dev/null; bash "$here/backup.sh" > /dev/null
[[ $(ls "$OUT/maps" | wc -l) == 2 ]]
bash "$here/backup.sh" maps "$t/back"
[[ "$(cat "$t/back/bakes/x.map")" == big && ! -e "$t/back/bakes/y.tmp" ]]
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
