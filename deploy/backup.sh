#!/bin/bash
# Copies the live world into OUT every hour: the newest 24 in hourly/, one a day in daily/ for 30 days (ADR 0130).
# `bash tools/deploy.sh backup` installs it on the home server. To restore: stop the container, unpack a .tgz over
# data/saves (server.regions moved away first), start it again.
set -uo pipefail
SAVES="${SAVES:-/mnt/user/appdata/technoape/data/saves}"
OUT="${OUT:-/mnt/disk2/technoape-backups}"
NOTIFY=/usr/local/emhttp/webGui/scripts/notify

fail() {
  echo "technoape backup failed: $1" >&2
  [[ -x $NOTIFY ]] && "$NOTIFY" -i warning -s "TechnoApe backup failed" -d "$1"
  exit 1
}
prune() { # folder, how many to keep: only this script's own names, the oldest first
  ls -1 "$1" | grep -E '^world-[0-9]{4}-[0-9]{2}-[0-9]{2}(_[0-9]{4})?\.tgz$' | sort | head -n "-$2" | while read -r f; do rm -f -- "$1/$f"; done
}

umask 077
mkdir -p "$OUT/hourly" "$OUT/daily" || fail "cannot write to $OUT"
exec 9>"$OUT/.lock"
flock -n 9 || fail "the last backup is still running"
cd "$SAVES" || fail "no world at $SAVES"
tmp="$OUT/.new.tgz"
trap 'rm -f "$tmp"' EXIT

# A save writes its regions, then the header (server.sav), then sweeps the regions the old header named (save.rs):
# with the same header before and after, every region it names is in the copy.
ok=
for _ in 1 2 3 4 5; do
  before=$(sha256sum server.sav) || fail "cannot read server.sav"
  if why=$(tar -czf "$tmp" --exclude='*.tmp' server.* 2>&1) && [[ "$(sha256sum server.sav)" == "$before" ]]; then ok=1; break; fi
  sleep "${RETRY_S:-7}"
done
[[ -n $ok ]] || fail "no whole copy in five tries: ${why:-the world kept changing}"
gzip -t "$tmp" && sync "$tmp" || fail "the copy is damaged"

now="$OUT/hourly/world-$(date +%Y-%m-%d_%H%M).tgz"
day="$OUT/daily/world-$(date +%Y-%m-%d).tgz"
mv "$tmp" "$now" || fail "cannot write $now"
[[ -e $day ]] || { cp "$now" "$day.part" && mv "$day.part" "$day"; } || fail "cannot write $day"
prune "$OUT/hourly" 24
prune "$OUT/daily" 30
echo "$now"
