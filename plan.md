# Plan

What is to be done, in order. What was done is in [description.md](description.md); the
direction is in [vision.md](vision.md). When a step is finished it moves from here to the
description.

Files in, sound out, is done (checking, rendering and measuring a project), and so is hearing
it (playing live, from a beat, in a loop, following the files), and the AI's loop (listening
over time, the notes heard, comparing versions, tools over the files), and the window (the
files drawn, live, and played), and the language's gaps an AI found making songs (loops and
arrays, legato and glide, side inputs, feedback in the graph, per-note expression, and the
primitives for working on a window of samples: loops that run as the sound plays, large arrays,
`fft`/`ifft`; the notes held, read by the sound code; and native speed, the instruments compiled
with Cranelift, the interpreter kept as the reference they match to the bit), and what an AI
asked for after making a song with it (a cost guide, objects of a node's own, libraries, knob
values in beats, transposed patterns), and making music with it (songs made by an
agent with only the files and `opendaw reference`, start to end, until nothing got in its way).
The language is as low-level as it can be: an agent writes it, and conveniences can come later, as
libraries. The score stays a flat list of commands, so that the views can edit it line by line. The window has two pages, Song
and Files; on Files a sound opens in a sound editor of rows (recordings, sounds from the computer)
added into one sound when saved, with the computer's sound files and recording at its side; an AI
does the same through commands, seeing only the favourite folders. The Files page shows the song
as code: its files edited, and a log of what the AI runs, the files that change and the mistakes,
with a command line.

## Next: a few edits in the views

The window draws the files; a few edits made in it write them, at once, as in any DAW: not to
compose there, but to show an AI the details. Each test: does it help show the AI something? Edits
are in right-click menus, not buttons, unless a button is needed.

- The rules: the files are the only truth (an edit rewrites a file, and the window draws it again
  from there); an edit is made on the text it was drawn from, and only if the file still holds it
  (else it is dropped, and the window says why); only the words that change are rewritten, lines
  staying where their writer put them; a drag writes once, when it ends; the window's own undo
  (Ctrl+Z), refused when the file changed since. An edit goes through like an AI's: a file with
  code changes not saved asks at its Save (Keep mine or Take theirs). The log says each edit as
  the AI would read it, and the reference tells the AI to read a file again before writing it.
- Knobs: a panel for the instrument picked (its code | its knobs); turning one writes its starting
  value (`= 900 hz` becomes `= 1200 hz`), heard as it turns, without the notes sounding starting
  again. A knob that commands move shows where they have it too.
- Notes: a click on an empty spot adds one for the instrument picked, a grid step long; dragged,
  it moves in time and pitch; its right end, its length; Delete or the right-click menu deletes.
- Blocks (`play` in any pattern, the song's or another's): dragged, they move; their end, how many
  times they play; deleted; a right-click on an empty spot plays a pattern there, or a new one.
- A node: duplicated from its right-click menu (its file copied, shown dotted until it is wired).
- Not: selecting several, copy and paste, quantizing, snap settings, drawing velocity or
  automation, wiring the graph, a tracker.

## Later, as the music asks for it

- Tempo that ramps; sound that stretches with the tempo.
- Recording, live input (MIDI, audio), outside plugins.
