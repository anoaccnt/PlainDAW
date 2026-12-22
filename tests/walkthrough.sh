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
# Sound devices as a desktop Linux lists them (all silent: ALSA's null), so that the lists of them
# are seen as long as they are on a real computer.
mkdir -p "$OUT/home"
{
    for d in pipewire pulse sysdefault_PCH front_PCH_0 surround21_PCH_0 surround40_PCH_0 surround51_PCH_0 \
        surround71_PCH_0 iec958_PCH_0 hdmi_NVidia_0 hdmi_NVidia_1 dmix_PCH_0 dsnoop_PCH_0 hw_USB_Audio_0 \
        plughw_USB_Audio_0; do
        echo "pcm.$d { type null hint { show on description \"$d\" } }"
    done
} >"$OUT/home/.asoundrc"
HOME="$OUT/home" "$OUT/app/plaindaw" >"$OUT/app.log" 2>&1 &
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
ctrl_click() { focus; xdotool mousemove "$1" "$2" keydown ctrl click 1 keyup ctrl; sleep 0.4; }
ctrl_drag() { focus; xdotool keydown ctrl; drag "$@"; xdotool keyup ctrl; }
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
expect_not() { # FILE PATTERN WHAT: the file has no line matching the pattern
    if grep -Eq -- "$2" "$1" 2>/dev/null; then
        echo "FAIL  $3 ($1 still has a line like /$2/)"
        FAILED=$((FAILED + 1))
    else
        echo "ok    $3"
    fi
}
expect_file() { # FILE WHAT: the file is there
    if [ -e "$1" ]; then
        echo "ok    $2"
    else
        echo "FAIL  $2 (no $1)"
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
click 571 334
at 1400 650
shot node-code "bass's code"
click 627 334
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
focus
xdotool mousemove 866 400 mousedown 1
for x in 880 900 930 960 986; do xdotool mousemove "$x" 382; sleep 0.08; done
sleep 0.2
shot note-dragging "a note dragged: where it goes drawn as it goes"
xdotool mouseup 1
sleep 0.5
at 1400 650
shot note-moved "the note moved a beat later and up: the bar says from where to where"
expect "$SONG/score/beat.pat" '^2 +bass note' "the move is written"
drag 999 378 1100 378
at 1400 650
shot note-lengthened "its end dragged: a beat long"
expect "$SONG/score/beat.pat" 'bass note .* len 1$' "the length is written"
at 1030 378
key Delete
at 1400 650
shot note-deleted "Delete, the pointer over it: the note gone"
expect_not "$SONG/score/beat.pat" 'bass note' "the note is taken out"
focus
xdotool mousemove 870 401 mousedown 1
for x in 900 960 1020 1070 1095; do xdotool mousemove "$x" 401; sleep 0.08; done
sleep 0.2
shot note-drawing "a drag on an empty spot of the roll: a note of bass drawn, as long as the drag so far"
xdotool mouseup 1
sleep 0.5
at 1400 650
shot note-drawn "let go: the note written, two beats long, chosen"
expect "$SONG/score/beat.pat" '^1   bass note B2 len 2$' "a note drawn by a drag is as long as the drag"
key ctrl+z
expect_not "$SONG/score/beat.pat" 'bass note' "undo: the note drawn gone"
drag 1212 300 1332 300
at 1400 650
shot length-5 "the pattern's end dragged to 5: its length line, the song longer and fitted again below"
expect "$SONG/score/beat.pat" '^length 5' "the new length is written"
drag 1332 300 1092 300
at 1400 650
shot length-refused "dragged to 3, past the hat at 3.5: refused, the bar says why"
expect "$SONG/score/beat.pat" '^length 5' "a length that would make a mistake is not written"
drag 1332 300 1212 300
expect "$SONG/score/beat.pat" '^length 4' "the length goes back to 4"

# Several notes chosen together: a box (Ctrl+drag from an empty spot), Ctrl+click; moved,
# deleted, undone.
ctrl_click 850 125
at 1400 650
shot notes-ctrl-click "Ctrl+click on the first hat: chosen"
ctrl_drag 745 548 960 505
at 1400 650
shot notes-boxed "Ctrl+drag from an empty spot under the kicks: a box, the two it touched added to the hat"
drag 790 521 910 499
at 1400 650
shot notes-moved-together "a kick of them dragged: all three a beat later and two semitones up; the bar says so"
expect "$SONG/score/beat.pat" '^1   kick note D2' "the notes chosen move together"
expect "$SONG/score/beat.pat" '^1.5 hat note D5' "the hat chosen with them too"
key Delete
at 1400 650
shot notes-deleted-together "Delete: the three gone together"
expect_not "$SONG/score/beat.pat" 'kick note D2' "Delete deletes those chosen"
key ctrl+z
expect "$SONG/score/beat.pat" '^1   kick note D2' "undo brings them all back"
key ctrl+z
expect "$SONG/score/beat.pat" '^0   kick note C2' "undo again: where they were"

# Blocks chosen together in the song: a box (Ctrl+drag from an empty spot of the chords' row),
# one dragged.
ctrl_drag 300 820 630 772
at 1400 650
shot blocks-boxed "Ctrl+drag in the song: a box, the beat blocks at 4 and 8 and the bassline's at 0 and 8 chosen"
drag 380 775 562 775
at 1400 650
shot blocks-moved-together "one dragged: the four 4 beats later together"
expect "$SONG/score/song.pat" '^4  bassline play' "the blocks chosen move together"
expect "$SONG/score/song.pat" '^12  beat play' "the beat blocks with them"
key ctrl+z
expect "$SONG/score/song.pat" '^0  bassline play' "undo: the blocks back"
key Escape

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
rclick 300 815
shot empty-menu "a right-click on an empty spot of the song: Play here, New pattern…, Grid"
click 420 760
shot pattern-name "New pattern… clicked: in its place its name typed, the cursor in it"
type_line "verse"
sleep 1
at 1400 650
shot new-pattern "a new pattern named in the song's menu: verse.pat, played there on a row of its own"
expect_file "$SONG/score/verse.pat" "the new pattern's file is made"
expect "$SONG/score/song.pat" 'verse play' "the song plays it"

# The Files page.
click 110 38
at 800 600
shot files "the Files page, from Sounds' button: the song's files, the sound editor, Recording, This computer (☆ by the path), the Log"
click 60 307
at 1000 600
shot file-code "beat.pat as code: as it was made (the note added, moved and deleted is gone; length 4 again)"
click 83 38
shot files-new "Files > New"
key Escape
click 1431 64
shot recording-options "Recording > Options: the checkbox's box seen, in line with the item above it"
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
click 60 436
at 800 600
shot sound-editor "beat.wav in the sound editor, inside its panel"
drag 500 200 700 200
at 800 500
shot sound-part "a part chosen: drawn inverted, its times said"
click 326 69
shot sound-edit-menu "Edit: what it does to the part, its heading in line with its items"
key Escape

# A mistake written into a file from outside (as an AI would), then taken out again.
printf ' vel 9\n' >>"$SONG/score/bassline.pat"
sleep 1.5
click 108 12
at 1400 650
shot mistake "a mistake in bassline.pat: said in the bar, and above the song, which shows the last version that worked"
sed -i '$d' "$SONG/score/bassline.pat"
sleep 1.5
at 1400 640
shot mistake-gone "taken out from outside: the window takes it in, the mistake no longer said"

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
LINK=$OUT/ai/a-folder-an-ai-shares-with-a-long-name/terminal.md
mkdir -p "$(dirname "$LINK")"
click 563 311
at 1500 850
shot link-dialog "Link a file…: its dialog in the middle, the window dimmed behind it"
click 800 487
type_line "$LINK"
at 1500 850
shot menu-linked "linked: End the link, and the file's path cut short with … inside the Menu"
click 400 282
at 1500 850
shot menu-look "Menu > Look: the theme in a list that opens, as on the start page"
click 404 308
at 1500 850
shot menu-sound "Menu > Sound: the output and the input each a list that opens (the system's default chosen), where it plays now under the output's, the delay, the input's key as a key cap"
click 860 388
at 1500 850
shot menu-input-test "Menu > Sound, Test clicked by the input: its level, or why it cannot be listened to (no sound card here)"
click 660 252
shot menu-outputs "Menu > Sound, the output's list open: a desktop's many devices, in a list that scrolls, the one chosen marked"
key Escape
click 400 334
at 1500 850
shot menu-keys "Menu > Keys: the same size as the other parts, the keys by their names in every group, two keys of one act two key caps"
click 857 252
at 1500 850
shot key-waiting "a key clicked: it waits for the new one"
key Escape
click 1213 197

# The linked file: a command written at its end runs in the song's folder, answered under it.
printf 'ls\n' >>"$LINK"
sleep 2.5
at 1400 640
shot ai-answered "the AI's command run: the bar says so, \"linked\" by the song's name"
expect "$LINK" '^~~~answer' "the AI's command is answered in the linked file"
click 650 12
click 392 256
click 563 311
click 1213 197

# Back on the Song page: a sound dropped into the pattern, a knob turned and taken back.
click 108 12
click 410 90
drag 60 74 1065 300
at 1400 650
shot sound-dropped "beat.wav dropped into the pattern for echo: its row, its waves, cut at the end line; 1 sound in the line above"
expect "$SONG/score/beat.pat" 'echo feed "sounds/beat.wav"' "the drop is written"
drag 314 363 314 323
at 1400 650
shot knob-turned "echo's time turned: the bar says from what to what"
expect "$SONG/nodes/echo.node" '^knob time .* = (0\.[0-35-9]|0\.4[1-9]|[1-9])' "the knob's new value is written"
key ctrl+z
at 1400 640
shot knob-undone "undone: the bar says what was taken back"
expect "$SONG/nodes/echo.node" '^knob time .* = 0\.402' "undo puts the knob back"

# A knob of choices and a knob with steps, written into echo as an AI would: a choice picked from
# its dropdown, the stepped knob turned a step, the pattern's lane naming the choices. Then echo
# and the pattern as they were.
cp "$SONG/nodes/echo.node" "$OUT/echo.node.was"
cp "$SONG/score/beat.pat" "$OUT/beat.pat.was"
sed -i 's/^knob mix .*/&\nknob color dark | bright | glass = dark\nknob taps 1 .. 4 = 2 step 1/' "$SONG/nodes/echo.node"
echo "2 echo set color bright" >>"$SONG/score/beat.pat"
sleep 1.5
click 405 451
shot choices "echo's knob of choices open as a dropdown: dark, bright, glass; taps, a knob with steps, at 2"
click 389 531
expect "$SONG/nodes/echo.node" '^knob color dark \| bright \| glass = glass$' "the choice picked is written as the knob's start"
drag 314 478 314 418
expect "$SONG/nodes/echo.node" '^knob taps 1 \.\. 4 = 3 step 1$' "a knob with steps turns a whole step"
click 1568 44
at 1400 650
shot choice-lane "color shows glass and taps 3; the pattern's lane for echo's color says glass, then bright at beat 2"
cp "$OUT/echo.node.was" "$SONG/nodes/echo.node"
cp "$OUT/beat.pat.was" "$SONG/score/beat.pat"
sleep 1.5

# An instrument duplicated: dotted, not in the graph, said under the pointer.
rclick 260 150
click 300 168
sleep 1
expect_file "$SONG/nodes/hat2.node" "Duplicate makes a copy of the instrument's file"
at 280 340
sleep 0.2
at 285 342
sleep 1.5
shot duplicated "hat2, a copy of hat: dotted under the graph (no scrollbar: it fits); under the pointer, why"

# Zoomed by hand: kept when the panels are resized.
at 1000 400
focus
xdotool keydown ctrl click 4 click 4 click 4 keyup ctrl
sleep 0.5
shot zoomed "Ctrl+wheel: the pattern zoomed in, the beat under the pointer kept"
drag 659 400 560 400
at 1100 600
shot zoom-kept "the Commands panel widened: the zoom kept (it was set by hand)"
drag 560 400 659 400

# Playing.
click 240 12
sleep 1.5
shot playing "playing: the playheads, the beat in the bar"
key space
shot stopped "stopped"

# The themes.
for theme in "sharp-dark 384" "sharp-light 410" "soft-light 332" "soft-system 280"; do
    set -- $theme
    click 650 12
    click 400 282
    click 600 252
    click 600 "$2"
    click 1213 197
    at 1400 650
    shot "theme-$1" "the $1 theme"
    if [ "$1" = sharp-dark ]; then
        rclick 1000 330
        at 1300 650
        shot sharp-menu "a menu in the sharp look: its field framed, its submenus not boxed"
        key Escape
    fi
done

# A small window.
xdotool windowsize "$WIN" 1024 640
sleep 1
at 900 600
shot small-song "1024x640: the Song page, the song fitted again (the pattern keeps the zoom set by hand)"
click 167 12
at 900 600
shot small-files "1024x640: the Files page, the sound inside its panel"
xdotool windowsize "$WIN" 1600 900
sleep 1

# To the songs and back: the song as it was left.
click 35 12
at 900 600
shot songs "the songs: the one still open marked"
click 620 173
at 900 600
shot back "back in the song: the Files page as it was, its Log and the sound still there"

# Other folders, and a second song.
FAR=$OUT/elsewhere/a-folder-with-a-long-name-to-see-its-end/the-folder-of-songs
mkdir -p "$FAR"
click 35 12
click 736 139
click 800 167
at 1300 700
shot elsewhere "Open from elsewhere: from the person's own folder"
click 820 219
key ctrl+a
type_line "$FAR"
at 1300 700
shot elsewhere-far "a long path: its end shown (the folder's own name), cut short at its start"
click 664 139
sleep 1.5
click 1568 44
at 1400 650
shot second-song "a second song: on its Song page (the first was left on Files), its pattern fitted afresh (the first one's zoom was set by hand)"
expect_file "$OUT/app/songs/song-2/graph" "New song makes song-2"
click 35 12
at 900 600
shot two-songs "two songs, the second marked as still open"

echo
echo "screenshots: $OUT/shots (what each shows: $OUT/shots/index.txt)"
if [ "$FAILED" -gt 0 ]; then
    echo "$FAILED check(s) failed"
    exit 1
fi
echo "every check passed"
