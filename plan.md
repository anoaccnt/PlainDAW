# Plan

What is to be done, in order. What was done is in [description.md](description.md); the
direction is in [vision.md](vision.md). When a step is finished it moves from here to the
description.

Files in, sound out, is done (checking, rendering and measuring a project), and so is hearing
it (playing live, from a beat, in a loop, following the files), and the AI's loop (listening
over time, the notes heard, comparing versions, tools over the files).

## Next: views

- The window of the vision: sounds, instruments, commands, the song along the bottom; editors
  that are drawings of the files.

## Later, as the music asks for it

- Commands that make commands (arpeggiators, generators) and sound that makes commands
  (detectors).
- Feedback loops in the graph (with a delay).
- Per-note expression: commands addressed to one sounding note.
- Tempo that ramps; sound that stretches with the tempo.
- Recording, live input (MIDI, audio), outside plugins.
- Native speed, when a project needs it: instruments compiled to native code (Cranelift), the
  interpreter kept as the reference the compiled code must match sample for sample. Not yet
  needed: interpreted, a pad of 12 voices (three saws and two filters each) through an echo costs
  6.4% of real time, the starter song 4.1%.
