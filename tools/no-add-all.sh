#!/usr/bin/env bash
# PreToolUse hook (Bash): other sessions share this checkout, so block staging everything at once.
input=$(cat)
if printf '%s' "$input" | grep -Eq 'git[^"]*\badd\b[^"]*( -A\b| --all\b| \.( |"|$)| -u\b)'; then
  echo "Blocked: other sessions share this checkout. Stage files explicitly (git add <paths>), never git add -A / . / -u." >&2
  exit 2
fi
exit 0
