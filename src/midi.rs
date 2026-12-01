//! MIDI keyboards: every MIDI input there is, listened to while a song is open, its notes played
//! like the computer's note keys (on any channel, with how hard each key is pressed). One plugged
//! in later is found when the inputs are looked at again; one unplugged is let go.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use midir::{Ignore, MidiInput, MidiInputConnection};

const CLIENT: &str = "PlainDAW";

/// What a MIDI keyboard says that plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Said {
    /// A key pressed: its note number, and how hard (above 0, up to 1).
    On {
        note: u8,
        vel: f64,
    },
    Off {
        note: u8,
    },
    /// Every note let go (the keyboard's "all notes off" or "all sound off").
    AllOff,
}

/// What a MIDI message says, if it is one that plays.
pub fn read(bytes: &[u8]) -> Option<Said> {
    let (&status, rest) = bytes.split_first()?;
    match (status & 0xF0, rest) {
        (0x90, &[note, vel, ..]) if vel & 0x7F > 0 => Some(Said::On { note: note & 0x7F, vel: (vel & 0x7F) as f64 / 127.0 }),
        (0x90 | 0x80, &[note, _, ..]) => Some(Said::Off { note: note & 0x7F }),
        (0xB0, &[120 | 123, ..]) => Some(Said::AllOff),
        _ => None,
    }
}

/// The MIDI inputs listened to, and what they say (through the receiver given with them).
pub struct Keyboards {
    /// What lists the inputs (none: the system has no MIDI, and it is not asked again).
    lister: Option<MidiInput>,
    /// Each input listened to: its id, its name, the connection.
    open: Vec<(String, String, MidiInputConnection<()>)>,
    tell: Sender<Said>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Keyboards {
    /// Listens to every input there is; `wake` is called after each note sent.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> (Keyboards, Receiver<Said>) {
        let (tell, heard) = channel();
        let lister = if crate::platform::has_midi() { MidiInput::new(CLIENT).ok() } else { None };
        let mut k = Keyboards { lister, open: Vec::new(), tell, wake: Arc::new(wake) };
        k.look();
        (k, heard)
    }

    /// Listens to the inputs there are now, and lets go of those gone.
    pub fn look(&mut self) {
        let Some(lister) = &self.lister else { return };
        let there: Vec<(String, String)> = lister
            .ports()
            .iter()
            .filter_map(|p| Some((p.id(), lister.port_name(p).ok()?)))
            .filter(|(_, name)| !name.contains("Midi Through"))
            .collect();
        self.open.retain(|(id, _, _)| there.iter().any(|(i, _)| i == id));
        for (id, name) in there {
            if self.open.iter().any(|(i, _, _)| *i == id) {
                continue;
            }
            // (a connection takes a MIDI client of its own)
            let Ok(mut input) = MidiInput::new(CLIENT) else { continue };
            input.ignore(Ignore::All);
            let Some(port) = input.find_port_by_id(&id) else { continue };
            let (tell, wake) = (self.tell.clone(), self.wake.clone());
            let heard = move |_: u64, bytes: &[u8], _: &mut ()| {
                if let Some(said) = read(bytes) {
                    let _ = tell.send(said);
                    wake();
                }
            };
            if let Ok(c) = input.connect(&port, "in", heard, ()) {
                self.open.push((id, name, c));
            }
        }
    }

    /// The names of the inputs listened to.
    pub fn names(&self) -> Vec<String> {
        self.open.iter().map(|(_, name, _)| name.clone()).collect()
    }
}

/// The MIDI inputs there are, by name.
pub fn input_names() -> Vec<String> {
    if !crate::platform::has_midi() {
        return Vec::new();
    }
    let Ok(lister) = MidiInput::new(CLIENT) else { return Vec::new() };
    lister.ports().iter().filter_map(|p| lister.port_name(p).ok()).filter(|n| !n.contains("Midi Through")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_on_any_channel_with_how_hard() {
        assert_eq!(read(&[0x90, 60, 127]), Some(Said::On { note: 60, vel: 1.0 }));
        assert_eq!(read(&[0x93, 61, 64]), Some(Said::On { note: 61, vel: 64.0 / 127.0 }));
        assert_eq!(read(&[0x80, 60, 40]), Some(Said::Off { note: 60 }));
        // (a note on at no speed is a note off)
        assert_eq!(read(&[0x9F, 62, 0]), Some(Said::Off { note: 62 }));
    }

    #[test]
    fn all_notes_off_and_the_rest_ignored() {
        assert_eq!(read(&[0xB0, 123, 0]), Some(Said::AllOff));
        assert_eq!(read(&[0xB5, 120, 0]), Some(Said::AllOff));
        assert_eq!(read(&[0xB0, 64, 127]), None); // (the sustain pedal: not yet)
        assert_eq!(read(&[0xE0, 0, 64]), None);
        assert_eq!(read(&[0xF8]), None);
        assert_eq!(read(&[0x90, 60]), None);
        assert_eq!(read(&[]), None);
    }
}
