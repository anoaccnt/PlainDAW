# Plan

What is to be done, in order. What was done is in [description.md](description.md); the
direction is in [vision.md](vision.md). When a step is finished it moves from here to the
description.

Files in, sound out, is done (checking, rendering and measuring a project), and so is hearing
it (playing live, from a beat, in a loop, following the files).

## Next: native speed

- Instruments compiled to native code (Cranelift), with the interpreter kept as the reference the
  compiled code must match sample for sample.
- Then a budget: an instrument that costs too much for live playing is said to, before it is
  played.

## Then: the AI's loop

- Measures that compare: two renders, before and after a change; where in the song something
  changed.
- More measures: loudness over time, onsets, the notes heard.
- Tools over the files: offline edits that are not instruments (reverse, normalize, quantize,
  cut a take).

## Then: views

- The window of the vision: sounds, instruments, commands, the song along the bottom; editors
  that are drawings of the files.

## Later, as the music asks for it

- Commands that make commands (arpeggiators, generators) and sound that makes commands
  (detectors).
- Feedback loops in the graph (with a delay).
- Per-note expression: commands addressed to one sounding note.
- Tempo that ramps; sound that stretches with the tempo.
- Recording, live input (MIDI, audio), outside plugins.
