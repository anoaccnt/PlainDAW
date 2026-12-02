#!/usr/bin/env bash
# The window walked through as a person would: every page, view, menu and theme, driven with real
# input (mouse and keys) on a virtual screen, with a screenshot at each step. What the steps write
# to the song's files is checked here; how each screenshot looks is for a person (or an AI reading
# them) to look at: shots/index.txt says what each one shows.
#
#   tests/walkthrough.sh [OUT]      (OUT: where it all goes; target/walkthrough if not said)
#
# Linux only; needs Xvfb and xdotool. The program runs from OUT/app, so its songs and settings stay
# there. The clicks are at places on a 1600x900 window showing the starter song: when the layout
# changes, a step that misses shows in its screenshot, and its place here is changed to match.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=$(realpath -m "${1:-target/walkthrough}")
for tool in Xvfb xdotool; do
    command -v "$tool" >/dev/null || { echo "walkthrough: needs $tool"; exit 2; }
done

echo "building…"
nice cargo build --quiet -j "$(( ($(nproc) + 1) / 2 ))" --bin plaindaw --example grab
rm -rf "$OUT"
mkdir -p "$OUT/app" "$OUT/shots"
cp target/debug/plaindaw "$OUT/app/"
GRAB=$PWD/target/debug/examples/grab
SONG=$OUT/app/songs/song-1

# A screen of its own (the first display free from :90), and the program on it.
N=90
while [ -e "/tmp/.X11-unix/X$N" ] || [ -e "/tmp/.X$N-lock" ]; do N=$((N + 1)); done
export DISPLAY=:$N
Xvfb "$DISPLAY" -screen 0 1600x900x24 >/dev/null 2>&1 &
XVFB=$!
APP=
finish() {
    [ -n "$APP" ] && kill "$APP" 2>/dev/null || true
    kill "$XVFB" 2>/dev/null || true
}
trap finish EXIT
sleep 1
"$OUT/app/plaindaw" >"$OUT/app.log" 2>&1 &
APP=$!
WIN=
for _ in $(seq 50); do
    WIN=$(xdotool search --name PlainDAW 2>/dev/null | head -1) && [ -n "$WIN" ] && break
    sleep 0.2
done
[ -n "$WIN" ] || { echo "walkthrough: the window did not open (see $OUT/app.log)"; exit 1; }
xdotool windowmove "$WIN" 0 0 windowsize "$WIN" 1600 900
sleep 1

# The steps' means: a screenshot (with what it shows), clicks, keys, drags, and checks.
STEP=0
shot() { # NAME WHAT
    sleep 0.5
    STEP=$((STEP + 1))
    local file
    file=$(printf "%02d-%s.png" "$STEP" "$1")
    "$GRAB" "$OUT/shots/$file"
    printf "%s  %s\n" "$file" "$2" >>"$OUT/shots/index.txt"
}
focus() { xdotool windowfocus "$WIN"; }
at() { focus; xdotool mousemove "$1" "$2"; }
click() { focus; xdotool mousemove "$1" "$2" click "${3:-1}"; sleep 0.4; }
rclick() { click "$1" "$2" 3; }
key() { focus; xdotool key "$@"; sleep 0.3; }
type_line() { focus; xdotool type --delay 30 "$1"; xdotool key Return; sleep 0.5; }
drag() { # FROM_X FROM_Y TO_X TO_Y: pressed, moved there in steps (egui sees each), let go
    focus
    xdotool mousemove "$1" "$2" mousedown 1
    for k in 1 2 3 4 5 6; do
        xdotool mousemove $(( $1 + ($3 - $1) * k / 6 )) $(( $2 + ($4 - $2) * k / 6 ))
        sleep 0.08
    done
    xdotool mouseup 1
    sleep 0.5
}
FAILED=0
expect() { # FILE PATTERN WHAT: the file has a line matching the pattern
    if grep -Eq -- "$2" "$1" 2>/dev/null; then
        echo "ok    $3"
    else
        echo "FAIL  $3 ($1 has no line like /$2/)"
        FAILED=$((FAILED + 1))
    fi
}

echo "walking through (screen $DISPLAY)…"

# The start page, and its menu.
shot start "the start page, no songs yet"
click 736 139
shot start-menu "its Menu"
at 760 228; sleep 0.3; at 800 228
shot start-theme "Menu > Theme: the themes, the one used marked, roomy as the other items"
key Escape

# A new song: the Song page.
click 664 139
sleep 1
at 1400 650
shot song "a new song: Sounds, Instruments (graph), Commands (beat.pat as code), the song along the bottom, fitted to its width"
click 1568 44
at 1400 650
shot pattern "the pattern drawn: no note past its end line (the hat at 3.5 is cut at 4)"
click 270 90
at 1400 650
shot bass-picked "bass picked: its knobs; the others' notes in outline"
click 571 38
at 1400 650
shot graph-code "the graph as code: the instrument below stays where it was"
click 571 356
at 1400 650
shot node-code "bass's code"
click 627 356
click 627 38
rclick 420 92
shot node-menu "a right-click on echo: its menu, and echo picked"
key Escape

# The pattern's menus, and a note added.
click 270 90
rclick 1000 521
shot note-menu "a right-click on a note: chosen, its menu"
key Escape
rclick 1000 330
shot roll-menu "a right-click on the roll: the two fields framed"
at 1100 347; sleep 0.3; at 1150 347
shot play-here "Play here: the patterns"
key Escape
click 870 401
at 1400 650
shot note-added "a click on the roll: a note of bass, and the bar says so"
expect "$SONG/score/beat.pat" '^1   bass note B2' "the note is written in the file's columns"

# The song along the bottom.
click 210 733
at 1400 650
shot patterns "the Patterns menu"
key Escape
rclick 340 776
shot block-menu "a right-click on a block: its menu"
key Escape
rclick 300 852
shot tempo-lane "a right-click on the tempo lane: no menu"
key Escape
click 1512 733
at 1400 650
shot song-code "the song as code"
click 1568 733

# The Files page.
click 110 38
at 800 600
shot files "the Files page, from Sounds' button: the song's files, the sound editor, Recording, This computer (☆ by the path), the Log"
click 60 307
at 1000 600
shot file-code "beat.pat as code: the new note lined up with the others"
click 83 38
shot files-new "Files > New"
key Escape
click 1431 64
shot recording-options "Recording > Options: the checkbox's box seen"
key Escape
click 1398 125
at 1500 400
shot favourite "the folder shown made a favourite: its star filled"
click 1398 125
click 800 884
type_line "ls"
type_line "plaindaw check ."
at 800 600
shot command-line "two commands: their answers in from the edge as their lines are"

# Sounds of the song (made by the program itself): one in the sound editor.
mkdir -p "$SONG/sounds"
"$OUT/app/plaindaw" render "$SONG" --pattern beat -o "$SONG/sounds/beat.wav" >/dev/null
"$OUT/app/plaindaw" render "$SONG" --node keys --note C4 --len 2 -o "$SONG/sounds/keys.wav" >/dev/null
sleep 1.5
at 800 600
shot files-sounds "the sounds come in: sounds/ in the list, said in the Log"
click 60 410
at 800 600
shot sound-editor "beat.wav in the sound editor, inside its panel"
drag 500 200 700 200
at 800 500
shot sound-part "a part chosen: drawn inverted, its times said"
click 326 69
shot sound-edit-menu "Edit: what it does to the part"
key Escape

# The Menu: each part, one size for all.
click 650 12
at 1500 850
shot menu-song "Menu > Song"
click 567 230
sleep 4
at 1500 850
shot menu-rendered "rendered: render.wav, and its length"
[ -s "$SONG/render.wav" ] && echo "ok    render.wav is there" || { echo "FAIL  no render.wav"; FAILED=$((FAILED + 1)); }
click 392 256
at 1500 850
shot menu-ai "Menu > AI"
click 400 282
at 1500 850
shot menu-look "Menu > Look"
click 404 308
at 1500 850
shot menu-sound "Menu > Sound: where it plays (why not, under the pointer), the delay, the input's key as a key cap"
click 400 334
at 1500 850
shot menu-keys "Menu > Keys: the same size as the other parts"
click 1213 197

# Back on the Song page: a sound dropped into the pattern, a knob turned and taken back.
click 108 12
click 410 90
drag 60 74 1065 300
at 1400 650
shot sound-dropped "beat.wav dropped into the pattern for echo: its row, its waves, cut at the end line"
expect "$SONG/score/beat.pat" 'echo feed "sounds/beat.wav"' "the drop is written"
drag 314 385 314 345
at 1400 650
shot knob-turned "echo's time turned: the bar says from what to what"
expect "$SONG/nodes/echo.node" '^knob time .* = (0\.[0-35-9]|0\.4[1-9]|[1-9])' "the knob's new value is written"
key ctrl+z
at 1400 640
shot knob-undone "undone: the bar says what was taken back"
expect "$SONG/nodes/echo.node" '^knob time .* = 0\.402' "undo puts the knob back"

# Playing.
click 240 12
sleep 1.5
shot playing "playing: the playheads, the beat in the bar"
key space
shot stopped "stopped"

# The themes.
for theme in "sharp-dark 334" "sharp-light 360" "soft-light 282" "soft-system 230"; do
    set -- $theme
    click 650 12
    click 400 282
    click 560 "$2"
    click 1213 197
    at 1400 650
    shot "theme-$1" "the $1 theme"
done

# A small window.
xdotool windowsize "$WIN" 1024 640
sleep 1
at 900 600
shot small-song "1024x640: the Song page, the pattern and the song fitted again"
click 167 12
at 900 600
shot small-files "1024x640: the Files page, the sound inside its panel"
xdotool windowsize "$WIN" 1600 900
sleep 1

# To the songs and back: the song as it was left.
click 35 12
at 900 600
shot songs "the songs"
click 620 173
at 900 600
shot back "back in the song: the Files page as it was, its Log and the sound still there"

echo
echo "screenshots: $OUT/shots (what each shows: $OUT/shots/index.txt)"
if [ "$FAILED" -gt 0 ]; then
    echo "$FAILED check(s) failed"
    exit 1
fi
echo "every check passed"
