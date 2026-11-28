# Description

What has been done. What is next is in [plan.md](plan.md); the direction is in [vision.md](vision.md).

## Where it stands

A project is a folder of plain files, and one program, `opendaw`, that checks, renders and
measures it. There are no views yet: the files are written by hand or by an AI.

```
opendaw new song        a starter project: a short song using every kind of file
opendaw check song      every file read; what is wrong, as file:line:col
opendaw render song     the song as a WAV file
opendaw measure song    length, peak, level, pitch, brightness
opendaw reference       how the files are written, for a person or an AI
```

`render` and `measure` can also play a single pattern, listen to one node inside the song, or
play one node alone on one note (`--node bass --note A1`), which is how a sound is designed and
checked.

## Choices made

- **Rust.** The engine runs code an AI writes, and nothing around it can corrupt memory. It
  builds for every platform from one source.
- **Instruments are written in a language of our own**, made for this one job and interpreted for
  now. There are no loops and no memory to manage. State is declared at the top of a block and
  starts fresh with each note. Every mistake is caught when the file is read, with its line and
  column.
- **Time:** commands are in beats. The clock's `tempo` commands, in any pattern, make one tempo
  map that turns beats into seconds. Instruments see only seconds and samples.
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
- **Takes stay inside the project**, so a project folder can be passed on whole.
- **The reference is generated from the code.** Its tables of built-in values and functions come
  from the compiler, its examples are the starter project's files, and tests check that every
  example compiles and that every built-in is explained.

## The project format

```
graph            a -> b -> out, one path a line
nodes/NAME.node  an instrument: declarations (in, out, knob, voices, take) and code
                 (voice { … } for one note, process { … } for the node's sound)
score/NAME.pat   commands: TIME TARGET VERB …, times in beats; score/song.pat is the song
```

The verbs are `note`, `play` (a voice of a node, or another pattern, repeated or cut), `set`,
`ramp` (linear, exponential or smooth) and `tempo` (sent to `clock`). The full text is
`opendaw reference`.

## The code

| File | What it does |
|---|---|
| `src/lang/lexer.rs`, `parser.rs` | an instrument file as a tree |
| `src/lang/compile.rs` | checks a block, and turns it into register instructions; the built-ins and functions |
| `src/lang/vm.rs` | runs the instructions a sample at a time; delay lines, filters (state-variable, trapezoidal), envelopes, takes |
| `src/node.rs` | a whole node: its parts checked against each other, its takes loaded |
| `src/score.rs` | pattern files; note names |
| `src/project.rs` | the folder: every file loaded, the graph and every command checked against what it is sent to |
| `src/timeline.rs` | patterns expanded into each other, the tempo map, what each node is told at which sample |
| `src/engine.rs` | renders: nodes in the graph's order, voices (allocation, stealing, ending), knobs and ramps, the guard against invalid numbers, the tail |
| `src/measure.rs` | peak, level, sound length, pitch (YIN), brightness (spectral centroid) |
| `src/reference.rs`, `src/starter.rs` | the reference text; the starter project |
| `src/main.rs` | the command line |

Tests (`cargo test`): the parts on their own (in each file), and whole projects written to disk
(`tests/projects.rs`). The projects cover tempo, ramps, nested and cut patterns, takes, voice
stealing, invalid numbers, a voice that never ends, listening to one node, and mistakes from every
kind of file. The starter song is rendered twice and must come out identical.

## Measured

- The starter song renders 21 s of stereo at 48 kHz in about one second (release build), with
  every voice interpreted.
- The starter's bass playing A1 measures 54.99 Hz, its keys playing A3 220.00 Hz. The song peaks
  at -1.7 dB without clipping.

## Working on it

- Rust from rustup (`~/.cargo/bin`); `cargo test`, `cargo clippy --all-targets` (clean),
  `cargo fmt` (`rustfmt.toml`: 140 columns).
- Development builds are optimized (`opt-level = 1`): tests render sound, and unoptimized code
  is far too slow for that.
