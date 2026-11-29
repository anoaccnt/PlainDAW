//! The keys: what each one does, bound as the person likes (Menu → Keys) and kept in
//! `settings.txt` next to the program (`key.play = Space`). Note keys are matched by where they
//! are on the keyboard (a QWERTY's places, whatever the layout says), the others by what they say.
//! The defaults are svGUI's: the Z row the lower octave and the Q row the upper (as SunVox's),
//! F1 to F9 an octave, Shift+9 and Shift+0 an octave down and up.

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
    /// A note key: semitones above the octave's C, 0 to 28.
    Note(u8),
}

/// The highest note key (an octave and a half above the upper row's C).
pub const NOTES: u8 = 28;

impl Act {
    pub fn all() -> Vec<Act> {
        let mut all = vec![Act::Play, Act::Undo, Act::Redo, Act::Delete, Act::OctaveDown, Act::OctaveUp];
        all.extend((0..=8).map(Act::Octave));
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
        }
    }

    /// The part of the Keys list it is in.
    pub fn group(&self) -> &'static str {
        match self {
            Act::Play | Act::Undo | Act::Redo | Act::Delete => "Song and edits",
            Act::OctaveDown | Act::OctaveUp | Act::Octave(_) => "Octave",
            Act::Note(_) => "Note keys: the instrument picked plays",
        }
    }

    /// Whether it is matched by where its key is (a note key), not by what the key says.
    fn by_place(&self) -> bool {
        matches!(self, Act::Note(_))
    }

    pub fn defaults(&self) -> Vec<Bind> {
        use Key::*;
        // (svGUI's, as SunVox's: the Z row the lower octave, the Q row the upper; where the rows
        // overlap, both)
        const LOW: [Key; 15] = [Z, S, X, D, C, V, G, B, H, N, J, M, Comma, L, Period];
        const HIGH: [Key; 17] = [Q, Num2, W, Num3, E, R, Num5, T, Num6, Y, Num7, U, I, Num9, O, Num0, P];
        match self {
            Act::Play => vec![Bind::plain(Space)],
            Act::Undo => vec![Bind::ctrl(Z)],
            Act::Redo => vec![Bind { key: Z, ctrl: true, shift: true, alt: false }, Bind::ctrl(Y)],
            Act::Delete => vec![Bind::plain(Delete)],
            Act::OctaveDown => vec![Bind::shift(Num9)],
            Act::OctaveUp => vec![Bind::shift(Num0)],
            Act::Octave(o) => vec![Bind::plain([F1, F2, F3, F4, F5, F6, F7, F8, F9][*o as usize])],
            Act::Note(n) => {
                let n = *n as usize;
                let mut keys = Vec::new();
                if n < LOW.len() {
                    keys.push(Bind::plain(LOW[n]));
                }
                if n >= 12 && n - 12 < HIGH.len() {
                    keys.push(Bind::plain(HIGH[n - 12]));
                }
                keys
            }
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
    pub fn read_events(&self, events: &[egui::Event]) -> (Vec<Act>, Vec<u8>) {
        let (mut pressed, mut released) = (Vec::new(), Vec::new());
        for e in events {
            let egui::Event::Key { key, physical_key, pressed: down, repeat, modifiers } = e else { continue };
            for (act, binds) in &self.binds {
                if !*down {
                    // (a note key let go, whatever is held with it now)
                    let k = physical_key.unwrap_or(*key);
                    if let Act::Note(n) = act {
                        if binds.iter().any(|b| b.key == k) {
                            released.push(*n);
                        }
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
        assert_eq!(map.of(Act::Note(12)).len(), 2); // (Comma and Q: the rows overlap)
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
        assert_eq!(map.read_events(&[up]).1, vec![0]);
    }

    #[test]
    fn a_key_bound_again_leaves_the_act_that_had_it() {
        let mut map = KeyMap::defaults();
        let taken = map.set(Act::Play, vec![Bind::plain(Key::Z)]);
        assert_eq!(taken, vec![Act::Note(0)]);
        assert!(map.of(Act::Note(0)).is_empty());
        assert_eq!(map.of(Act::Play), &[Bind::plain(Key::Z)]);
    }
}
