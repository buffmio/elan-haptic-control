#!/bin/bash
set -eu
export GTK_A11Y=none GDK_BACKEND=x11 GSK_RENDERER=cairo
elan-haptic-control --demo &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
for _ in {1..40}; do
  if xwininfo -root -tree | grep 'elan-haptic-control' | grep -E '[0-9]{3,}x[0-9]{3,}'; then exit 0; fi
  sleep .25
done
exit 1
