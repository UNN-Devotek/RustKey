#!/usr/bin/env bash
# Drives the real program on a private X server: tick three windows, start, type, stop.
# Usage: e2e-linux.sh <rustkey binary>
# Needs xvfb, openbox, xdotool and x11-utils. Native X11 windows only; Wine is tested by hand.
set -euo pipefail

if [[ -z ${RUSTKEY_E2E:-} ]]; then
    RUSTKEY_E2E=$(mktemp -d) exec xvfb-run -a -s "-screen 0 1280x800x24" "$0" "$@"
fi
out=$RUSTKEY_E2E
export XDG_CONFIG_HOME=$out
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$out"' EXIT

openbox &
sleep 1
x=20
for name in A B C; do
    stdbuf -oL xev -name "target $name" -geometry "300x150+$x+560" -event keyboard >"$out/$name.log" &
    x=$((x + 400))
done
sleep 1
"$1" &
app=$!
sleep 1.5

# The panel is the wide one; the overlay bar shares its title.
for id in $(xdotool search --onlyvisible --name '^RustKey$'); do
    # Not xdotool's getwindowgeometry: older versions count the title bar twice.
    read -r x y width < <(xwininfo -id "$id" | awk '/Absolute|Width/ { printf "%s ", $NF } END { print "" }')
    if ((width > 900)); then panel_x=$x panel_y=$y; else bar_x=$x bar_y=$y; fi
done

# By keycode: asked for "F9" by name, older xdotool versions press Ctrl+Alt+F9.
F9=75 F10=76
click() { xdotool mousemove "$1" "$2" sleep 0.1 click 1 sleep 0.2; }
# Everything a target received, as "+1 -1 +Up -Up".
keys() {
    awk '/^Key/ { sign = /^KeyPress/ ? "+" : "-" } /keysym/ { gsub(/[,)]/, ""); printf "%s%s ", sign, $7 }' "$out/$1.log"
}
expect() { # what target keys
    sleep 0.3
    local got
    got=$(keys "$2")
    if [[ "${got% }" != "$3" ]]; then
        echo "FAIL: $1: $2 got '${got% }', expected '$3'"
        exit 1
    fi
    echo "ok: $1 ($2)"
}

for row in 122 159 196; do click $((panel_x + 100)) $((panel_y + row)); done
xdotool search --name 'target A' windowactivate --sync

xdotool key 1
expect "nothing is copied while stopped" B ""

xdotool keydown Control_L key $F9 keyup Control_L
xdotool key 1 q Up
expect "selected keys are copied" B "+1 -1 +Up -Up"
expect "selected keys are copied" C "+1 -1 +Up -Up"
expect "the focused window is not sent copies" A "+1 -1 +Control_L +F9 -F9 -Control_L +1 -1 +q -q +Up -Up"

xdotool keydown Up keydown Control_L key $F10
expect "stopping releases held keys" B "+1 -1 +Up -Up +Up -Up"
xdotool keyup Control_L keyup Up

focused=$(xdotool getactivewindow)
click $((bar_x + 279)) $((bar_y + 15))
[[ $(xdotool getactivewindow) == "$focused" ]] || { echo "FAIL: clicking the bar took focus"; exit 1; }
echo "ok: clicking the bar keeps focus"
xdotool key 2
expect "the bar starts copying" C "+1 -1 +Up -Up +Up -Up +2 -2"

"$1" & # a second copy must hand over to the first and exit
second=$!
sleep 1
kill -0 $second 2>/dev/null && { echo "FAIL: a second copy kept running"; exit 1; }
echo "ok: only one copy runs"

click $((panel_x + 977)) $((panel_y + 34))
sleep 0.5
kill -0 $app 2>/dev/null && { echo "FAIL: Quit did not quit"; exit 1; }
echo "ok: quits"
