//! The project `plaindaw new` makes: a short song that uses every kind of file. The reference
//! shows these files as its examples, and the tests render them.

pub const FILES: [(&str, &str); 10] = [
    (
        "graph",
        "# Where the sound goes: `a -> b` sends a's sound into b. `out` is what you hear.
bass -> echo -> out
keys -> echo
kick -> out
hat -> out
",
    ),
    (
        "nodes/bass.node",
        "# A plucked bass: a sawtooth through a low-pass filter that closes after each note.
in notes
out audio
knob cutoff 40 .. 8000 = 900 hz
knob resonance 0.5 .. 8 = 1.2
knob decay 0.02 .. 2 = 0.25 s
voices 4

voice {
  var phase = 0
  filter f
  env amp
  phase = wrap(phase + freq / rate)
  let sweep = cutoff * (1 + 4 * exp(-age / decay))
  out = f.lp(saw(phase), sweep, resonance) * amp.adsr(0.003, decay, 0.6, 0.08) * vel * 0.3
}
",
    ),
    (
        "nodes/keys.node",
        "# Soft keys: two sines a little apart, slow to come and to go.
in notes
out audio
knob detune 0 .. 30 = 6 cents
knob attack 0.001 .. 4 = 0.4 s
knob release 0.01 .. 6 = 1.5 s
voices 8

voice {
  var a = 0
  var b = 0
  env amp
  let spread = pow(2, detune / 1200)
  a = wrap(a + freq * spread / rate)
  b = wrap(b + freq / spread / rate)
  out = (sine(a) + sine(b)) * 0.1 * vel * amp.adsr(attack, 0.5, 0.7, release)
  pan = sine(age * 0.25) * 0.4
}
",
    ),
    (
        "nodes/kick.node",
        "# A kick drum: a sine whose pitch falls fast, and a short click.
in notes
out audio
knob punch 0 .. 1 = 0.5
knob length 0.05 .. 1 = 0.35 s

voice {
  var phase = 0
  let f = 45 + 300 * exp(-age * 40)
  phase = wrap(phase + f / rate)
  let body = sine(phase) * exp(-age / length)
  let click = noise() * exp(-age * 300) * punch
  out = (body + click) * vel * 0.5
  if age > length * 6 {
    end
  }
}
",
    ),
    (
        "nodes/hat.node",
        "# A closed hi-hat: noise, high-passed, gone in a moment.
in notes
out audio
knob tone 3000 .. 16000 = 9000 hz

voice {
  filter f
  out = f.hp(noise(), tone, 0.8) * exp(-age * 60) * vel * 0.3
  pan = 0.3
  if age > 0.2 {
    end
  }
}
",
    ),
    (
        "nodes/echo.node",
        "# An echo: what comes in, again and again, a little darker and quieter each time.
in audio
out audio
knob time 0.01 .. 2 = 0.402 s
knob feedback 0 .. 0.95 = 0.4
knob mix 0 .. 1 = 0.3

process {
  delay line 2
  filter tone
  let echoed = line.read(time)
  line.write(in + tone.lp(echoed, 5000, 0.7) * feedback)
  out = in * (1 - mix) + echoed * mix
}
",
    ),
    (
        "score/song.pat",
        "# The song: the root pattern. It plays the others.
0  clock tempo 112
0  beat play        # beat.pat is 4 beats long: 32 beats of drums
4  beat play
8  beat play
12 beat play
16 beat play
20 beat play
24 beat play
28 beat play
0  bassline play    # bassline.pat is 8 beats
8  bassline play
16 bassline play
24 bassline play
16 chords play
24 chords play
24 echo ramp feedback 0.4 -> 0.75 over 6 smooth
30 echo ramp feedback -> 0.3 over 2
",
    ),
    (
        "score/beat.pat",
        "length 4
0   kick note C2
1   kick note C2 vel 0.7
2   kick note C2
3   kick note C2 vel 0.7
0.5 hat note C5 vel 0.5
1.5 hat note C5 vel 0.6
2.5 hat note C5 vel 0.5
3.5 hat note C5 vel 0.7
",
    ),
    (
        "score/bassline.pat",
        "length 8
0    bass ramp cutoff 600 -> 2400 over 8 smooth
0    bass note A1 len 0.5
0.75 bass note A1 len 0.25 vel 0.6
1.5  bass note C2 len 0.5
2    bass note A1 len 1
4    bass note F1 len 0.5
4.75 bass note F1 len 0.25 vel 0.6
5.5  bass note G1 len 0.5
6    bass note E1 len 1.5
",
    ),
    (
        "score/chords.pat",
        "length 8
0 keys note A3 len 3.5
0 keys note C4 len 3.5
0 keys note E4 len 3.5
4 keys note F3 len 3.5
4 keys note A3 len 3.5
4 keys note C4 len 3.5
",
    ),
];

pub fn file(path: &str) -> &'static str {
    FILES.iter().find(|f| f.0 == path).map(|f| f.1).unwrap_or_default()
}

/// Writes the starter project into `folder`, which must be new or empty.
pub fn write(folder: &std::path::Path) -> Result<(), String> {
    if folder.exists() && std::fs::read_dir(folder).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(format!("{} is not empty: a new project goes into a new folder", folder.display()));
    }
    for (path, text) in FILES {
        let full = folder.join(path);
        std::fs::create_dir_all(full.parent().unwrap())
            .and_then(|_| std::fs::write(&full, text))
            .map_err(|e| format!("{} could not be written: {e}", full.display()))?;
    }
    Ok(())
}
