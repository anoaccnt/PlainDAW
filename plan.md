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
asked for after making a song with it (a cost guide, objects of a node's own, libraries, copies
of a node, knob values in beats, transposed patterns). The language is as low-level as it can
be: an agent writes it, and conveniences can come later, as libraries. The score stays a flat
list of commands, so that the views can edit it line by line.

## Next: pages, and the Sounds page first

The window gets pages, switched in its bar; the page there now is the main one. The Sounds page
fills the song's sounds (`takes/`):

- At its side, the song's sounds, as on the main page.
- A browser of the computer's sound files (WAV, AIFF, FLAC, MP3, OGG), as svGUI's: folders that
  hold none hidden, a path to type, favourite folders and files; a click hears one; picked, it is
  copied (never moved) into `takes/`, as WAV.
- Recording: what is recorded goes into `takes/` directly.
- Editing: a sound slid into it is drawn; a part of it chosen, it is cut, faded, made louder or
  quieter, reversed; saved as a new take, or over the old one.
- The AI does what the page does, through commands (in a terminal or the linked file): the
  favourite folders listed, searched and heard, a sound copied into `takes/`, the same edits. It
  sees only the folders and files the person made favourites, nothing else of the computer.

## Then: make music with it

- Songs made with only the files and `opendaw reference`, the way an AI would make them, start to
  end; whatever gets in the way (the language, the reference, the measures, the mistakes it says)
  is put right.
- Tempo that ramps, as the music asks for it.

## Later, as the music asks for it

- Tempo that ramps; sound that stretches with the tempo.
- Recording, live input (MIDI, audio), outside plugins.

## Last: editing in the views

The window draws the files; next, what is done in it writes them. Each edit rewrites only the line
it changes (a command, a knob's starting value), so a file stays as its writer wrote it, and the
window and the files stay one.

- First, each instrument's knobs: a panel that is the other face of its code (code | knobs, like
  every panel's code | view). Turning a knob writes its new value into the node's file
  (`= 900 hz` becomes `= 1200 hz`).
- Commands: move, lengthen, add and delete notes in the piano roll; drag a knob's lane; move
  blocks in the song.
- Instruments: wire and unwire in the graph.
- Sounds: drag a sound into the graph (a new sampler node playing it); folders of sounds outside
  the project, kept as favourites; play a sound on the keyboard before using it.
- More views of the same commands: a tracker, automation on its own, the waveform of a take.
