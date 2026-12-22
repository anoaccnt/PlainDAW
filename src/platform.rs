//! What differs from one system to another, in one place.

use std::path::{Path, PathBuf};

/// The program itself: its whole path.
pub fn program() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from(if cfg!(windows) { "plaindaw.exe" } else { "plaindaw" }))
}

/// The folder the program itself is in.
pub fn program_folder() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}

/// The person's own folder (where browsing the computer starts).
pub fn home_folder() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// The folder of what is changed in the editors and not saved yet, next to the program (the
/// program's own: not shown when browsing).
pub fn drafts_folder() -> PathBuf {
    program_folder().join("drafts")
}

/// Where songs go unless another folder is picked: "songs" next to the program. The program
/// writes nothing anywhere else on the system: move its folder, and the songs go with it.
pub fn songs_folder() -> PathBuf {
    program_folder().join("songs")
}

/// Whether a window can be shown (a desktop, not a bare terminal or a server).
pub fn has_display() -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        return true;
    }
    std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Whether the system has MIDI at all (on Linux, ALSA's sequencer: without it, asking only prints
/// ALSA's complaint).
pub fn has_midi() -> bool {
    !cfg!(target_os = "linux") || Path::new("/dev/snd/seq").exists()
}

/// The sound card inputs that are there but in use, by name: on Linux a sound card's own names open
/// for one program at a time, and those taken are left out of the list the audio library gives.
pub fn inputs_in_use() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        let taken = |name: &str| {
            let opened = alsa::pcm::PCM::new(name, alsa::Direction::Capture, true);
            opened.is_err_and(|e| std::io::Error::from_raw_os_error(e.errno()).kind() == std::io::ErrorKind::ResourceBusy)
        };
        let Ok(hints) = alsa::device_name::HintIter::new_str(None, "pcm") else { return Vec::new() };
        hints.filter(|h| h.direction != Some(alsa::Direction::Playback)).filter_map(|h| h.name).filter(|n| taken(n)).collect()
    }
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

/// A command that runs without a window of its own: on Windows, a program started from the window
/// would otherwise flash a console window up.
pub fn quiet(command: std::process::Command) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = command;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }
    #[cfg(not(windows))]
    command
}

/// Opens a folder in the system's file manager.
pub fn show_folder(path: &Path) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(path).spawn().map(|_| ()).map_err(|e| format!("{program} could not be started: {e}"))
}

/// Started by a double-click on Windows, the program comes with a console window of its own:
/// let go of it, so that only the program's window stays. (From a terminal, the console is the
/// terminal's: it stays.)
pub fn let_go_of_own_console() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
        let mut ids = [0u32; 2];
        // SAFETY: plain calls, with a buffer of the length said.
        if unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) } == 1 {
            unsafe { FreeConsole() };
        }
    }
}

/// A touchpad's pinches, where the window toolkit does not give them: on X11, the X server's
/// XInput 2.4 gestures on the window, read on a connection of the program's own (as Qt reads
/// them). Each pinch's steps come as zoom factors, `wake` called after each. None elsewhere (on
/// Windows a pinch comes as Ctrl+wheel; on Wayland it would need the toolkit).
pub fn pinches(cc: &eframe::CreationContext<'_>, wake: impl Fn() + Send + 'static) -> Option<std::sync::mpsc::Receiver<f32>> {
    #[cfg(target_os = "linux")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let window = match cc.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(h) => h.window as u32,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return None,
        };
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || x11_pinches(window, tell, wake));
        Some(told)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (cc, wake);
        None
    }
}

/// The X server's pinches on `window`, told as zoom factors until the window (or the program) is
/// gone. Nothing, quietly, when the server has no XInput 2.4 (gestures came with X.Org 21.1).
#[cfg(target_os = "linux")]
fn x11_pinches(window: u32, tell: std::sync::mpsc::Sender<f32>, wake: impl Fn()) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xinput::{ConnectionExt, EventMask, XIEventMask};
    use x11rb::protocol::Event;
    let Ok((conn, _)) = x11rb::connect(None) else { return };
    let version = conn.xinput_xi_query_version(2, 4).ok().and_then(|c| c.reply().ok());
    if !version.is_some_and(|v| (v.major_version, v.minor_version) >= (2, 4)) {
        return;
    }
    // (GesturePinchBegin, Update and End are XI events 27, 28 and 29; device 1: every master)
    let mask = XIEventMask::from((1u32 << 27) | (1 << 28) | (1 << 29));
    let selected = conn.xinput_xi_select_events(window, &[EventMask { deviceid: 1, mask: vec![mask] }]);
    if selected.ok().and_then(|c| c.check().ok()).is_none() {
        return;
    }
    // (a pinch's scale is from its start: each step, the ratio to the one before)
    let mut last = 1.0f64;
    while let Ok(event) = conn.wait_for_event() {
        match event {
            Event::XinputGesturePinchBegin(_) => last = 1.0,
            Event::XinputGesturePinchUpdate(e) => {
                let scale = e.scale as f64 / 65536.0;
                if scale > 0.0 {
                    if tell.send((scale / last) as f32).is_err() {
                        return;
                    }
                    wake();
                    last = scale;
                }
            }
            Event::DestroyNotify(_) => return,
            _ => {}
        }
    }
}
