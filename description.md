# Description

What has been done. What is next is in [plan.md](plan.md); the direction is in [vision.md](vision.md).

## Where it stands

A project is a folder of plain files, and one program, `plaindaw`, that checks, renders, measures
and plays it, and opens a window where the files are drawn. The files are written by hand or by
an AI, and the window follows them; a few edits made in its views (notes, knobs, blocks) write
them too, at once, not to compose there but to show an AI the details. An agent given only the
files and `plaindaw reference` makes songs with it start to end: what got in its way was put right
until nothing did.

```
plaindaw new song            a starter project: a short song using every kind of file
plaindaw check song          every file read; what is wrong, as file:line:col
plaindaw render song         the song as a WAV file
plaindaw export song take-1  the song kept as a sound of its own: sounds/exports/take-1.wav
plaindaw measure song        length, peak, level, pitch, brightness, and what it costs to render
plaindaw measure song --notes        the notes heard; --over 4: a row for every 4 beats
plaindaw compare before.wav song     where an edit changed the sound, by beat
plaindaw play song --watch   through the sound card; a changed file takes over where it is
plaindaw tool …              normalize, reverse or cut a sound; quantize a pattern
plaindaw                     the window, on its start page (also a double-click)
plaindaw open song           the window, on a song
plaindaw reference [song]    how the files are written, and where the program and the song are
```

The window opens on a start page when no song is given: the name, a line, and the songs in the
`songs` folder next to the program with "New song" (a starter song, opened at once) and a Menu:
Open from elsewhere… (the other folders, shown only then: from the person's own folder, the
program's `drafts/` not among them; a long path shown by its end, typed in at a click), Show the songs' folder, Copy the
reference (for an AI), Theme ▸. The program writes nothing anywhere else on the system: its
folder carries the songs with it. Inside a song, the bar is kept short: "Songs" goes back (the
song stays open behind, quiet, marked in the list: picked again there, it comes back as it was left;
another song opens on its Song page), the
pages, playing, the song's name, and a Menu button that opens a window of what is set now and
then, its parts at the left: Song (Render to WAV: the song as its files are saved, written as
`render.wav` in its folder in the background, as `plaindaw render .`, sample for sample; Show the
folder), AI (Copy the reference, for any AI; Link a file… or End the link, for one in a folder of
its own; how each is used is under the pointer), Look (the theme, in a list that opens), Sound (where it goes: the system's default or a device, in a list that
opens, as the input's: a computer may have many, with long names; kept as `output` in
`settings.txt`; what plays stops), Keys (every key the window takes, by group, each key a key
cap of its own, no comma between: the comma is a key; the note keys' layout in a list that
opens; a click, then the new key; Escape keeps it, Backspace leaves none; a key bound again leaves the act
that had it; "default" puts an act's back; kept as `key.NAME = …` in `settings.txt`). Escape
closes it. Explanations are
hover tips, not text on the page; menus hold what is not used all the time (Editing's edits and
saving, Recording's input, a sound's Play, Edit, Delete); a name too long for its panel is cut
short, not wrapped.

The window, as the vision draws it:

- **Sounds** at the left: every WAV file in the project, with its length; click one to play it
  (again, to stop it).
- Every panel that draws a file has a switch at the right of its first line: **code** (the file
  as it is written, lines numbered) or **view** (the file drawn). `--code` or `--view` opens every
  panel one way; otherwise the graph and the song open drawn, the pattern as code.
- **Instruments**: the `graph` file; drawn, the graph as it wires the nodes, left to right into
  `out`, nodes in no path dotted (said under the pointer), in rows under it (as wide as it, no wider). A node's right-click
  menu: Duplicate (its file copied under a name of its own, dotted until it is wired), Copy its
  place (`nodes/bass.node`, to tell an AI). A click on a node picks it, a click on no node lets
  it go; held and dragged, the graph moves with the pointer. Below it the picked node, view or code: its knobs, or
  its file. A knob is a ring drawn up to its starting value; dragged up or down (Shift: finely,
  the wheel never turning it; by ratios over a range of a hundredfold or more) it is heard as it
  turns, and its starting value is written into the node's file when the drag ends (only that
  number: `= 900 hz` becomes `= 3968 hz`; said as from what to what, which reads as well undone); while the song plays, a dot shows where its commands
  have it. A knob with a step moves from step to step, its value shown to the step's decimals. A
  knob of choices is a dropdown in the value's place: the one picked is heard at once and written
  as the knob's start (`= saw` becomes `= square`); while the song plays, the one its commands
  have, when another, beside it.
- **Commands**: the pattern picked in the song below (the first it plays, at first). Drawn: what
  it plays (patterns, sounds) at the top, its notes as a piano roll, a lane for each knob it moves
  (ramps drawn in their shape; a knob of choices with each choice's name where it is set), and its tempo as a lane too (`tempo` and `ramp tempo`, each change's
  BPM written at it). A line above says what it has: its beats, then its notes, sounds, plays and
  knob lanes (none of a kind, not said). The playhead follows the song into the pattern, also one
  played by another pattern, at any depth. A click
  on an empty spot of the roll adds a note for the instrument picked (when it plays notes: the roll
  is there for it even in an empty pattern), a grid step long; a drag there draws one, as long as
  the drag goes (to the grid line nearest the pointer, a step at least: drawn as it grows,
  written and chosen when let go); a note dragged moves in time and
  pitch, its right end lengthens it. The pattern's end (its solid line, grabbed anywhere along it
  under what is drawn there) is dragged to its new length, on the grid: its `length` line, put in
  at the top if it has none (refused if a command would be past it); what sounds past a `length`
  is drawn cut there, as it is heard. A line a view adds is written in the file's columns (its
  time padded as the file's own lines pad theirs, when they all start their second word at one
  column). A block of what it plays is a `play` line, edited as a note
  is, with no end to drag: a click on an empty spot of a row plays that row's pattern there (among
  that pattern's plays, in time, as a note goes among its instrument's); dragged, it moves in time
  only (another pattern there: delete it, and click that pattern's row). A recording fed
  (`feed`) has a row of its own, named by its file (cut short with … past the names' column, as
  every name there is); each block says the instrument it goes into, solid when that instrument is
  picked (all of them when none is), as notes are, as long as the recording (its seconds, as
  beats at the pattern's tempo), with its sound drawn along it as the sound editor draws it. A song's sound dragged from Sounds
  onto a pattern (not the song) is fed there, at the beat it falls on, into the instrument picked
  (one that takes sound, else the bar says to pick one); a click on an empty spot of a
  recording's row feeds it again, into the instrument picked. Fed blocks move and are deleted as
  the others. The grid is quarter beats, half beats or beats, by
  the zoom, or one picked in the right-click menu's Grid (1 beat to 1/16, thirds and sixths too:
  its ticks on the ruler), where Snap is turned off too (then to a hundredth of a beat). Delete (the pointer over one) or the right-click menu deletes a note or a block; the
  menu also copies its place (`score/bass.pat:12`), and a block's opens its pattern. The note or
  block clicked (or dragged, right-clicked, just added) is the one chosen, in the pick's colour
  (a note a row high): Delete deletes it, else what the pointer is over; Escape, or a click on an
  empty spot where no note is added, lets it go. Several are chosen together: Ctrl+click adds a
  note or block to those chosen, or takes it out (and makes nothing on an empty spot); Ctrl+drag
  from an empty spot draws a box that adds every note and block it touches (while Ctrl is held,
  nothing chosen is let go). One
  of them dragged moves them all (the one grabbed snaps, the others go as far, notes by whole
  semitones; none before beat 0 or out of 0 to 127), and Delete or the right-click menu's Delete
  deletes them all, each one change (one Ctrl+Z), said with their lines (`score/beat.pat: 3 moved
  together, +1 beat, +2 semitones (lines 2, 3, 6)`). Delete acts in the view the pointer is
  over, so what is chosen in the other stays. A right-click
  on an empty spot plays a pattern there, or a new one (New pattern…, then its name typed where
  it was, Enter: four beats, empty). The roll's pitches only grow while a pattern is shown, so a note added or moved
  does not move the rows under the pointer. A note between semitones (a note number with
  decimals, `60.3`) has a row of its own, at its pitch, named by its nearest semitone and how far
  in cents (`A#1+30c`); dragged, it is offered its offset beside every semitone, keeping it, or
  lands on a semitone and loses it (its row then goes). A click makes a note on a semitone only:
  one between them is typed, in the right-click menu (`a note: C4, 60.3…`), or written in its file.
- **A grid under the commands and the song**: a line at each bar, each beat and each step of the
  grid (as many as are far enough apart to read, over what is shown), and one under each row (the
  roll's semitones, a C's as a bar's; the rows of blocks). Soft draws them in shades off the
  ground, the less they mark the quieter; Sharp in its ink, a bar's a thin line, the rest dotted,
  the sparser the less they mark (`theme::grid`).
- **Zoom**, in the commands and the song alike: Ctrl+wheel, about a fifth a wheel notch, the beat
  under the pointer staying where it is; a pinch zooms both ways (winit 0.30 gives a touchpad's
  only on macOS, so on X11 the program reads the X server's XInput 2.4 pinch gestures itself, on
  a connection of its own, as Qt does, and hands them to egui as its own zoom; Windows sends a
  pinch as Ctrl+wheel; on Wayland it would need the toolkit; a touch screen's, everywhere);
  Ctrl+Shift+wheel stretches the rows
  instead (the roll's semitones, with a pattern's blocks and knob lanes alike, and the song's
  patterns), the row under the pointer staying where it
  is (by the modifiers the wheel turned with, through the frames egui smooths it over); the names
  at the left stay there when the view is scrolled along (cut short with … where they are longer
  than their column). A pattern newly shown, and the song, fit the view's width (by song: another
  song's are fitted afresh), and fit it again when the view is resized (a panel, the window) or
  gets longer or shorter, until zoomed by hand. The graph zooms too (Ctrl+wheel or a
  pinch: its boxes, gaps and words, the point under the pointer staying where it is).
- **The song** along the bottom: `song.pat`, and only there. Drawn: a row for each pattern the
  song plays, a block for every time it plays it. Click a block or a name to see that pattern in
  the commands, the ruler to play from there. The other patterns (played inside another, or by
  none) have no row, which would stay empty: they are in its Patterns menu (each saying which
  pattern plays it), and a pattern's own play boxes open them too. Its knob ramps are in its code;
  its tempo is drawn under its rows, as a pattern's tempo lane. Its blocks are edited as a pattern's are (a click on a row's empty spot, a drag
  along, the one clicked chosen, in the pick's colour, the others plain: the pattern shown above
  is said by its row's name; several chosen together as there, by Ctrl+click or a Ctrl+drag box, moved
  and deleted together), snapping to bars (to beats when a beat is drawn wide
  enough), or the grid picked in its right-click menu's Grid, as the roll's (4 and 2 beats too),
  where Snap is turned off too; a right-click on an empty spot plays a pattern there, or a new one.
- A bar at the top: play and stop (Space), from which beat, loop, where it is, where the sound
  goes. The files are read again a few times a second; a new version takes over while playing,
  and mistakes are listed while the last version that worked stays. A sound file is read again
  only when it changed (its length or its time): the samples already read are shared while a
  song uses them, so a sampled instrument of hundreds of megabytes costs nothing at a change of
  another file (97 MB of piano: 0.7 s read, 0.002 s again). Past the song's end, what
  still sounds rings out (until a fifth of a second of silence, ten seconds at most) while the
  playhead waits at the end.
- `--screenshot FILE.png` draws the window to a file and closes, so the views can be checked
  without a screen (and seen by an AI).
- Two looks: Soft, the default (below), and Sharp: white on black, or black on white when the
  system is light (`--theme sharp`, `sharp-dark`, `sharp-light`). Text and every line are the one ink; buttons are blocks of ink, inverted under the
  pointer; what matters less is thinner, dotted or slanted (a hint, what is not there yet), never
  grey, and nothing fades. A few vivid colours, each at least 7:1 on the ground: cyan (dark) or
  blue (light) for what is picked, with the ground's colour on it; green for what sounds; amber
  for the playhead; red for mistakes; the code's words, numbers, quoted text and comments. One
  monospace face, square corners.

`render`, `measure` and `play` can also play a single pattern, listen to one node inside the
song, or play one node alone on one note (`--node bass --note A1`), which is how a sound is
designed and checked. `play` starts from a beat, stops at one, loops, and with `--watch` is the
loop of working with an AI: it edits a file, the new version goes on from the beat it was at, and
a file with a mistake is reported while the last good version goes on playing.

## Choices made

- **Rust.** The engine runs code an AI writes, and nothing around it can corrupt memory. It
  builds for every platform from one source.
- **Instruments are written in a language of our own**, made for this one job and compiled to native
  code. There is no memory to manage. State is declared at the top of a block and starts fresh with
  each note. Every mistake is caught when the file is read, with its line and column.
- **Short loops are written out when the code is read.** Their bounds are numbers known then
  (numbers, lengths, `let`s of numbers), so in each pass the counter is a number: `phase[i]` is one
  register, and an index past an array's end is a mistake before anything plays. Whatever is known
  when the code is read is worked out then (constants are folded, a branch known then is the only
  one kept). A block writes out 64 passes in all; longer loops run as the sound plays, which is
  faster for them (written out, 4096 passes were five times slower than run, and took 43 s to
  compile). An index worked out as the sound plays (a wavetable, a filter of several picked by a
  grain) is read and written at run time, coming round past the end. Arrays of state (`var x[8]`,
  `filter f[16]`, `delay d[4] 0.5`) and lists
  (`let ratios = [1, 2.76, 5.4]`, kept as presets when they are numbers never set) give many
  oscillators, partials, grains or bands. `+=` and the like. A node's own functions (`fn`, one
  expression or `let`s then a value) are written out where they are used, seeing only their values,
  the knobs and the built-in values; they are checked where they are written, used or not.
- **Legato and glide:** `legato` makes a node play one note at a time, and a note that starts
  while one is held, or just as it ends, takes its voice over: the voice's state goes on, `pitch`,
  `freq` and `vel` change, `since` starts again, `legato` is 1. Every voice knows `prev`, the
  pitch of the node's note before (kept through jumps), and `glide(seconds)` slides from it.
- **Side inputs:** `side key` in a node, `kick -> comp.key` in the graph: the sound code hears it
  as `key`, `key.l`, `key.r`, apart from its main input. The order of rendering counts every input,
  so what feeds a side input sounds first. In the window, a wire into a side input is dotted, with
  the input's name where it arrives.
- **The filter has every shape of the same two states** (Simper's trapezoidal SVF): low-, high-,
  band-pass, notch, all-pass, and for EQ a bell (`peak`) and shelves (`lowshelf`, `highshelf`),
  with a gain in dB.
- **Sound may go round in a circle in the graph.** Every node makes a sample before any makes
  the next (the song renders sample by sample across the nodes, not node by node across a
  block); a node hears what the nodes before it in the order made at this sample, and the wire
  that closes a circle brings what was made a sample before. So a circle delays by exactly one
  sample, and the sound is the same to the bit whatever the size of the blocks. To measure, a
  node's cost is timed on every sample; playing, on one in 16, at a place in each 16 picked at
  random (on a fixed one, work done every 512 samples was timed every time or never).
- **The reference has a cost guide:** how often each block runs, and what things take, measured
  (a pass of a loop about 1 ns, a function 10 to 15 ns, a filter about 10 ns, `fft` 11 µs at
  1024 points). A filter works its coefficients out again only when its cutoff, q or gain change
  (27 ns a call before, 11.5 after). The reference also says what a band-pass gives at its centre
  (q times), and that a filter, envelope or delay whose call does not happen stays as it was.
- **Per-note expression:** a note named with `as NAME` takes commands of its own, in the same
  pattern (each time the pattern plays, its own notes): `bend` (its pitch moved, at once or over
  beats; `pitch` and `freq` follow) and `set`/`ramp` of its node's `expression`s (values of each
  note's own, read by the voice). Note ids are given before anything else, so a command to a note
  can sit on any line; at one sample, commands to a note come after notes start. A jump into the
  middle of a note starts it with its own values as the commands before left them.
- **The language gives the lowest level there is, not conveniences** (an agent writes the code;
  libraries can come later): loops that run as the sound plays (`while`, `break`, `continue`, a
  `for` whose bounds are known only then, or that is long), stopped and reported when one does not
  end (4000000 passes back in one run); arrays of up to 1048576 places, filled at once; `fft(re,
  im)` and `ifft(re, im)` in place on two arrays, so windows, overlap, phase vocoders and
  partitioned convolution are written in the language (a spectral filter written so is tested:
  500 Hz through to 0.001, 8 kHz gone); sounds read exactly (`l_at(i)`, `r_at(i)`, `frames`,
  `rate`); bits (`bitand`, `bitor`, `bitxor`, `bitnot`, `shl`, `shr`); and sound code that sets
  `outl`/`outr` runs once a sample for both sides (a ping-pong echo in one place). A node given
  notes holds them for its sound code too (`note_count()`, `note_pitch(k)`, `note_vel(k)`,
  `note_age(k)`, `note_id(k)`, `note_from(k)`, `note_value(k, i)`, oldest first, each from its start
  to its end): with no `voice`, it plays them its own way (its own polyphony, chords, unison).
- **Instruments run compiled to native code** (Cranelift, the `native` feature, on by default), the
  interpreter kept as the reference. Arithmetic, comparisons, jumps, array indexing and the exact
  functions (`abs`, `floor`, `ceil`, `trunc`, `sqrt`, `wrap`, `saw`, `square`, `tri`, `fold`, `mix`,
  `%`, `&&`, `||`) are native instructions, in the order Rust works them out (IEEE, no fused
  operations, NaN as Rust treats it); everything else calls the very functions the interpreter
  calls. Every project test renders both ways and they must be the same to the bit; the Windows
  program renders the same as the Linux one. A register is a variable of the compiled function
  (loaded at its start, stored at its end), a constant a constant, an array in memory. A program
  Cranelift cannot compile is interpreted. `--interpret` runs everything interpreted. A loop that
  does not end is stopped (4000000 passes back in one run), and that code runs no more.
- **More functions:** `blsaw` and `blsquare` (PolyBLEP: no aliasing), `fold` (a wavefolder),
  `smoothstep`, `asin`, `acos`, `atan`, `trunc`. The compiler and the VM share one implementation
  of every operator and function, so a value worked out when the code is read is the one the VM
  would give.
- **Objects of the node's own** (`object allpass { … }`): state (`var`s, arrays, `delay`,
  `filter`, `env`, other objects) and methods (statements that may set it, then what they give),
  used like a built-in one: `allpass ap[8]` at a block's top, `ap[i].run(x, t, g)`. Each object's
  state lies as arrays, the copies one after another, so one picked as the sound plays (`dif[lane]`)
  is read with an index and one known when the code is read is a register; methods are written
  out where they are called, seeing their values (read only), their object's state, the knobs and
  the built-in values. Tested: the same sound to the bit as the code written in the block, and
  picked as it plays or named. Every method is checked where it is written, called or not.
- **Libraries:** `use "lib/NAME.lib"` in a node: a file of `fn`s and `object`s (and `use`s)
  inside the project becomes the node's; a mistake in it is given at its own line. The window and
  `--watch` see a library change.
- **The views' edits are written at once, as in any DAW, and kept safe by a few rules.** The files
  are the only truth: an edit rewrites a file and the window draws it again from there, keeping no
  model of its own. An edit is made on the text the view was drawn from (the project keeps each
  file's text) and written only if the file still holds it, whole (a new text next to it, then in
  its place): else it is not made, and the bar says why. Nor is one that would make a mistake (a
  named note deleted that a bend still names, a pattern played inside one it plays, a command
  past its pattern's end): the song is read first as the edit would leave it, in memory
  (`project::load_with`), and a mistake it does not have already says why the edit was not made. Only the words that change are
  rewritten, the lines staying where their writer put them (a moved note keeps its line; a new one
  goes among its instrument's, by time), numbers as short as they read. A drag writes once, when
  it ends. Ctrl+Z takes the views' edits back and Ctrl+Shift+Z (or Ctrl+Y) makes them again, on
  the Song page, refused when a file changed since. An edit goes through as an AI's does: a file
  with code changes not saved asks at its Save (Keep mine or Take theirs). The log says each edit
  as the AI would read it (`score/beat.pat:3: kick's note moved, beat 1 → 1.5`), with its lines;
  the linked file's next answer ends with them; the reference and the linked file tell the AI to
  read a file again before writing it whole. A knob turned while the song plays is heard at once
  (the player is told; the song keeps where it starts), and its written start does not make a new
  version take over: the notes sounding go on.
- **The computer's keys play the instrument picked** in the graph (only it: one that does not
  play notes plays nothing, and the bar says so), from any page, not while a field takes the keys.
  svGUI's default layout: chromatic, reading like text, a key a semitone (the number row from 1,
  C, to =, then the Q, A and Z rows on: 45 notes); the other two of svGUI's a click away in Menu →
  Keys (rows a fourth apart, the Z row lowest; Piano, the standard layout of most DAWs, the Z row
  the lower octave and the Q row the upper). F1 to F9 an octave (3 at first: 1 is C3), Shift+9 and Shift+0 an octave down
  and up; all of them, and Space, Ctrl+Z, Ctrl+Shift+Z (and Ctrl+Y), Delete, bound again in Menu
  → Keys, one by one. Note keys go by where they are on the keyboard (a
  QWERTY's places, whatever the layout says), the others by what they say; a key held down plays
  once, and a note ends when its key is let go (or the window loses the keys). While the song
  plays, the notes go into it; else a player of their own plays the song's graph with none of
  its commands (`Song::live_only`), only what the keys play going through the effects, and goes
  when the keys have been quiet ten seconds. Each note is told to the player at once and starts
  at its next sample, heard the delay chosen later (below).
- **A MIDI keyboard plays the same way** (`midi.rs`, with midir: ALSA on Linux, WinMM on
  Windows): every MIDI input there is, listened to while a song is open, on any channel; a key
  plays the instrument picked at its own note number and how hard it was pressed (velocity / 127),
  and ends when let go, or at "all notes off". Inputs are looked for again every two seconds (one
  plugged in plays, one unplugged is let go); the window wakes at each note, on any page, even
  without the keys. Menu → Sound lists them; `plaindaw devices` too. Only notes so far: the
  sustain pedal, pitch bend and the rest are ignored.
- **The input is played like the keys:** its key (Menu → Keys, "Input played live"; at first the
  key left of 1, by its place, as the note keys: in none of their layouts) lets the sound card's
  input (a voice, a guitar) into the instrument picked, if it takes sound, while it is held, or
  on and off at each press (Menu → Sound: "while held" or "on and off at each press", kept as
  `input-key`; which input, the system's or one by name, kept as `input`, Recording's too). Held, it stops when
  let go, or when the window loses the keys. The input is opened at the first press with such an
  instrument picked, and let go after a minute unused (the next press heard at once, the
  system's microphone not held for ever). It is added to what the graph brings the instrument
  (`Song::feed`, a block at a time; renders are never fed): through the song as it plays, else
  through the keys' own player, started for it. Only heard: nothing is kept or written
  (Recording keeps a recording plain). While it passes the bar says `input → echo` (a click
  turns it off). The input is opened at the output's rate if it can be, else its frames are
  converted (the line between two, read where each falls); its buffer is as short as the delay
  chosen, and the player keeps half of it in hand against the jitter between two sound cards'
  clocks, dropping what piles up past four times that (one clock a little faster). Headphones:
  else the speakers come back in. Never listened to in 8-bit samples when it can give finer ones:
  a quiet voice is silence in them.
- **The input is tried out in Menu → Sound:** Test shows its level (nothing heard or kept), says
  "silent" when nothing comes, or why it cannot be listened to. Another input picked meanwhile is
  the one tried. It ends with that part of the Menu. The inputs are looked for again each time
  their list opens. One in use stays in the list, and is said to be in use (on Linux a sound
  card's own names open for one program at a time; the system's default is shared).
- **Each node is a file of its own.** Several alike are copies of the file, what they share in a
  library. (Copies in the graph, `send2 is send`, were tried and taken out: one node, one file,
  keeps every node a file to open, and its knobs its own to turn.)
- **Knobs with steps and knobs of choices**: `knob octave -2 .. 2 = 0 step 1` takes only its
  steps (which land on its highest value); `knob wave sine | saw | square = saw` is one of named
  choices, the code reading 0, 1, 2, commands setting it by name (`set wave square`). Neither
  ramps or takes beats: each changes at once, with `set`; a value between steps, a choice not
  among them, a number for a choice are mistakes said where they are written. Expressions stay
  ranges.
- **A knob can be given beats** (`set time 0.75 beat`, `ramp … -> 1 beat over 4`): it keeps the
  value in beats and the code hears it in seconds, at the tempo of the moment and again at every
  tempo change, until a command gives it seconds again; held inside its range, with a warning.
  Instruments still see only seconds.
- **`play … transpose N` and `play … vel V`** move every note a pattern plays, at any depth, and
  scale its velocity (transposes add up, scales multiply). `--tempo BPM` (render, measure,
  compare, play) is the tempo until the first tempo command: a pattern played alone, at the
  song's tempo. The
  score stays a flat list of commands: loops, variables and generators belong to an AI's own
  scripts, so that every line can be edited in the views. So `play … times N` was taken out: each
  time a pattern plays is a `play` line of its own (a song that still says `times` is told so), and
  in the views each block is one line, moved, changed or deleted on its own.
- **`feed` sends a recording into a node that takes sound:** `16 echo feed "sounds/vox.wav"`.
  The whole recording, as it is: no command changes it (no options; a pattern's `transpose`,
  `vel` and `len` neither). Sound, as the live input is, so the same way in: added to the node's
  input, read from the file at its own rate (a tempo never speeds it up). Every WAV fed is read
  once when the song is read (`Project.fed`); a missing one is a mistake at its line and column.
  Jumped into, a recording goes on from where it would be. A node that declares the sound plays
  it as an instrument instead (notes, pitches, slices). The vision's line on recorded sound says
  it: held by an instrument, or sent into one by a command.
- **The window has two pages**, switched in its bar: Song (the song's sounds, the instruments, the
  commands, the song along the bottom) and Files. `open --page files` opens on Files. At the side
  of the Song page, the song's sounds: click to play one (again, to stop it); right-click one to
  play or stop, edit (in the
  sound editor) or delete it, or Delete with the pointer over them (deleting asks first, says
  which nodes play it, and is for good). "Sound editor" there shows the sound editor.
- **A sound opens in the sound editor** (on the Files page): rows of sound, added together. New
  → Sound (on Files) empties it for a new one. The sound opened is the first row, or the first
  recorded or dropped in (one from elsewhere is a new sound, saved under its own name); another
  recording, or a sound dropped on it (from the computer's browser or the song's files) is
  another row, from where it is dropped (at the first row's rate,
  brought to it by straight lines). A row is moved by the bar along its top; dragging across it
  chooses a part of that row. The Edit menu (also a right-click on a row): Keep, Delete (what
  follows moves up), Silence (made silent, what follows stays: to keep the good part of each of
  several recordings), Fade in, Fade out, ±3 dB, Normalize, Reverse, on the part or the whole row.
  Each row can be muted (not heard, not saved), soloed (heard alone), or taken away. Play plays
  the rows added (the part chosen, or all), and is Stop while they play; a line across the rows
  shows where the sound is, as it is heard (the samples on their way to the sound card not yet
  counted, and the player going on until its last one is heard); Undo; Save writes the rows not muted, added, as a new sound (`NAME-edit.wav`)
  or over the one opened (a sound of the song only, never a file elsewhere; a second click to be
  sure, the menu staying open for it; shown only for one), and then it is one row. The editor is a workshop: what it saves is
  one sound, and mixing is the song's. Each row's drawing is worked out again only when it, the width or the length
  changes. At the side of the Files page, whatever is open (code or a sound):
  - recording: the input chosen (the same as in Menu → Sound), Record and Stop, a level meter, the song playing along when asked (no
    input that can record: said so, the system's words under the pointer);
    what is recorded (kept in memory until it stops, so that the files do not change while it
    records) is a row in the sound editor, shown then, not saved until Save
    (`sounds/recording.wav`, then `recording-2.wav` …);
  - a browser of the computer's sound files and PlainDAW files (`.node`, `.pat`, `.lib`: from
    another song), as svGUI's: folders that hold none hidden (found out in the background), a
    path to type, Up, favourite folders and files (a star, drawn: filled when one; kept in `favourites.txt` next to the
    program; shown by name, and names alike by as much of their path as tells them apart); a click plays a sound (read in the
    background; again, stops it); a
    double-click, the button, or dragging it onto the song's files copies it in, under a name
    not taken: a sound into `sounds/` (a WAV as it is; AIFF, FLAC, MP3 and OGG decoded, with
    symphonia, and written as WAV), a `.node` into `nodes/`, a `.pat` into `score/`, a `.lib`
    into `lib/`, as it is. Only the file: what it uses (libraries, sounds, nodes) is the
    person's to copy too. A sound dragged onto the sound editor is a row.
- **The Files page is the song as code.** At its side every file of the song as a tree (New →
  Sound, or File… for any path inside the song, not a sound; right-click to delete, asking
  first); a sound opens in the sound editor (above), any other text file in the code editor: line numbers, the languages' words,
  numbers, quoted text and comments in colour (as in every view that shows code), the open file's
  mistakes above it and marked on their lines (`8!`). Ctrl+S saves (the tree marks a file not
  saved with `*`); the window plays it at once. Ctrl+wheel (or a pinch) over the code makes it
  larger or smaller, about a point a notch, as a code editor does; the size is kept in
  `settings.txt` next to the program (`code_size`) once it stays put. A file changed outside while
  open is taken in when it was not edited here; when it was, the person keeps theirs (written
  over it) or takes the other, and Ctrl+S asks that first. The main page stays read-only.
- **Nothing has to be saved before going elsewhere.** What is changed in the editors and not
  saved is a draft, kept next to the program (`drafts/`, a folder for each song; a song next to
  the program known by its path from there, so the folder moves whole): a text a moment after
  typing stops, a sound's rows (where, muted, soloed; a WAV once for each version of a row,
  written by a thread of their own) a second after they stop changing, and both when going to
  another file, another song, or closing the window, which ask nothing. A file opens as its
  draft; the tree marks those with `*`, and shows a new sound not saved yet as `NAME (not
  saved)`. A draft's file changed outside since its edits began says so on opening (Keep mine,
  Take theirs). Right-click → Drop changes… (asking first) goes back to the file; Close keeps
  the draft. The song's folder holds only what was saved: what plays, and what the AI sees.
- **The song's log**, at the bottom of the Files page: what the AI runs through the linked file
  (a click shows what it answered), every file that changed, from anywhere (a click shows the
  lines, `- ` and `+ `, by their line numbers), the person's saves, the mistakes as they come
  and go; kept while the window is open, written nowhere. Under it a command line with the
  linked file's commands (`ls`, `cat`, `plaindaw check .` …), run in the song's folder.
- **The AI does what the sound editor and its browser do, through commands:** `plaindaw sounds`
  (the favourites), `sounds list`, `sounds find`, `measure FILE` (any of the kinds), `sounds add
  SONG FILE` (a sound, or a `.node`, `.pat` or `.lib`, into its folder), `tool cut|remove|silence|fade|gain|normalize|reverse`, and `tool mix A.wav B.wav …
  --at SECONDS… -o OUT.wav` (sounds added, each from its start: the rows, saved). Through the
  linked file it reads the
  favourite folders and files (only with those commands, which only read) and nothing else of
  the computer; a file is copied into its song, nowhere else.
- **`check` points out a node that patterns play but no path brings to `out`**: not a mistake (a
  node can be listened to alone), but most likely one. Names suggested for a typo count two
  letters swapped as one slip (`kye` → `key`).
- **A pattern's `length` cuts what sounds past it:** notes are shortened to it, voices that
  `play` starts and recordings fed end there (as a `play … len` cuts; the shorter of the two). A
  pattern with no `length` ends where its last command ends and cuts nothing.
- **Time:** commands are in beats. The clock's commands, in any pattern, make one tempo map that
  turns beats into seconds: `tempo BPM` at once, and `ramp tempo [FROM] -> TO over BEATS [shape]`
  as a knob's ramp (from where it is without FROM; a change cuts one still going). A ramp's
  seconds are 60/BPM added up along it in 512 steps, each as its two ends' average (any shape;
  exact to a millionth of a second for a straight one); a beat at a time is found by halving
  inside its step. Knobs in beats are told the tempo through a ramp at every 64th of it.
  Instruments see only seconds and samples; recordings never change with the tempo.
- **Every signal is stereo.** The sound code (`process`) runs once for each side, each side with
  its own state. A voice runs once per sample and is placed with `pan`, or sets both sides
  itself.
- **Determinism:** the same files make the same sound, to the last bit. Noise is seeded from the
  node's name and the voice. At one sample, notes end, then knobs change, then notes start.
- **Notes end when the instrument says so.** `gate` tells a voice that its note is over; the voice
  ends with `end`, when its envelopes finish, or after 50 ms of silence. A voice that never ends
  is reported when the render stops.
- **Invalid numbers never go further** than the node that made them: they become silence, and
  the render says from when.
- **Sounds stay inside the project**, so a project folder can be passed on whole.
- **Rendering goes a block at a time** (64 samples): each node renders its block after those that
  feed it. The graph has no circles, so the samples are the same for any block size (tested with
  1, 7 and 64).
- **A jump** (playing from a beat, looping back, a new version taking over) chases: knobs take the
  values the commands before it left them, a ramp under way goes on, and the notes that would be
  sounding there start at once, with `from` how far into them it is (a sound goes on from its
  middle). What was sounding goes on, let go; a voice's age follows its own clock, not the song's.
- **Live sound is guarded, renders are not.** Before the sound card, a limiter keeps the sound
  below full scale (it acts at once, lets go over 100 ms, and is silent about nothing: the player
  says when it acted). A render is exactly what the files say.
- **The sound card never waits.** A render thread fills a ring; the sound card's callback only
  takes samples from it. When the ring runs dry, the player says so, with the nodes that take the
  most time (and, while the delay is short, that a longer one may help).
- **The delay playing live is chosen** in Menu → Sound: 10, 20 (at first), 50 or 100 ms, about,
  between a key (or a MIDI key) pressed and its sound; the system's own comes on top (PipeWire,
  PulseAudio, Windows'). Half of it is how far ahead the player renders (the ring's lead), half
  the sound card's own buffer (asked for when the output opens; the system's default if it will
  not; on Linux cpal's default was another tenth of a second). The lead is that short only while
  something can be played live: an instrument that plays notes picked, or the keys' own player
  playing; else a tenth of a second, safe from hiccups. Never shorter than what the sound card
  takes at once, and half again (the most it took of late, forgotten slowly): some take 10 or
  25 ms each time whatever they were asked for, and a lead as short would find too few every
  time, the sound all gaps. A shorter lead is reached as what is
  already rendered is heard (nothing skipped); a longer one by rendering ahead. Kept as `delay` in
  `settings.txt`; a change opens the output again (what plays stops). A sound heard on its own
  stops at its end (no block of silence past it), and where it is never goes back.
- **A new version fades in over 20 ms**, so a change heard while playing does not click.
- **A sound looked at closer** (`analyse.rs`): `measure --partials` (the strongest frequencies
  from where it is loudest, a Hann window of 0.68 s, peaks found between bins by a parabola,
  with levels, nearest notes and ratios to the lowest), `--decay` (loudest, attack, and the last
  times 20, 40 and 60 dB below it, from a 10 ms envelope), `--bands` (octave bands' shares of
  the energy), `--samples FROM TO` (the samples as text, 20000 at most): for an AI with only the
  linked file, its own analysis on what it cannot open.
- **Listening is for checking.** The notes heard start where the level (over 40 ms, a low note's
  whole cycle) rises 6 dB, or where the pitch moves half a semitone and stays moved, placed to
  about 10 ms. That last was measured, not guessed: the first window of 4096 samples to hear a new
  pitch starts 0 to 20 ms before the change, from 41 Hz to 440 Hz. One note at a time: a chord is
  one sound. Pitch is YIN, its difference function computed by FFT (fast enough to run every
  40 ms).
- **Comparing works on sound**, whatever made it: two renders, a render and a project, any two WAV
  files. A stretch differs where what changed is above -80 dB, 10 ms at a time.
- **egui for the window** (with eframe, OpenGL through glow): every view is plain drawing code
  over the parsed files, nothing in between, so the next view of the song is as easy to add as
  these were. It is MIT/Apache licensed. Each
  view is a type behind one small interface (`View::show` with a shared `Cx`: the project, what is
  picked, the playhead, and asks to the app such as play or preview). What the views draw is
  worked out by pure functions (`window/layout.rs`), tested on their own.
- **The look is one file** (`window/theme.rs`): the palettes, the type, egui's style for both
  shades, and how a button and a text field are drawn (egui's widget themes, behind its
  `experimental` feature: if a later egui changes them, only this file follows). Two looks, each
  dark or light (or as the system has it): Soft, rounder and gentler on the eyes (the default:
  charcoal or warm paper, boxes a shade off the ground, quieter lines,
  muted blue for what is picked, green for what sounds), and Sharp, high contrast. Views take colours by role (text, line,
  faint, boxes, pick, button, content, code, roundness), never from a look. What cannot be used
  now is not shown, rather than greyed out (Save without changes, the part's edits without a
  part, Copy with nothing picked); a submenu is an item like the others. Picked in the bar or on
  the start page, kept in `settings.txt` next to the program; `--theme` names one (`soft`,
  `soft-dark`, `soft-light`, `sharp`, `sharp-dark`, `sharp-light`). A test holds the contrast
  (21:1 for Sharp's ink, 7:1 for its colours and on what is picked; Soft's text between 7:1 and
  15:1, its colours and what is picked readable).
- **Tools are not instruments or commands**: edits done once, over the files. A sound is written
  next to the old one (never over it, unless asked); `quantize` edits a pattern's times in place
  and leaves the rest of each line as it was.
- **An export is a sound of the song; a render is not.** `plaindaw export . NAME` writes the
  whole song as `sounds/exports/NAME.wav`, the name chosen by whoever exports. A name used before
  is replaced (the answer says so), and the file is written whole, then put in place. The window lists it with the other sounds, and a node
  can play it. `render.wav` stays the AI's scratch file: the window passes over it.
- **The reference is generated from the code.** Its tables of built-in values and functions come
  from the compiler, its examples are the starter project's files, and tests check that every
  example compiles and that every built-in is explained.
- **A linked file: a terminal in the song's folder for an AI that has only that file** (in a
  container that shares one folder, say), as svGUI's followed file. Menu, AI, "Link a file…" (asked in a small window over the window dimmed;
  Escape or a click beside it, as Cancel; or `open --link FILE`) links any file, made if it is not there, saying at its top how it works; the
  song stays where it is. The AI adds a command, as in a terminal in the song's folder: `ls`,
  `cat`, `cat > FILE <<'EOF'` (a file written whole), `rm`, `mv`, `cp`, `mkdir`, and `plaindaw`
  with `check`, `render`, `export`, `measure`, `compare`, `tool`, `reference`, `help`. The window does it
  (the program's commands by running the program a second time, without a window), one at a time
  in the background, and puts what it printed right under it, fenced as `~~~answer`. The file is
  the whole state: a command with an answer under it is done, so nothing runs twice, even after
  the window is opened again. It stays short: when the AI adds commands, those answered before are
  cleared away (it wrote after them, so it has read them). It is not a shell: only those commands,
  and no path leaves the song.
- **The reference says where things are.** Handed to an AI (`plaindaw reference [song]`, either
  "Copy the reference"), it starts with the program's whole path (it is installed nowhere, so it
  must be run by its path) and the song's folder, or the songs folder, quoted as a terminal takes
  them; then how to work: by running commands in the song's folder, or, in a chat, by answering
  with whole files for the person to save. One text for every AI.

## The project format

```
graph            a -> b -> out, one path a line; a -> b.key into a side input; b2 is b, a copy
nodes/NAME.node  an instrument: declarations (in, out, knob, expression, voices, sound, side,
                 legato, fn, object, use) and code (voice { … } for one note, process { … } for
                 the node's sound)
lib/NAME.lib     functions and objects that nodes use
score/NAME.pat   commands: TIME TARGET VERB …, times in beats; score/song.pat is the song
```

The verbs are `note`, `play` (a voice of a node, or another pattern, repeated, cut or
transposed), `feed` (a recording into a node that takes sound), `set` and `ramp` (linear, exponential or smooth; values in beats or as they are),
`bend` (a named note's), and `tempo` and `ramp tempo` (sent to `clock`). The full text is
`plaindaw reference`.

## The code

| File | What it does |
|---|---|
| `src/lang/lexer.rs`, `parser.rs` | an instrument file as a tree |
| `src/lang/compile.rs` | checks a block, and turns it into register instructions; the built-ins and functions |
| `src/lang/vm.rs` | runs the instructions a sample at a time; delay lines, filters (state-variable, trapezoidal), envelopes, sounds |
| `src/node.rs` | a whole node: its parts checked against each other, its sounds loaded (each file once, until it changes) |
| `src/score.rs` | pattern files; note names |
| `src/edit.rs` | edits of a file's text that touch only what changes: a word, an option, a line, a knob's starting value |
| `src/project.rs` | the folder: every file loaded, the graph and every command checked against what it is sent to |
| `src/timeline.rs` | patterns expanded into each other, the tempo map, what each node is told at which sample |
| `src/engine.rs` | a `Song`: nodes in the graph's order, a block at a time; voices (allocation, stealing, ending), knobs and ramps, jumps that chase, the guard against invalid numbers, the cost of each node; `render` to a buffer, with its tail |
| `src/player.rs` | playing live: the ring, the guard, the render thread, a new version taking over, the outputs (a sound card through cpal, or nowhere), the files' signature for `--watch` |
| `src/measure.rs` | peak, level, sound length, pitch (YIN, by FFT), brightness (spectral centroid) |
| `src/listen.rs` | over time: stretches of beats, the notes heard, where two versions differ |
| `src/tools.rs` | normalize, reverse, cut; quantize a pattern's text |
| `src/midi.rs` | MIDI keyboards: the inputs there are, listened to; their notes |
| `src/record.rs` | recording an input onto a tape; listening to one live (into a ring, at the output's rate); trying one out (its level) |
| `src/window/` | the window: `app.rs` (reading the files again, playing, previews, the screenshot), `start.rs` (the start page), `layout.rs` (what the views draw), `editing.rs` (the views' edits, as changes to the files' text), and a file per view: `sounds.rs`, `graph.rs`, `commands.rs`, `song.rs`; the Files page: `files.rs` (the tree, the code editor), `editor.rs` (the sound editor), `recorder.rs`, `browser.rs`, `log.rs`, `drafts.rs` (what is not saved yet); `keys.rs` (the keys, as bound), `settings.rs` (the Menu); `theme.rs` (the look) |
| `src/platform.rs` | what differs between systems: the program's folder, showing a folder, a display, the console a double-click brings on Windows, a touchpad's pinch on X11 |
| `src/reference.rs`, `src/starter.rs` | the reference text; the starter project |
| `src/link.rs` | the linked file: a terminal in the song's folder, for an AI |
| `src/main.rs` | the command line |

Tests (`cargo test`): the parts on their own (in each file), whole projects written to disk
(`tests/projects.rs`), and the player through an output that keeps what it is given
(`tests/player.rs`). Every view is drawn without a window (`tests/window.rs`) on the starter, an
empty folder, a broken project and odd ones (a node in no path, an empty pattern, a pattern of
only knob changes, a sound that is not a WAV), with every pattern and node picked in turn and the
playhead anywhere: nothing may fail. The listening has its own tests (a melody, notes heard only by their pitch,
stretches, differences found where they are), and so do the tools. The projects cover tempo, ramps, nested and cut patterns, sounds, voice
stealing, invalid numbers, a voice that never ends, listening to one node, jumps that chase, the
block size, and mistakes from every kind of file. The starter song is rendered twice and must come
out identical. The player's sound must be the song's, sample for sample; a loop stays in its range;
a new version takes over where the old one was; the guard keeps loud sound below full scale.

## Measured

- The starter song renders 21 s of stereo at 48 kHz in about one second (release build), with
  every voice interpreted: 4.1% of real time (kick 1.9%, keys 1.2%, echo 0.6%, bass 0.3%).
- The starter's bass playing A1 measures 54.99 Hz, its keys playing A3 220.00 Hz. The song peaks
  at -1.7 dB without clipping.
- Compiled against interpreted (release build): a 256-tap FIR filter with a 200-pass loop, 24.5%
  of real time against 106.8% (4.4 times); the starter song with the pad, lead and ducker, 7.7%
  against 14.2% (its pad's `pow` and `blsaw` cost the same either way); the starter song, 3.5%
  against 5.3%. The Windows program under Wine, the FIR: 24.5% against 107.4%.
- The reference's pad (seven band-limited saws a voice, in a loop, through a filter) costs 10% of
  real time for three-note chords in six voices; the starter song with the pad, the gliding lead
  and the kick-keyed ducker added, 15%. The lead, listened to alone, is heard note for note, each
  about a tenth of a beat after it starts (it slides there).

- The starter's bass, listened to in the song, is heard as its pattern says: A1, A1, C2, A1, F1,
  F1, G1, E1, each within 0.03 beats (the A1 and the E1 come straight after the note before: heard
  by their pitch).
- Played through cpal on ALSA (here to ALSA's null device, the container having no sound card)
  and through the null output; `--watch` took a changed pattern over at beat 4, reported a broken
  instrument while the last good version went on, and took the fixed one over at beat 11.

## The binaries

`packaging/make-binaries.sh` builds the program for Linux and Windows and packs each, with a
read-me (how to start, and how to work with an AI) and the licences of the libraries built in
(`THIRD-PARTY-LICENSES.txt`, from the dependencies' own licence files). PlainDAW itself is under
the GNU GPL, version 3 or later (`LICENSE`, packed too): anyone may use, change and share it, and
what they share of it stays open under the same licence. The archives are not in the repository
(git would keep every build for good): each version's are on its Releases page.


- `binaries/plaindaw-linux-x86_64.tar.gz`: one file, linked against glibc 2.31 through Zig
  (cargo-zigbuild), so it runs on distributions from 2020 on; it needs ALSA and OpenGL.
- `binaries/plaindaw-windows-x86_64.zip`: one file, cross-compiled with LLVM-MinGW (the Rust
  target `x86_64-pc-windows-gnullvm`); it needs only DLLs that come with Windows 10 and 11.

The script checks each: the Linux program makes, checks and renders a song; the Windows program,
under Wine, renders it sample for sample as the Linux one does (so far it does: the same files,
the same sound, across systems). The window opens under Wine too.

## Working on it

- Rust from rustup (`~/.cargo/bin`); `cargo test`, `cargo clippy --all-targets` (clean),
  `cargo fmt` (`rustfmt.toml`: 140 columns).
- `tests/walkthrough.sh [OUT]`: the window walked through as a person would, on a virtual screen
  (Xvfb, xdotool; Linux), from the start page through every page, view, menu, Menu part and
  theme, a small window, and back from the songs: a new song made; a note added, moved,
  lengthened and deleted; the pattern's end dragged (and a drag that would make a mistake
  refused); a note drawn by a drag; notes and blocks chosen together (a Ctrl+drag box,
  Ctrl+click), moved, deleted and undone
  together; a new pattern named in the song's menu; a mistake written into a file from outside
  and taken out; a key rebound; a file linked for an AI and a command answered through it; a
  sound dropped; a knob turned and taken back; a knob of choices and a knob with steps written
  into a node, a choice picked from its dropdown, the stepped knob turned a step, the pattern's
  lane naming the choices; an instrument duplicated; a hand zoom kept; a
  render; other folders browsed; a second song. A screenshot at each step (`OUT/shots`, with
  `index.txt` saying what each shows, to look at for anything out of place; the screen grabbed by
  `examples/grab.rs`), and what the steps write to the files checked. The program runs from
  `OUT/app`, its songs and settings there, with sound devices as a desktop Linux lists them (15,
  ALSA's null under their names, in `OUT/home/.asoundrc`), so the lists of them are seen at a real
  computer's length. The clicks are at places of a 1600x900 window: a step that misses after a
  layout change shows in its screenshot.
- Development builds are optimized (`opt-level = 1`): tests render sound, and unoptimized code
  is far too slow for that.
