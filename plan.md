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
agent with only the files and `plaindaw reference`, start to end, until nothing got in its way).
The language is as low-level as it can be: an agent writes it, and conveniences can come later, as
libraries. The score stays a flat list of commands, so that the views can edit it line by line. The window has two pages, Song
and Files; on Files a sound opens in a sound editor of rows (recordings, sounds from the computer)
added into one sound when saved, with the computer's sound files and recording at its side; an AI
does the same through commands, seeing only the favourite folders. The Files page shows the song
as code: its files edited, and a log of what the AI runs, the files that change and the mistakes,
with a command line. A few edits made in the views write the files at once, to show an AI the
details (notes drawn, moved, lengthened, deleted; knobs turned; blocks moved, repeated, deleted,
a pattern played somewhere or a new one; a node duplicated), from right-click menus, undone with
Ctrl+Z, and said to the AI.

## Next

1. Live audio, only while recording: what comes in is heard through the song's instruments as it
   is recorded; what is kept is a sound file (the same project still always makes the same sound).
2. Basic MIDI: a MIDI keyboard plays the picked instrument, as the computer's keys do.
3. Less delay between a key pressed and its sound (the computer's keys, MIDI).

## Later, as the music asks for it

- Tempo that ramps; sound that stretches with the tempo.
- No outside plugins.
