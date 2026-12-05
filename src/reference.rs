//! `plaindaw reference`: everything a person or an AI needs to write a project. The tables of
//! built-in values and functions come from the language itself, and every example in it is
//! checked by the tests, so it says what the program does.
//!
//! Handed to an AI (`plaindaw reference`, the window's "Copy the reference"), it starts with where
//! things are: the program is installed nowhere, so an AI must call it by its path, and must know
//! which folder is the song.

use std::path::Path;

use crate::lang::compile::{builtins, Kind, FUNCTIONS};
use crate::{platform, starter};

/// The reference for an AI: where this program and the song are, how to work on it (by running
/// commands, or by writing the files for the person to save), then the reference.
pub fn for_ai(song: Option<&Path>) -> String {
    let song = song.map(|s| std::path::absolute(s).unwrap_or_else(|_| s.to_path_buf()));
    format!("{}\n{}", whereabouts(&platform::program(), song.as_deref(), &platform::songs_folder()), reference())
}

/// A path as a terminal takes it: in quotes, so spaces and backslashes stay as they are.
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

fn whereabouts(program: &Path, song: Option<&Path>, songs: &Path) -> String {
    let run = quoted(program);
    let powershell = if cfg!(windows) { format!(" (in PowerShell, put `&` before it: `& {run} help`)") } else { String::new() };
    let (the_song, check) = match song {
        Some(song) => (format!("The song is the folder `{}`: its files are the song.", song.display()), quoted(song)),
        None => {
            let new = quoted(&songs.join("NAME"));
            (format!("Songs are folders in `{}`; `{run} new {new}` starts one.", songs.display()), new)
        }
    };
    format!(
        // (one line a paragraph: the paths make lines of any length)
        r#"# Working on a song with PlainDAW

`plaindaw`, wherever this reference says it, is this program: `{program}`. It is installed nowhere, so run it by that path: `{run} help`{powershell}.

{the_song} If these paths do not exist where you are (a container, another machine), the song is the folder you were given.

- **If you can run commands**, work in the song's folder: write its files, then `{run} check {check}` says what is wrong, if anything, and `{run} help` lists every command (to render the song, to measure it, to hear which notes come out). The person may have the window open on the song: it plays each file as soon as it is saved. The person can also change a few things there (a note drawn, moved or deleted, a knob's starting value, a pattern played somewhere, a new pattern, a node's file copied), written into the files at once: read a file again before you write it whole, or you write over what they did.
- **If you have only a file the person linked** (in a container, say), that file is your terminal in the song's folder: it says at its top how it works.
- **If you cannot** (in a chat), answer with each file you write or change, whole, under its path in the song (`nodes/pad.node`, `score/verse.pat`), for the person to save in the song's folder.
"#,
        program = program.display()
    )
}

fn table(kind: Kind) -> String {
    builtins(kind)
        .iter()
        .map(|(name, _, writable, what)| format!("- `{name}`{}: {what}\n", if *writable { " (set it)" } else { "" }))
        .collect()
}

fn example(lang: &str, path: &str) -> String {
    shown(lang, path, starter::file(path))
}

fn shown(lang: &str, path: &str, text: &str) -> String {
    format!("`{path}`:\n\n```{lang}\n{text}```\n")
}

/// Examples beyond the starter song's, checked as its are.
const PAD: &str = "# A pad: seven saws a little apart, made in a loop.
in notes
out audio
knob spread 0 .. 1 = 0.4
knob cutoff 200 .. 12000 = 3000 hz
voices 6

fn cents(c) = pow(2, c / 1200)

voice {
  var phase[7] = noise() * 0.5 + 0.5
  let detune = [-22, -14, -7, 0, 7, 14, 22]
  filter f
  env amp
  let sum = 0
  for i in 0 .. phase.length - 1 {
    let step = freq * cents(detune[i] * spread) / rate
    phase[i] = wrap(phase[i] + step)
    sum += blsaw(phase[i], step)
  }
  out = f.lp(sum / 7, cutoff, 0.8) * amp.adsr(0.3, 0.5, 0.7, 1.2) * vel * 0.25
}
";

const LEAD: &str = "# A mono lead: a note that comes while one is held takes it over and slides to its pitch.
in notes
out audio
legato
knob slide 0 .. 0.5 = 0.08 s

voice {
  var phase = 0
  filter f
  env amp
  let step = mtof(glide(slide)) / rate
  phase = wrap(phase + step)
  let bright = legato == 1 ? 1500 : 1500 + 3000 * exp(-since * 8)
  out = f.lp(blsquare(phase, step), bright, 2) * amp.adsr(0.005, 0.2, 0.7, 0.15) * 0.25
}
";

const DUCK: &str = "# Ducks what comes in while the kick sounds: a compressor keyed by the kick
# (the graph: `kick -> duck.key`).
in audio
out audio
side key
knob depth 0 .. 1 = 0.7
knob recover 0.01 .. 1 = 0.15 s

process {
  var level = 0
  let k = max(abs(key.l), abs(key.r))
  level = k > level ? k : level * exp(-1 / (recover * rate))
  out = in * (1 - depth * min(1, level * 3))
}
";

pub fn reference() -> String {
    let graph = format!("```\n{}```\n", starter::file("graph"));
    let functions: String = FUNCTIONS.iter().map(|(name, args, what)| format!("- `{name}({args})`: {what}\n")).collect();
    format!(
        r#"# PlainDAW reference

A project is two kinds of things. **Instruments** (nodes) make and shape sound. **Commands**
(patterns) say what happens, and when. Everything is a plain file in one folder:

```
my-song/
  graph            how the nodes are wired
  nodes/*.node     the instruments, as code
  score/*.pat      the patterns of commands; score/song.pat is the song
  sounds/*.wav      recorded sound (any folder inside the project will do)
  lib/*.lib        code shared by nodes: functions and objects (any folder will do)
```

Write the files, then: `plaindaw check my-song`, `plaindaw render my-song`, `plaindaw measure my-song`.
Mistakes come back as `file:line:column: what is wrong`. To check that a part is what it should
be, listen to it: `plaindaw measure my-song --node bass --notes` gives the notes heard;
`plaindaw compare` gives where an edit changed the sound.

## The graph

One line per path the sound takes: `a -> b -> out` sends a's sound into b, and b's into `out`, the
sound you hear. Several sounds going into one node are added. A node that receives sound needs
`in audio`. `a -> b.key` sends a's sound into b's side input `key` instead (see `side`): b hears
it apart from what comes in (a compressor keyed by the kick). Sound may go round in a circle (an
echo fed back through a distortion: `echo -> drive -> echo`, or a node into itself): the wire
that closes the circle brings what was made a sample before, so keep the gain round it below 1. A
node that no path brings to `out` is not heard. Each node is a file of its own: several alike
are copies of the file (`nodes/send2.node`), what they share in a library. `#` starts a comment.

{graph}
## Nodes

A node is a file `nodes/NAME.node`; its name is the file's name. It is made of declarations, one
a line, and up to two blocks of code:

- `in notes`: it is given notes: each to a `voice`, and all of them, held, to its sound code
  (`note_count()`, `note_pitch(k)` …): a node with no `voice` plays its notes its own way. Or
  `in audio`: it takes sound (from the graph, and the recordings `feed` sends it).
- `out audio`: it makes sound. Every node has it.
- `knob NAME MIN .. MAX = START [unit]`: a value that commands set or ramp, and the code reads.
  The unit is only a word for people (hz, s, db). `knob octave -2 .. 2 = 0 step 1` takes only
  MIN, MIN + STEP, … up to MAX (the steps land on MAX; commands only `set` it).
- `knob NAME CHOICE | CHOICE … = CHOICE`: one of named choices, as in
  `knob wave sine | saw | square = saw`. The code reads 0 for the first, 1, 2 …; commands only
  `set` it, by name (`set wave square`).
- `expression NAME MIN .. MAX = START [unit]`: a value of each note's own (pressure, timbre, …),
  START at every note's start; commands to one note set or ramp it (see Patterns), and a voice
  reads it.
- `voices N`: how many notes it plays at once (1 to 64, 8 if not said). When all are busy, a new
  note takes the one that has sounded longest.
- `sound NAME "path/in/the/project.wav"`: recorded sound the code can read. Several as one:
  `sound piano ["sounds/c3.wav", "sounds/eb3.wav", "sounds/gb3.wav"]` (the list may go over lines),
  each read as `piano[k]` (k worked out as the sound plays, round past the end; one known when
  the code is read must be one of them), `piano.count` of them.
- `side NAME`: a side input. The graph sends sound to it as `kick -> comp.NAME`; the sound code
  hears it as `NAME` (this side), `NAME.l` and `NAME.r`. A node may have several.
- `legato`: one note at a time, and a note that starts while another is held (or just as it ends)
  takes its voice over: the voice's state goes on (no new attack), `pitch`, `freq` and `vel`
  change, `since` starts again from 0, and `legato` is 1. `glide(seconds)` slides to the new pitch.
- `fn NAME(a, b) = VALUE`: a function of the node's own, for both blocks, as in
  `fn cents(c) = pow(2, c / 1200)`; or with a body in braces: `let`s, one a line, then on the last
  line what it gives. It sees its own values, the knobs and the built-in values (not the block's
  state). It is written out where it is used: it costs nothing to call, and cannot call itself.
- `object NAME {{ … }}`: a kind of state of the node's own, as `filter` is a built-in one (see
  Objects).
- `use "lib/NAME.lib"`: the functions and objects of a library, a file of `fn`s and `object`s
  (and `use`s) inside the project, become the node's. A mistake in one is given at its own line.
- `voice {{ … }}`: the code for one note. It runs once per sample for every sounding note.
- `process {{ … }}`: the node's sound code. It runs once per sample for each side, left then
  right, each side with its own state. Without it, the node's sound is its voices' sum. For an
  effect whose sides feed each other (a ping-pong echo), work out both sides in each run, from
  `inl` and `inr`, with state for both, and give this side's: `out = lane == 0 ? left : right`.

### Voices

A note starts a voice: its state (`var`, `delay`, `filter`, `env`) starts fresh, with `pitch`,
`freq` and `vel` set. Each sample the voice sets `out` (and `pan`), or `outl` and `outr`. `gate`
is 1 while the note is held and turns 0 after its length; the voice goes on sounding (a release)
until it ends: with `end`, when all its `env`s have finished their release, or when it has been
quiet (below -80 dB) for 50 ms after the gate closed. `play` starts a voice too, at pitch 60 (C4),
with `from` set: that is how a sound is played.

Built-in values in a voice:

{voice}
### The sound code

The sound code runs once a sample for each side, unless it sets `outl` and `outr`: then once a
sample for both, reading `inl`, `inr`, `voicesl`, `voicesr` (and `key.l`, `key.r`), with state for
both in one place (a ping-pong echo, mid and side, stereo width).

Built-in values in `process`:

{process}
### Code

- `var NAME = VALUE`: state, kept from sample to sample. It starts with VALUE when the context
  starts (at a note's start in a voice; when the song starts in `process`).
- `delay NAME SECONDS`: a delay line holding up to SECONDS. `NAME.write(x)` adds a sample;
  `NAME.read(seconds)` gives what was written that long ago (read before you write: 1 sample is the
  least). It moves on with each write, not with time: a sample not written is not there.
- `filter NAME`: a filter. `NAME.lp(x, cutoff, q)` low-pass, `.hp` high-pass, `.bp` band-pass (at
  its centre it gives q times what comes in: divide by q for the same level), `.notch`, `.allpass`
  (the phase turned, the level kept: for phasers and diffusion); cutoff in Hz, q from 0.05 (0.7 is
  flat). For EQ, with a gain in dB: `NAME.peak(x, freq, q, db)` (a bell),
  `.lowshelf(x, freq, q, db)`, `.highshelf(x, freq, q, db)`. Each call moves it on one sample: call
  it once a sample.
- `env NAME` (in a voice): `NAME.adsr(attack, decay, sustain, release)` gives an envelope 0 to 1
  that follows `gate` (times in seconds, sustain 0 to 1); `NAME.done` is 1 once its release is over.
  Each call moves it on one sample.
- A call that does not happen (in an `if`, or a side of `? :`, not taken) leaves the filter,
  envelope or delay as it was: it goes on from there at its next call, as if the samples between
  had not been. `&&` and `||` work out both their sides, so a call in one always happens.
- `let NAME = VALUE`: a name for a value, this sample only.
- `NAME = VALUE`: sets a `var`, a `let`, or a value marked "set it". `NAME += VALUE` adds to it;
  `-=`, `*=` and `/=` likewise.
- `if CONDITION {{ … }} else if … {{ … }} else {{ … }}`
- `for i in A .. B {{ … }}`: the block for i = A, A + 1, … B, both ends included (none when B < A).
  It runs as the sound plays, i a value then. A short loop is written out when the code is read
  instead: one whose A and B are known then (numbers, lengths, `let`s of numbers), while the
  loops written out in its block make 64 passes at most in all (taken in the order they come). In
  one written out, i is a number in each pass: an index of i is checked against the array's end
  before anything plays, and the loop costs nothing of its own. Either way, the sound is the
  same.
- `while CONDITION {{ … }}`: the block again and again while CONDITION is not 0. `break` leaves
  the loop; `continue` goes on to its next pass. A run of a block that makes more than 4000000
  passes back to a loop's start is stopped there (a loop that does not end), and that code runs
  no more: a voice ends, the sound code goes silent; the render says so.
- `end`: the voice stops.

Arrays: state of many places (oscillators, partials, grains, bands, buffers, frames, tables):

- `var NAME[N] = VALUE`: N places (up to 1048576), every one starting at VALUE (worked out once).
  `var NAME = [A, B, C]` starts them at those values.
- `let NAME = [A, B, C]`: an array for this sample (a table of numbers costs nothing to keep).
- `NAME[i]` is a place, 0 the first; `NAME[i] = VALUE` sets one (`+=` and the rest too);
  `NAME.length` is how many. An index known when the code is read (a number, a loop's counter)
  must be inside the array, or it is a mistake; one worked out as the sound plays comes round past
  the end (-1 is the last), as for a wavetable: `table[floor(phase * table.length)]`.
- `filter NAME[N]`, `delay NAME[N] SECONDS`, `env NAME[N]`: N of them. Use one as
  `NAME[i].lp(…)`: i known when the code is read must be one of them (0 to N - 1); one worked out
  as the sound plays comes round past the end, as for arrays (a grain picks its filter so).

### Objects

An object is state and the code that works on it, declared once and used as often as wanted (an
allpass, an envelope follower, a comb, a grain), as the built-in `filter` is:

```
object allpass {{
  delay d 0.1
  fn run(x, t, g) {{
    let y = d.read(t)
    let v = x + g * y
    d.write(v)
    y - g * v
  }}
}}
```

- Its state comes first: `var`s, arrays, `delay`, `filter`, `env` (then it is for a voice), and
  objects of other kinds (`allpass ap[4]`), each worked out once, when its block's state starts.
- Then its methods: `fn NAME(a, b) {{ … }}`, statements that may set its state and their own
  `let`s, and on the last line what it gives (when that is a value; else 0). A method sees its
  values (read, not set), its object's state, the knobs, the built-in values (read) and the
  functions; not the block's state.
- A block declares objects at its top, like a `filter`: `allpass ap` or `allpass ap[8]`, each with
  its own state, and calls them: `ap.run(x, 0.005, 0.7)`, `ap[i].run(…)`. `ap.length` is how many.
  Which one may be worked out as the sound plays (round past the end).
- A method is written out where it is called, as a function is: it costs what its code costs, and
  cannot call itself.

Whatever is known when the code is read is worked out then (a `let` of numbers never set again,
`2 * pi`, `ratios.length - 1`), and only what changes with the sound is left to run.

State is declared at the top level of its block, not inside an `if` or a loop. A knob is read
like a value; only commands change it.

Values are numbers. `+ - * / %` (the remainder never negative), `< <= > >= == !=` give 1 or 0,
`&& || !`, `CONDITION ? A : B`; bits with `bitand`, `bitor`, `bitxor`, `bitnot`, `shl`, `shr`. A
sound declared in the node: `NAME.read(seconds)` (both sides mixed), `NAME.l(seconds)`, `NAME.r(seconds)`
(between samples by straight lines), `NAME.length` in seconds; and exactly, sample by sample:
`NAME.l_at(i)`, `NAME.r_at(i)`, `NAME.frames`, `NAME.rate` (of several, `NAME[k].read(…)` and
the rest). Every sound also has a number: a node's sounds are numbered from 0 in the order they
are declared, each of several its own (`NAME.id`, `NAME[k].id`; `sound_count()` how many); the
functions `sound_read(id, seconds)`, `sound_l`, `sound_r`, `sound_l_at(id, i)`, `sound_r_at`,
`sound_length(id)`, `sound_frames(id)`, `sound_rate(id)` read one by its number (round past the
last), so that code handed numbers (a library's object: a sampler given the first sound's number
and how many) reads any node's sounds.

Working on a window of samples at once (spectral processing, convolution with a long response):
keep the samples in an array, and at the frame's time, `fft(re, im)` turns two arrays (the real
and imaginary parts, of one power-of-two length) into their spectrum in place, and `ifft(re, im)`
back (scaled by 1/length). Windows, overlap, hops, bins and partitions are the code's own to
write, with loops that run as the sound plays.

Functions:

{functions}
A phase for `sine`, `saw`, `square` and `tri` goes from 0 to 1 once per cycle:
`phase = wrap(phase + freq / rate)`.

Examples:

{bass}
{echo}
{kick}
Arrays and a loop, and a function:

{pad}
A note that takes over the one before, sliding to it:

{lead}
A side input:

{duck}
### Cost

What a node costs is the time its code takes, every time it runs: `plaindaw measure` gives it for
each node, as a share of the time the sound lasts (100% is all of it: live, keep the whole song
well below). Code runs this often each second, at 48000 samples a second:

- a `voice`: 48000 times for each note sounding;
- `process` without `outl`/`outr`: 96000 times (once for each side, each with its own state);
  with them, 48000.

So a run that takes 10 µs costs 48% as a stereo `process` (`outl`/`outr`), 96% as a `process` run
for each side, and 48% for each note in a voice. What things take, roughly (compiled, on one core
of a recent laptop; an older or slower machine takes longer, and `--interpret` about ten times
longer):

- a pass of a loop run as the sound plays: about 1 ns of its own, plus its body;
- `+ - * / < == && ? :` and the like: under 1 ns; `%`: about 1.5 ns;
- reading or setting an array's place: about 1 ns;
- `sin`, `cos`, `sine`, `exp`, `pow` and the like: 10 to 15 ns; `noise()`: about 2 ns;
- a filter call: about 10 ns (about 25 when its cutoff, q or gain changed since its last call);
- a delay's read: about 12 ns;
- `fft` or `ifft`: about 3 µs at 256 points, 11 µs at 1024, 57 µs at 4096, 290 µs at 16384,
  each time it is called.

A direct convolution with a response N samples long is N passes a sample: 4096 passes of a
multiply and add cost about 90% as a `process` for each side (150% with a `%` in the index). The
same with `fft` (overlap-add in frames, or a long response in partitions) costs a few %. What is
too slow to play live still renders.

## Patterns

A pattern is a file `score/NAME.pat`: one command a line, `TIME TARGET VERB …`, the time in beats
from the pattern's start (decimals allowed, lines in any order). `length BEATS` on a line of its
own gives the pattern's length, and cuts what sounds past it (notes, voices, recordings end
there); otherwise it ends where its last command ends. The song is the pattern `song`, played
from beat 0.

- `TIME NODE note PITCH [vel V] [len BEATS]`: a note. PITCH is a name, `C4`, `F#2`, `Bb3` (C4 is
  middle C, note number 60), or a note number. vel 0 to 1 ({note_vel} if not said); len {note_len} beat if not said.
- `TIME NODE play [from SECONDS] [len BEATS] [vel V] [transpose N]`: starts a voice at
  pitch 60 (or N from it), with `from` set (for a sound); without `len` it sounds until it ends
  itself.
- `TIME NODE feed "sounds/NAME.wav"`: sends the whole recording into NODE, one that takes sound
  (`in audio`), added to what the graph brings it, as it is: no command changes it (a pattern's
  `transpose` and `vel` neither); only where its pattern ends cuts it. A node that declares the sound (`sound`) plays it as an
  instrument instead (notes, pitches, slices).
- `TIME NODE set KNOB VALUE`: the knob takes the value at once (a knob of choices: its name).
- `TIME NODE ramp KNOB [FROM] -> TO over BEATS [linear|exp|smooth]`: the knob moves from FROM
  (or from where it is) to TO. `exp` is even in ratios (for frequencies), `smooth` eases in and out.
- A value in beats: `set KNOB VALUE beat`, `ramp KNOB [FROM] -> TO beat over BEATS` (`beats` too).
  The knob is given seconds (the code never sees beats): that many beats at the tempo of the
  moment, and again at every tempo change, until a command gives it seconds again. So
  `0 echo set time 0.75 beat` keeps the echo a dotted eighth whatever the tempo does. It is held
  inside the knob's range (the render says when it was not).
- `TIME PATTERN play [len BEATS] [transpose SEMITONES] [vel V]`: plays another pattern there,
  once: played again, it is another `play` line at its beat (the score is flat: each time a pattern
  plays is a line, so that each can be changed on its own); `transpose` moves
  every note it plays, at any depth, that many semitones (transposes add up; `play` on a node
  starts its voice that many from 60); `vel` scales every note's velocity (scales multiply). `len` cuts it: commands from that beat on are
  left out and notes are shortened to it.
- `TIME clock tempo BPM`: the tempo from that beat on (120 until the first). Tempo commands count
  wherever they are, in any pattern.
- `TIME clock ramp tempo [FROM] -> TO over BEATS [linear|exp|smooth]`: the tempo moves to TO over
  that many beats, as a knob's ramp (from where it is, without FROM); a tempo command cuts one
  still going. Notes, knobs in beats and the playhead follow it; recordings never change.

Commands to one sounding note: name it with `as NAME` at the end of its line, then send it
commands, in the same pattern, at its time or after (each time the pattern plays, its own notes):

- `TIME NAME bend SEMITONES [over BEATS] [linear|smooth]`: its pitch moved that far from its own
  (`bend 0` takes it back), at once or over BEATS. The voice's `pitch` and `freq` follow.
- `TIME NAME set VALUE V`, `TIME NAME ramp VALUE [FROM] -> TO over BEATS [shape]`: one of its node's
  `expression`s, for this note only.

```
0 lead note C4 len 4 as a
1 a bend 2 over 0.5 smooth
2 a ramp press -> 1 over 2
```

Every time is in beats; the tempo turns beats into seconds. Instruments see only seconds.

Examples:

{song}
{bassline}
## Rules that hold everywhere

- The same files always make the same sound: `noise()` is seeded from the node's name and the
  voice.
- An instrument does not know the time in the song: all of "when" is in the patterns.
- A value that is not a number (a division by zero) never goes further: the node's sound is
  silence there, and the render says so.
- After the music ends, the render goes on while there is sound (an echo, a release), at most 10
  seconds, and ends when it has been silent for 0.2 seconds.
- Playing from a beat (or looping back to one, or a new version of the files taking over) goes on
  from there: knobs as the commands before it left them, and the notes that would be sounding
  there started at once, with `from` how far into them it is. What was sounding goes on, let go.
- Live sound goes through a guard that keeps it below full scale (it says when it acts); a render
  is never changed by it.

## The program

- `plaindaw new FOLDER`: a starter project (the examples above).
- `plaindaw check FOLDER`: reads every file and says what is wrong, every file's first mistake.
- `plaindaw render FOLDER [-o FILE.wav] [--pattern NAME] [--tempo BPM] [--node NAME] [--note PITCH [--len BEATS] [--vel V]] [--bits 16|24|32] [--rate HZ]`:
  writes a WAV file (FOLDER/render.wav if not said; 32-bit float if not said). `--pattern` plays
  one pattern instead of the song, with its own commands only (the song's tempo and settings are
  in the song's commands: `--tempo` gives the tempo until a tempo command, 120 if not said);
  `--node` gives only that node's sound (in the song, or with `--note`, alone, playing one note).
- `plaindaw export FOLDER NAME [--bits 16|24|32] [--rate HZ]`: the whole song, as `render` makes
  it, kept as a sound of the song: `sounds/exports/NAME.wav`, under the name you give it (a name
  used before: replaced). The window lists it with the other sounds; a node can play it.
- Instruments run compiled to native code. `--interpret` (for render, measure, compare, play)
  runs them interpreted instead: the same sound to the bit, slower (a check, and the reference).
- `plaindaw measure FOLDER [the same choices] [--json]`: renders and gives numbers: length, peak,
  level, pitch, brightness, and the cost: how much of the time the sound lasts it took to render,
  in all and for each node (below 100% it can play live; keep it well below). A WAV file can be
  measured too: `plaindaw measure sounds/voice.wav`.
  - `--over BEATS`: a row for each stretch of that many beats (peak, level, brightness, pitch).
  - `--notes`: the notes heard, one after another, with their beat, pitch, level and length. A
    note is heard where the sound rises sharply or its pitch moves and stays moved; one at a time
    (a chord is heard as one sound; the same note again without a dip is not heard again). Listen
    to one node with `--node` to check a part.
  - `--partials`: the strongest frequencies (16 at most, within 60 dB), from where it is loudest
    over 0.68 s, with their levels, nearest notes and ratios to the lowest: to tune a sound
    (inharmonic, FM) and catch a pitch an octave off. Best on one note: `--node bell --note C4`.
  - `--decay`: when it is loudest, how long it took to get there, and how long after that until
    it is last 20, 40 and 60 dB below (for tails and reverbs).
  - `--bands`: each octave band's share of the energy, 31.5 Hz to 16 kHz.
  - `--samples FROM TO`: the samples from FROM to TO seconds as numbers (frame, left, right; 20000
    at most at once): any analysis of your own, on a render or a sound, as text.
  `--over` takes any stretch (`--over 0.01`: 5 ms at 120 BPM). Each of these with `--json` too;
  through the linked file as well, on the song or on a favourite's sound file.
- `plaindaw compare A B`: where two versions differ, each a project folder (rendered now, with the
  same choices as render) or a WAV file: by beat, with the level and brightness on each side. To
  check an edit: `plaindaw render song -o before.wav`, edit, `plaindaw compare before.wav song`.
- `plaindaw tool normalize|reverse|cut|remove|silence|fade|gain SOUND.wav …`, `plaindaw tool mix`, and `plaindaw tool quantize
  PATTERN.pat --grid BEATS [--strength 0..1]`: edits done once, offline. A sound is written next
  to the old one (`NAME-normalized.wav` and so on) unless `-o` says where; quantize rewrites the
  pattern's times in place and leaves the rest of each line as it was. `cut` keeps the part from
  `--from` to `--to` (seconds); `remove` takes that part out; `silence` makes it silent (what
  follows staying where it is); `mix A.wav B.wav … [--at SECONDS…] -o OUT.wav` adds sounds
  together, each from its start (to comp: the good parts of several sounds, as one); `fade` takes `--in SECONDS` (from
  silence at the start) and `--out SECONDS` (to silence at the end); `gain` takes `--db DB`;
  `normalize` takes `--peak DB` (-1 if not said).
- `plaindaw sounds`: the person's favourite folders and files (made favourites in the window, on
  its Files page, where the person also records and edits): the sounds you may pick from, and
  PlainDAW files (`.node`, `.pat`, `.lib`, as from another song), outside the song. When there are
  none, ask the person to make their sample folders favourites. `plaindaw sounds find WORD…` gives
  the files there whose names hold every word (`find kick 808`); `plaindaw sounds list FOLDER` what
  a folder holds (folders, sound files with their lengths, PlainDAW files); `plaindaw measure FILE`
  hears a sound (WAV, AIFF, FLAC, MP3, OGG); `plaindaw sounds add SONG FILE [--as NAME]` copies one
  into the song, under a name not taken (the answer says which): a sound into `sounds/` (as WAV),
  for a node's `sound`; a `.node` into `nodes/`, a `.pat` into `score/`, a `.lib` into `lib/`, as
  it is. Only that file: what it uses (libraries, sounds, nodes) is copied the same way, if
  wanted.
- `plaindaw play FOLDER [--pattern NAME] [--tempo BPM] [--node NAME] [--from BEAT] [--to BEAT] [--loop] [--watch] [--device NAME] [--null]`:
  plays through the sound card. `--watch` plays the new version whenever a file changes, from the
  beat it was at; while the files have a mistake, it says so and the last good version goes on.
  `--null` plays nowhere (for a machine without a sound card). `plaindaw devices` lists the outputs.
- `plaindaw` alone (or a double-click on the program): the window, on its start page: the songs in
  the `songs` folder next to the program, a new one, any other folder.
- `plaindaw open FOLDER [--play] [--from BEAT] [--pattern NAME] [--node NAME] [--code|--view] [--theme soft|sharp|soft-dark|soft-light|sharp-dark|sharp-light] [--link FILE]`:
  the window, the files drawn and played, again whenever one changes. `--screenshot FILE.png` draws
  the window to a file and closes: a way to look at the views without a screen. `--link FILE`
  links a file to the song: a terminal in its folder for an AI that has only that file.
- `plaindaw reference [FOLDER]`: this text (with where the program and the song are).
"#,
        graph = graph,
        voice = table(Kind::Voice),
        process = table(Kind::Process),
        functions = functions,
        bass = example("node", "nodes/bass.node"),
        echo = example("node", "nodes/echo.node"),
        kick = example("node", "nodes/kick.node"),
        pad = shown("node", "nodes/pad.node", PAD),
        lead = shown("node", "nodes/lead.node", LEAD),
        duck = shown("node", "nodes/duck.node", DUCK),
        song = example("pat", "score/song.pat"),
        bassline = example("pat", "score/bassline.pat"),
        note_vel = crate::score::NOTE_VEL,
        note_len = crate::score::NOTE_LEN,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every example compiles: the reference cannot say what the program does not do.
    #[test]
    fn every_example_is_valid() {
        let text = reference();
        let mut count = 0;
        let mut rest = text.as_str();
        while let Some(at) = rest.find("```") {
            let after = &rest[at + 3..];
            let lang_end = after.find('\n').unwrap();
            let lang = &after[..lang_end];
            let body_end = after[lang_end..].find("```").unwrap() + lang_end;
            let body = &after[lang_end + 1..body_end];
            match lang {
                "node" => {
                    crate::node::compile_node("example", "example.node", body, None).unwrap();
                    count += 1;
                }
                "pat" => {
                    crate::score::parse_pattern("example", "example.pat", body).unwrap();
                    count += 1;
                }
                _ => {}
            }
            rest = &after[body_end + 3..];
        }
        assert_eq!(count, 8);
    }

    /// An AI is told the program and the song by their whole paths, quoted, spaces and all.
    #[test]
    fn says_where_things_are() {
        let program = Path::new("/home/a b/plaindaw/plaindaw");
        let text = whereabouts(program, Some(Path::new("/home/a b/plaindaw/songs/song-1")), Path::new("/x"));
        assert!(text.contains(r#"`"/home/a b/plaindaw/plaindaw" check "/home/a b/plaindaw/songs/song-1"`"#), "{text}");
        assert!(text.contains("The song is the folder `/home/a b/plaindaw/songs/song-1`"));
        let text = whereabouts(program, None, Path::new("/home/a b/plaindaw/songs"));
        assert!(text.contains(r#"new "/home/a b/plaindaw/songs/NAME""#), "{text}");
    }

    #[test]
    fn every_builtin_and_function_is_explained() {
        let text = reference();
        for kind in [Kind::Voice, Kind::Process] {
            for (name, ..) in builtins(kind) {
                assert!(text.contains(&format!("- `{name}`")), "{name}");
            }
        }
        for (name, ..) in FUNCTIONS {
            assert!(text.contains(&format!("- `{name}(")), "{name}");
        }
    }
}
