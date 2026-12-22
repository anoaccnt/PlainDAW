# PlainDAW

**A small music studio where a song is a folder of plain text files, so you and an AI can make music together.**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/window-dark.png">
  <img src="images/window-light.png" alt="PlainDAW playing a song: its sounds, its instruments wired together, a bassline as a piano roll, and the whole song along the bottom">
</picture>

Everything in a song is one of two things: an **instrument**, which makes or shapes sound, or a **command**, which says what happens and when. Both are text you can read, change and compare. The window draws them and plays every change as soon as it is saved.

**[Download for Linux](https://github.com/anoaccnt/PlainDAW/releases/latest/download/plaindaw-linux-x86_64.tar.gz)** · **[Download for Windows](https://github.com/anoaccnt/PlainDAW/releases/latest/download/plaindaw-windows-x86_64.zip)**

Unpack it, double-click `plaindaw`, and pick **New song**. (On Linux, if a double-click does nothing, run `./plaindaw` in a terminal.) There is nothing to install, and your songs stay in a folder next to the program.

## What a song looks like

An instrument is a few lines of code. This is a whole synth, `nodes/lead.node`:

```
in notes
out audio
knob cutoff 100 .. 8000 = 1200 hz

voice {
  var phase = 0
  filter f
  env amp
  phase = wrap(phase + freq / rate)
  out = f.lp(saw(phase), cutoff, 1.5) * amp.adsr(0.01, 0.2, 0.5, 0.3) * vel * 0.3
}
```

A pattern is a list of commands, each at its beat. This is `score/hook.pat`:

```
0  lead note A3 len 1
1  lead note C4 len 1
2  lead note E4 len 2
0  lead ramp cutoff 400 -> 4000 over 4
```

One line in the file `graph` wires it to what you hear: `lead -> out`. Patterns play other patterns, and the song is just the pattern at the top.

## Made for working with an AI

- **Any AI will do.** Choose **Menu → AI → Copy the reference**, paste it to your AI, and ask for a song. It has everything needed to write one.
- **It can check its own work.** Commands render the song and measure it: the notes heard, levels, brightness, and what an edit changed.
- **You stay in charge.** Move notes, turn knobs and arrange blocks in the window. Your changes go into the same files the AI reads.
- **It can stay in its own box.** An AI in a container can work through one linked file, and reaches only that song and the sound folders you choose.

## What's in it

- Synths, samplers and effects written as code and compiled to native code
- Piano roll, knob lanes, song arrangement and instrument graph, each with a switch to the file behind it
- Recording, a small sound editor, and a browser for your own samples
- Your computer's keys or a MIDI keyboard to play live, and a microphone or guitar through any effect
- The same song always gives the same sound

## From the terminal

```
plaindaw new my-song            a short starter song
plaindaw play my-song --watch   play it, and every change you save
plaindaw check my-song          what is wrong, if anything
plaindaw render my-song         the song as a WAV file
plaindaw help                   everything else
```

## Build it yourself

You need [Rust](https://rustup.rs), and on Linux the ALSA headers (`libasound2-dev` on Debian and Ubuntu).

```
cargo build --release
```

The program is then `target/release/plaindaw`. [vision.md](vision.md) says what PlainDAW is for, and [description.md](description.md) how it works inside.

## Licence

[GNU GPL, version 3 or later](LICENSE). Use it, change it and share it; what you share stays open source.
