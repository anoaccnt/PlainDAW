# PlainDAW

A minimal, AI-friendly DAW.

## The idea

Music software grows by adding features. This one stays small by reducing everything to one
split, taken to its limit:

- **Instruments** make and shape sound.
- **Commands** say what happens, and when.

Everything in a project is one or the other. A synth, an effect, the mixer: instruments. A note,
a knob movement, a tempo change, "play this pattern here": commands. Whatever a DAW usually adds
as a feature is here a view of these two, or content made from them.

## The rules that keep it honest

- Instruments do not know what time it is. All "when" lives in commands.
- The same project always makes the same sound.
- Patterns are commands that play commands, so structure nests as deep as the music needs.
- Sound that has no shorter description (a recorded voice) is material: held by an instrument, or sent into one by a command,
  played by a command.

## What it looks like

A project is a folder of plain files that a person or an AI can read, edit and compare. The
files are the project; nothing else holds it.

```
my-song/
  graph              how the instruments are wired
  nodes/
    bass.node        a synth, as code
    echo.node        an effect, as code
    voice.node       a sampler holding a sound
  score/
    song.pat         the root pattern: plays the others
    verse.pat
    chorus.pat
  sounds/
    voice-01.wav     recorded material
```

A pattern is a list of commands in time (the exact notation is not fixed):

```
0.0   bass   note G2  vel 0.8  len 1
4.0   echo   ramp feedback 0.4 -> 0.8  over 8
8.0   voice  play
```

An instrument is code that anyone can read, change and write, you or an AI.

**First, only the files.** The first version has no editors: you write the files, by hand or
with an AI, and the DAW plays, renders and measures them.

**Later, views.** A window with the instruments' graph on one side and the commands on the
other, your sounds at hand to play and drag in. The familiar editors (piano roll, tracker,
automation, waveforms) are views of the same commands: drawings of the files. A few edits can be
made in them by hand (notes drawn, knobs turned, blocks moved), written to the files at once: not
to compose there, but to show an AI the details.

```
┌──────────┬───────────────────────┬──────────────────────────────┐
│ SOUNDS   │ INSTRUMENTS           │ COMMANDS        verse.pat    │
│          │                       │ [piano] tracker curves waves │
│  kick    │  bass ──▶ echo ──┐    │                              │
│  pad     │                  ▼    │  ████        ██████          │
│  voice   │  keys ────────▶ out   │        ████                  │
├──────────┴───────────────────────┴──────────────────────────────┤
│ song.pat   │ intro │ verse │ verse │ chorus │ verse │ outro │   │
└─────────────────────────────────────────────────────────────────┘
```

## AI-friendly

An AI works the way a person does, through the same instruments and commands, and can do
everything a person can. It can listen: any part of a project can be rendered and measured, so
it checks its own work. What it does is visible and can be undone.

The DAW does not need an AI of its own. It needs to be the best place for any AI to make music.

## Minimal

The app is small: it runs instruments, edits commands, and renders. Everything else is content.
When something new is wanted, the first question is whether it can be an instrument, a command or
a tool over the files, before it becomes a feature.

## The goal

Someone opens it with an AI at their side, describes or plays what they want, and ends with a
song that is entirely theirs: every sound and every note open to inspection and change.
