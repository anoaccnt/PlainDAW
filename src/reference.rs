//! `opendaw reference`: everything a person or an AI needs to write a project. The tables of
//! built-in values and functions come from the language itself, and every example in it is
//! checked by the tests, so it says what the program does.
//!
//! Handed to an AI (`opendaw reference`, the window's "Copy the reference"), it starts with where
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
        r#"# Working on a song with openDAW

`opendaw`, wherever this reference says it, is this program: `{program}`. It is installed nowhere, so run it by that path: `{run} help`{powershell}.

{the_song} If these paths do not exist where you are (a container, another machine), the song is the folder you were given.

- **If you can run commands**, work in the song's folder: write its files, then `{run} check {check}` says what is wrong, if anything, and `{run} help` lists every command (to render the song, to measure it, to hear which notes come out). The person may have the window open on the song: it plays each file as soon as it is saved.
- **If you can write files but not run the program** (in a container that shares only the song's folder, say), run it through the window: when the person ticks "linked for an AI", the song's folder has a file `{link}`, and it says how.
- **If you cannot** (in a chat), answer with each file you write or change, whole, under its path in the song (`nodes/pad.node`, `score/verse.pat`), for the person to save in the song's folder.
"#,
        link = crate::link::FILE,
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
    format!("`{path}`:\n\n```{lang}\n{}```\n", starter::file(path))
}

pub fn reference() -> String {
    let graph = format!("```\n{}```\n", starter::file("graph"));
    let functions: String = FUNCTIONS.iter().map(|(name, args, what)| format!("- `{name}({args})`: {what}\n")).collect();
    format!(
        r#"# openDAW reference

A project is two kinds of things. **Instruments** (nodes) make and shape sound. **Commands**
(patterns) say what happens, and when. Everything is a plain file in one folder:

```
my-song/
  graph            how the nodes are wired
  nodes/*.node     the instruments, as code
  score/*.pat      the patterns of commands; score/song.pat is the song
  takes/*.wav      recorded sound (any folder inside the project will do)
```

Write the files, then: `opendaw check my-song`, `opendaw render my-song`, `opendaw measure my-song`.
Mistakes come back as `file:line:column: what is wrong`. To check that a part is what it should
be, listen to it: `opendaw measure my-song --node bass --notes` gives the notes heard;
`opendaw compare` gives where an edit changed the sound.

## The graph

One line per path the sound takes: `a -> b -> out` sends a's sound into b, and b's into `out`, the
sound you hear. Several sounds going into one node are added. A node that receives sound needs
`in audio`. Sound may not go round in a circle. A node that no path brings to `out` is not heard.
`#` starts a comment.

{graph}
## Nodes

A node is a file `nodes/NAME.node`; its name is the file's name. It is made of declarations, one
a line, and up to two blocks of code:

- `in notes`: it plays notes (it has a `voice`), or `in audio`: it takes sound (from the graph).
- `out audio`: it makes sound. Every node has it.
- `knob NAME MIN .. MAX = START [unit]`: a value that commands set or ramp, and the code reads.
  The unit is only a word for people (hz, s, db).
- `voices N`: how many notes it plays at once (1 to 64, 8 if not said). When all are busy, a new
  note takes the one that has sounded longest.
- `take NAME "path/in/the/project.wav"`: recorded sound the code can read.
- `voice {{ … }}`: the code for one note. It runs once per sample for every sounding note.
- `process {{ … }}`: the node's sound code. It runs once per sample for each side, left then
  right, each side with its own state. Without it, the node's sound is its voices' sum.

### Voices

A note starts a voice: its state (`var`, `delay`, `filter`, `env`) starts fresh, with `pitch`,
`freq` and `vel` set. Each sample the voice sets `out` (and `pan`), or `outl` and `outr`. `gate`
is 1 while the note is held and turns 0 after its length; the voice goes on sounding (a release)
until it ends: with `end`, when all its `env`s have finished their release, or when it has been
quiet (below -80 dB) for 50 ms after the gate closed. `play` starts a voice too, at pitch 60 (C4),
with `from` set: that is how a take is played.

Built-in values in a voice:

{voice}
### The sound code

Built-in values in `process`:

{process}
### Code

- `var NAME = VALUE`: state, kept from sample to sample. It starts with VALUE when the context
  starts (at a note's start in a voice; when the song starts in `process`).
- `delay NAME SECONDS`: a delay line holding up to SECONDS. `NAME.write(x)` adds a sample;
  `NAME.read(seconds)` gives what was written that long ago (read before you write: 1 sample is the
  least).
- `filter NAME`: a filter. `NAME.lp(x, cutoff, q)` low-pass, `.hp` high-pass, `.bp` band-pass,
  `.notch`; cutoff in Hz, q from 0.05 (0.7 is flat). Call it once per sample.
- `env NAME` (in a voice): `NAME.adsr(attack, decay, sustain, release)` gives an envelope 0 to 1
  that follows `gate` (times in seconds, sustain 0 to 1); `NAME.done` is 1 once its release is over.
- `let NAME = VALUE`: a name for a value, this sample only.
- `NAME = VALUE`: sets a `var`, a `let`, or a value marked "set it".
- `if CONDITION {{ … }} else if … {{ … }} else {{ … }}`
- `end`: the voice stops.

State is declared at the top level of its block, not inside an `if`. A knob is read like a value;
only commands change it.

Values are numbers. `+ - * / %` (the remainder never negative), `< <= > >= == !=` give 1 or 0,
`&& || !`, `CONDITION ? A : B`. A take's sound: `NAME.read(seconds)` (both sides mixed),
`NAME.l(seconds)`, `NAME.r(seconds)`, and `NAME.length` in seconds.

Functions:

{functions}
A phase for `sine`, `saw`, `square` and `tri` goes from 0 to 1 once per cycle:
`phase = wrap(phase + freq / rate)`.

Examples:

{bass}
{echo}
{kick}
## Patterns

A pattern is a file `score/NAME.pat`: one command a line, `TIME TARGET VERB …`, the time in beats
from the pattern's start (decimals allowed, lines in any order). `length BEATS` on a line of its
own gives the pattern's length; otherwise it ends where its last command ends. The song is the
pattern `song`, played from beat 0.

- `TIME NODE note PITCH [vel V] [len BEATS]`: a note. PITCH is a name, `C4`, `F#2`, `Bb3` (C4 is
  middle C, note number 60), or a note number. vel 0 to 1 ({note_vel} if not said); len {note_len} beat if not said.
- `TIME NODE play [from SECONDS] [len BEATS] [vel V] [times N]`: starts a voice at pitch 60, with
  `from` set (for a take); without `len` it sounds until it ends itself.
- `TIME NODE set KNOB VALUE`: the knob takes the value at once.
- `TIME NODE ramp KNOB [FROM] -> TO over BEATS [linear|exp|smooth]`: the knob moves from FROM
  (or from where it is) to TO. `exp` is even in ratios (for frequencies), `smooth` eases in and out.
- `TIME PATTERN play [len BEATS] [times N]`: plays another pattern there; `times` repeats it,
  each repeat its length (or `len`) after the last. `len` cuts it: commands from that beat on are
  left out and notes are shortened to it.
- `TIME clock tempo BPM`: the tempo from that beat on (120 until the first). Tempo commands count
  wherever they are, in any pattern.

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

- `opendaw new FOLDER`: a starter project (the examples above).
- `opendaw check FOLDER`: reads every file and says what is wrong, every file's first mistake.
- `opendaw render FOLDER [-o FILE.wav] [--pattern NAME] [--node NAME] [--note PITCH [--len BEATS] [--vel V]] [--bits 16|24|32] [--rate HZ]`:
  writes a WAV file (FOLDER/render.wav if not said; 32-bit float if not said). `--pattern` plays
  one pattern instead of the song; `--node` gives only that node's sound (in the song, or with
  `--note`, alone, playing one note).
- `opendaw measure FOLDER [the same choices] [--json]`: renders and gives numbers: length, peak,
  level, pitch, brightness, and the cost: how much of the time the sound lasts it took to render,
  in all and for each node (below 100% it can play live; keep it well below). A WAV file can be
  measured too: `opendaw measure take.wav`.
  - `--over BEATS`: a row for each stretch of that many beats (peak, level, brightness, pitch).
  - `--notes`: the notes heard, one after another, with their beat, pitch, level and length. A
    note is heard where the sound rises sharply or its pitch moves and stays moved; one at a time
    (a chord is heard as one sound; the same note again without a dip is not heard again). Listen
    to one node with `--node` to check a part.
- `opendaw compare A B`: where two versions differ, each a project folder (rendered now, with the
  same choices as render) or a WAV file: by beat, with the level and brightness on each side. To
  check an edit: `opendaw render song -o before.wav`, edit, `opendaw compare before.wav song`.
- `opendaw tool normalize|reverse|cut TAKE.wav …` and `opendaw tool quantize PATTERN.pat --grid
  BEATS [--strength 0..1]`: edits done once, offline. A take is written next to the old one
  (`NAME-normalized.wav` and so on) unless `-o` says where; quantize rewrites the pattern's times
  in place and leaves the rest of each line as it was. `cut` takes `--from` and `--to` in seconds;
  `normalize` takes `--peak DB` (-1 if not said).
- `opendaw play FOLDER [--pattern NAME] [--node NAME] [--from BEAT] [--to BEAT] [--loop] [--watch] [--device NAME] [--null]`:
  plays through the sound card. `--watch` plays the new version whenever a file changes, from the
  beat it was at; while the files have a mistake, it says so and the last good version goes on.
  `--null` plays nowhere (for a machine without a sound card). `opendaw devices` lists the outputs.
- `opendaw` alone (or a double-click on the program): the window, on its start page: the songs in
  the `songs` folder next to the program, a new one, any other folder.
- `opendaw open FOLDER [--play] [--from BEAT] [--pattern NAME] [--node NAME]`: the window, the
  files drawn and played, again whenever one changes. `--screenshot FILE.png` draws the window to
  a file and closes: a way to look at the views without a screen.
- `opendaw reference`: this text.
"#,
        graph = graph,
        voice = table(Kind::Voice),
        process = table(Kind::Process),
        functions = functions,
        bass = example("node", "nodes/bass.node"),
        echo = example("node", "nodes/echo.node"),
        kick = example("node", "nodes/kick.node"),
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
        assert_eq!(count, 5);
    }

    /// An AI is told the program and the song by their whole paths, quoted, spaces and all.
    #[test]
    fn says_where_things_are() {
        let program = Path::new("/home/a b/opendaw/opendaw");
        let text = whereabouts(program, Some(Path::new("/home/a b/opendaw/songs/song-1")), Path::new("/x"));
        assert!(text.contains(r#"`"/home/a b/opendaw/opendaw" check "/home/a b/opendaw/songs/song-1"`"#), "{text}");
        assert!(text.contains("The song is the folder `/home/a b/opendaw/songs/song-1`"));
        let text = whereabouts(program, None, Path::new("/home/a b/opendaw/songs"));
        assert!(text.contains(r#"new "/home/a b/opendaw/songs/NAME""#), "{text}");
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
