//! The keys: what each one does, bound as the person likes (Menu → Keys) and kept in
//! `settings.txt` next to the program (`key.play = Space`). Note keys are matched by where they
//! are on the keyboard (a QWERTY's places, whatever the layout says), the others by what they say.
//! The defaults are svGUI's: the note keys chromatic, reading like text (a key a semitone, from the
//! number row's 1 on, then the Q, A and Z rows), F1 to F9 an octave, Shift+9 and Shift+0 an
//! octave down and up. Two other layouts, as svGUI's, are a click away: rows a fourth apart, and
//! the standard piano layout of most DAWs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

/// Whether the Menu waits for a key to bind (the keys then do nothing else).
pub static WAITING: AtomicBool = AtomicBool::new(false);

use egui::Key;

/// A key, with the modifiers held for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bind {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Bind {
    const fn plain(key: Key) -> Bind {
        Bind { key, ctrl: false, shift: false, alt: false }
    }

    const fn ctrl(key: Key) -> Bind {
        Bind { key, ctrl: true, shift: false, alt: false }
    }

    const fn shift(key: Key) -> Bind {
        Bind { key, ctrl: false, shift: true, alt: false }
    }

    /// As it is said and written: `Ctrl+Shift+Z`.
    pub fn said(&self) -> String {
        let mut s = String::new();
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                s.push_str(name);
            }
        }
        s + self.key.name()
    }

    /// As it is shown: its key by its symbol where it has one (`-`, not `Minus`).
    pub fn shown(&self) -> String {
        let said = self.said();
        let name = self.key.name();
        // (the arrows' symbols are not in every font: their names, then)
        let symbol = match self.key {
            Key::Minus => "-",
            k => Some(k.symbol_or_name()).filter(|s| s.is_ascii()).unwrap_or(name),
        };
        format!("{}{symbol}", &said[..said.len() - name.len()])
    }

    pub fn parse(text: &str) -> Option<Bind> {
        let mut bind = Bind::plain(Key::Space);
        let mut rest = text.trim();
        loop {
            if let Some(r) = rest.strip_prefix("Ctrl+") {
                bind.ctrl = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Shift+") {
                bind.shift = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Alt+") {
                bind.alt = true;
                rest = r;
            } else {
                break;
            }
        }
        bind.key = Key::from_name(rest)?;
        Some(bind)
    }

    /// Whether a key event is this one. `place`: by where the key is (note keys), else by what it
    /// says.
    fn is(&self, key: Key, physical: Option<Key>, m: &egui::Modifiers, place: bool) -> bool {
        let k = if place { physical.unwrap_or(key) } else { key };
        k == self.key && m.command == self.ctrl && m.shift == self.shift && m.alt == self.alt
    }
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act {
    Play,
    Undo,
    Redo,
    Delete,
    OctaveDown,
    OctaveUp,
    /// An octave for the note keys, 0 to 8.
    Octave(u8),
    /// A note key: semitones above the octave's C, 0 to [`NOTES`].
    Note(u8),
    /// The sound card's input heard through the instrument picked: while held, or (as Menu →
    /// Sound says) on and off at each press.
    Input,
}

/// The highest note key: four octaves above the octave's C (as svGUI's).
pub const NOTES: u8 = 47;

/// The four main rows of a keyboard, left to right, by where their keys are (a QWERTY's names).
const ROWS: [&[Key]; 4] = {
    use Key::*;
    [
        &[Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9, Num0, Minus, Equals],
        &[Q, W, E, R, T, Y, U, I, O, P, OpenBracket, CloseBracket],
        &[A, S, D, F, G, H, J, K, L, Semicolon, Quote],
        &[Z, X, C, V, B, N, M, Comma, Period, Slash],
    ]
};

/// The ways the note keys can lie on the keyboard (svGUI's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// A key a semitone, reading like text: the number row from C, then the Q, A and Z rows.
    Chromatic,
    /// A key a semitone along each row, each row a fourth above the one below (the Z row lowest).
    Fourths,
    /// The standard piano layout of most DAWs: the Z row the lower octave (its black keys on the A
    /// row), the Q row the upper.
    Piano,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Chromatic, Layout::Fourths, Layout::Piano];

    pub fn said(&self) -> &'static str {
        match self {
            Layout::Chromatic => "Chromatic: like reading, from the number row down",
            Layout::Fourths => "Chromatic: rows a fourth apart",
            Layout::Piano => "Piano",
        }
    }

    /// The note keys (semitone, key), in this layout.
    pub fn keys(&self) -> Vec<(u8, Key)> {
        use Key::*;
        let mut out = Vec::new();
        match self {
            Layout::Chromatic => {
                let mut n = 0u8;
                for row in ROWS {
                    for k in row.iter() {
                        if n <= NOTES {
                            out.push((n, *k));
                        }
                        n += 1;
                    }
                }
            }
            Layout::Fourths => {
                for (r, row) in ROWS.iter().enumerate() {
                    let start = (3 - r) as u8 * 5;
                    out.extend(row.iter().enumerate().map(|(i, k)| ((start + i as u8).min(NOTES), *k)));
                }
            }
            Layout::Piano => {
                const LOW: [Key; 15] = [Z, S, X, D, C, V, G, B, H, N, J, M, Comma, L, Period];
                const HIGH: [Key; 17] = [Q, Num2, W, Num3, E, R, Num5, T, Num6, Y, Num7, U, I, Num9, O, Num0, P];
                out.extend(LOW.iter().enumerate().map(|(i, k)| (i as u8, *k)));
                out.extend(HIGH.iter().enumerate().map(|(i, k)| (12 + i as u8, *k)));
            }
        }
        out
    }
}

impl Act {
    pub fn all() -> Vec<Act> {
        let mut all = vec![Act::Play, Act::Undo, Act::Redo, Act::Delete, Act::OctaveDown, Act::OctaveUp];
        all.extend((0..=8).map(Act::Octave));
        all.push(Act::Input);
        all.extend((0..=NOTES).map(Act::Note));
        all
    }

    /// Its name in `settings.txt`.
    pub fn name(&self) -> String {
        match self {
            Act::Play => "play".into(),
            Act::Undo => "undo".into(),
            Act::Redo => "redo".into(),
            Act::Delete => "delete".into(),
            Act::OctaveDown => "octave-down".into(),
            Act::OctaveUp => "octave-up".into(),
            Act::Octave(o) => format!("octave-{o}"),
            Act::Note(n) => format!("note-{n}"),
            Act::Input => "input".into(),
        }
    }

    /// As the person reads it.
    pub fn said(&self) -> String {
        const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
        match self {
            Act::Play => "Play or stop the song".into(),
            Act::Undo => "Undo an edit in the views".into(),
            Act::Redo => "Redo it".into(),
            Act::Delete => "Delete what the pointer is over".into(),
            Act::OctaveDown => "Octave down".into(),
            Act::OctaveUp => "Octave up".into(),
            Act::Octave(o) => format!("Octave {o}"),
            Act::Note(n) => match n / 12 {
                0 => NAMES[*n as usize % 12].to_string(),
                up => format!("{} +{up}", NAMES[*n as usize % 12]),
            },
            Act::Input => "The input through the instrument picked".into(),
        }
    }

    /// The part of the Keys list it is in.
    pub fn group(&self) -> &'static str {
        match self {
            Act::Play | Act::Undo | Act::Redo | Act::Delete => "Song and edits",
            Act::OctaveDown | Act::OctaveUp | Act::Octave(_) => "Octave",
            Act::Note(_) => "Note keys: the instrument picked plays",
            Act::Input => "Input played live",
        }
    }

    /// Whether it is matched by where its key is (a note key, the input's key beside them), not by
    /// what the key says.
    pub fn by_place(&self) -> bool {
        matches!(self, Act::Note(_) | Act::Input)
    }

    pub fn defaults(&self) -> Vec<Bind> {
        use Key::*;
        match self {
            Act::Play => vec![Bind::plain(Space)],
            Act::Undo => vec![Bind::ctrl(Z)],
            Act::Redo => vec![Bind { key: Z, ctrl: true, shift: true, alt: false }, Bind::ctrl(Y)],
            Act::Delete => vec![Bind::plain(Delete)],
            Act::OctaveDown => vec![Bind::shift(Num9)],
            Act::OctaveUp => vec![Bind::shift(Num0)],
            Act::Octave(o) => vec![Bind::plain([F1, F2, F3, F4, F5, F6, F7, F8, F9][*o as usize])],
            Act::Note(n) => Layout::Chromatic.keys().into_iter().filter(|(m, _)| m == n).map(|(_, k)| Bind::plain(k)).collect(),
            // (left of 1: beside the note keys, in none of their layouts)
            Act::Input => vec![Bind::plain(Backtick)],
        }
    }
}

/// Every act's keys.
#[derive(Debug, Clone)]
pub struct KeyMap {
    binds: Vec<(Act, Vec<Bind>)>,
}

impl KeyMap {
    pub fn defaults() -> KeyMap {
        KeyMap { binds: Act::all().into_iter().map(|a| (a, a.defaults())).collect() }
    }

    /// The defaults, with the keys `setting` gives (`key.NAME = Ctrl+Z, Ctrl+Y`; empty: none).
    pub fn read(setting: impl Fn(&str) -> Option<String>) -> KeyMap {
        let mut map = KeyMap::defaults();
        for (act, binds) in &mut map.binds {
            if let Some(text) = setting(&format!("key.{}", act.name())) {
                *binds = text.split(',').filter_map(Bind::parse).collect();
            }
        }
        map
    }

    pub fn of(&self, act: Act) -> &[Bind] {
        self.binds.iter().find(|(a, _)| *a == act).map(|(_, b)| b.as_slice()).unwrap_or(&[])
    }

    /// `act` given `binds`, which no other act keeps: the acts they are taken from.
    pub fn set(&mut self, act: Act, binds: Vec<Bind>) -> Vec<Act> {
        let mut taken = Vec::new();
        for (a, b) in &mut self.binds {
            if *a != act && b.iter().any(|x| binds.contains(x)) {
                b.retain(|x| !binds.contains(x));
                taken.push(*a);
            }
        }
        if let Some((_, b)) = self.binds.iter_mut().find(|(a, _)| *a == act) {
            *b = binds;
        }
        taken
    }

    /// The acts whose keys are pressed this frame (not repeats), and the note keys let go.
    pub fn read_events(&self, events: &[egui::Event]) -> (Vec<Act>, Vec<Act>) {
        let (mut pressed, mut released) = (Vec::new(), Vec::new());
        for e in events {
            let egui::Event::Key { key, physical_key, pressed: down, repeat, modifiers } = e else { continue };
            for (act, binds) in &self.binds {
                if !*down {
                    // (a key held let go, whatever is held with it now: a note's, the input's)
                    let k = physical_key.unwrap_or(*key);
                    if act.by_place() && binds.iter().any(|b| b.key == k) {
                        released.push(*act);
                    }
                } else if !repeat && binds.iter().any(|b| b.is(*key, *physical_key, modifiers, act.by_place())) {
                    pressed.push(*act);
                }
            }
        }
        (pressed, released)
    }
}

fn global() -> &'static RwLock<KeyMap> {
    static KEYS: OnceLock<RwLock<KeyMap>> = OnceLock::new();
    KEYS.get_or_init(|| RwLock::new(KeyMap::read(super::theme::setting)))
}

/// The keys as they are now.
pub fn map() -> KeyMap {
    global().read().map(|m| m.clone()).unwrap_or_else(|_| KeyMap::defaults())
}

/// `act` bound to `binds` (taken from any other act that had them), and kept: the acts they were
/// taken from.
pub fn bind(act: Act, binds: Vec<Bind>) -> Result<Vec<Act>, String> {
    let (taken, all) = {
        let mut m = global().write().map_err(|_| "the keys could not be changed".to_string())?;
        let taken = m.set(act, binds);
        (taken, m.clone())
    };
    for a in taken.iter().chain(std::iter::once(&act)) {
        let text: Vec<String> = all.of(*a).iter().map(Bind::said).collect();
        super::theme::set_setting(&format!("key.{}", a.name()), &text.join(", "))?;
    }
    Ok(taken)
}

/// The note keys laid out another way (every note key's, and only theirs), and kept.
pub fn lay_out(layout: Layout) -> Result<(), String> {
    let all = {
        let mut m = global().write().map_err(|_| "the keys could not be changed".to_string())?;
        let keys = layout.keys();
        for n in 0..=NOTES {
            let binds = keys.iter().filter(|(m, _)| *m == n).map(|(_, k)| Bind::plain(*k)).collect();
            m.set(Act::Note(n), binds);
        }
        m.clone()
    };
    for n in 0..=NOTES {
        let text: Vec<String> = all.of(Act::Note(n)).iter().map(Bind::said).collect();
        super::theme::set_setting(&format!("key.{}", Act::Note(n).name()), &text.join(", "))?;
    }
    Ok(())
}

/// The layout the note keys are in, if they are one of them.
pub fn layout() -> Option<Layout> {
    let map = map();
    Layout::ALL.into_iter().find(|l| {
        let keys = l.keys();
        (0..=NOTES).all(|n| {
            let mut want: Vec<Key> = keys.iter().filter(|(m, _)| *m == n).map(|(_, k)| *k).collect();
            let mut have: Vec<Key> = map.of(Act::Note(n)).iter().filter(|b| !b.ctrl && !b.shift && !b.alt).map(|b| b.key).collect();
            want.sort_by_key(|k| k.name());
            have.sort_by_key(|k| k.name());
            want == have
        })
    })
}

/// Whether `act`'s key was pressed this frame (not while a field takes the keys).
pub fn pressed(ui: &egui::Ui, act: Act) -> bool {
    if ui.ctx().egui_wants_keyboard_input() || WAITING.load(Ordering::Relaxed) {
        return false;
    }
    let map = map();
    ui.input(|i| map.read_events(&i.events).0.contains(&act))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, physical: Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: Some(physical), pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn keys_are_written_and_read_back() {
        for act in Act::all() {
            for b in act.defaults() {
                assert_eq!(Bind::parse(&b.said()), Some(b), "{}", b.said());
            }
        }
        assert_eq!(Bind::parse("Ctrl+Shift+Z").map(|b| b.said()), Some("Ctrl+Shift+Z".into()));
        assert_eq!(Bind::parse("Hyper+Z"), None);
        let map = KeyMap::read(|name| match name {
            "key.play" => Some("Enter".into()),
            "key.undo" => Some(String::new()),
            _ => None,
        });
        assert_eq!(map.of(Act::Play), &[Bind::plain(Key::Enter)]);
        assert!(map.of(Act::Undo).is_empty());
        assert_eq!(map.of(Act::Note(0)), &[Bind::plain(Key::Num1)]); // (the number row's 1: C)
        assert_eq!(map.of(Act::Note(12)), &[Bind::plain(Key::Q)]);
        assert_eq!(map.of(Act::Note(44)), &[Bind::plain(Key::Slash)]);
        assert!(map.of(Act::Note(45)).is_empty());
    }

    #[test]
    fn note_keys_go_by_place_and_others_by_name() {
        let map = KeyMap::defaults();
        let none = egui::Modifiers::NONE;
        // An AZERTY's A is a QWERTY's Q: the upper row's C. Its Z (a QWERTY's W) says Z: not a note.
        let (acts, _) = map.read_events(&[press(Key::A, Key::Q, none)]);
        assert_eq!(acts, vec![Act::Note(12)]);
        let (acts, _) = map.read_events(&[press(Key::Z, Key::W, egui::Modifiers::COMMAND)]);
        assert_eq!(acts, vec![Act::Undo]);
        // Shift with a note key is not the note (Shift+9 is an octave down).
        let (acts, _) = map.read_events(&[press(Key::Num9, Key::Num9, egui::Modifiers::SHIFT)]);
        assert_eq!(acts, vec![Act::OctaveDown]);
        // A repeat plays nothing again; a key let go is let go, Shift held or not.
        let repeat = egui::Event::Key { key: Key::Z, physical_key: Some(Key::Z), pressed: true, repeat: true, modifiers: none };
        assert!(map.read_events(&[repeat]).0.is_empty());
        let up =
            egui::Event::Key { key: Key::Z, physical_key: Some(Key::Z), pressed: false, repeat: false, modifiers: egui::Modifiers::SHIFT };
        assert_eq!(map.read_events(&[up]).1, vec![Act::Note(35)]);
        // (the input's key, beside the note keys: by place too, held and let go)
        let (acts, _) = map.read_events(&[press(Key::Backtick, Key::Backtick, none)]);
        assert_eq!(acts, vec![Act::Input]);
        let up = egui::Event::Key { key: Key::Backtick, physical_key: Some(Key::Backtick), pressed: false, repeat: false, modifiers: none };
        assert_eq!(map.read_events(&[up]).1, vec![Act::Input]);
    }

    #[test]
    fn a_key_bound_again_leaves_the_act_that_had_it() {
        let mut map = KeyMap::defaults();
        let taken = map.set(Act::Play, vec![Bind::plain(Key::Z)]);
        assert_eq!(taken, vec![Act::Note(35)]);
        assert!(map.of(Act::Note(35)).is_empty());
        assert_eq!(map.of(Act::Play), &[Bind::plain(Key::Z)]);
    }

    #[test]
    fn keys_are_shown_by_their_symbols() {
        assert_eq!(Bind::plain(Key::Minus).shown(), "-");
        assert_eq!(Bind::plain(Key::Equals).shown(), "=");
        assert_eq!(Bind::shift(Key::Num9).shown(), "Shift+9");
        assert_eq!(Bind::plain(Key::ArrowUp).shown(), "Up");
    }

    #[test]
    fn the_three_layouts() {
        let at = |l: Layout, n: u8| -> Vec<Key> { l.keys().into_iter().filter(|(m, _)| *m == n).map(|(_, k)| k).collect() };
        // Reading: 1 is C, = is B, Q the next C, the A row from C two octaves up, the Z row on.
        assert_eq!((at(Layout::Chromatic, 0), at(Layout::Chromatic, 11)), (vec![Key::Num1], vec![Key::Equals]));
        assert_eq!((at(Layout::Chromatic, 24), at(Layout::Chromatic, 35)), (vec![Key::A], vec![Key::Z]));
        // Fourths: the Z row from C, the A row from F, the Q row from A#, the number row from D#.
        assert_eq!((at(Layout::Fourths, 0), at(Layout::Fourths, 5)), (vec![Key::Z], vec![Key::A, Key::N]));
        assert!(at(Layout::Fourths, 15).contains(&Key::Num1));
        // Piano: where the rows overlap, both.
        assert_eq!(at(Layout::Piano, 12), vec![Key::Comma, Key::Q]);
        assert_eq!(at(Layout::Piano, 1), vec![Key::S]);
    }
}
