#!/usr/bin/env bash
# Exercise the actual V7 pipe and wx controls on an isolated display.
set -euo pipefail
if [[ ${1:-} != --isolated ]]; then
    exec env -u WAYLAND_DISPLAY GDK_BACKEND=x11 xvfb-run -a bash "$0" --isolated
fi
work=$(mktemp -d)
export HOME=$work XDG_CONFIG_HOME=$work XDG_DATA_HOME=$work LC_ALL=C.UTF-8
"${EXE:-target/release/SimpSDRdrv}" --demo --headless > "$work/url" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; rm -rf "$work"' EXIT
for _ in {1..100}; do
    if grep -q http "$work/url"; then break; fi
    sleep .1
done
url=$(awk 'NR==1{print $3}' "$work/url")
post() {
    curl -fsS -X POST -H "Origin: ${url%/}" -H 'X-SimpSDR: 1' "$url$1"
}
sleep .5
post pin/7054500
post morse/1
wid=$(timeout 10 xdotool search --sync --onlyvisible --name 'Morse Skimmer 0.5' | head -1)
sleep .7
post morse/1
xdotool windowfocus --sync "$wid" key ctrl+f
timeout 5 xdotool search --sync --onlyvisible --name 'Tune Receiver'
xdotool key ctrl+a
xdotool type 14054000
xdotool key Return
sleep .7
curl --max-time 1 -sN "${url}events" > "$work/events" || test "$?" = 28
grep '^data: demo|14054000|96000|' "$work/events"
# Numeric X keycodes avoid xdotool adding Alt to Xvfb's function keys.
for key in 69 70 71; do
    xdotool windowfocus --sync "$wid" key "$key"
    sleep .4
done
titles=$(xdotool search --onlyvisible --name . getwindowname %@)
for name in "Band Scope" Callsigns Stats; do
    grep "^$name" <<< "$titles"
done
test "$(grep -c '^Morse Skimmer 0.5' <<< "$titles")" = 1
post skim/0
sleep 1
if xdotool search --onlyvisible --name 'Morse Skimmer 0.5'; then exit 1; fi
