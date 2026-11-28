//! What differs from one system to another, in one place.

use std::path::{Path, PathBuf};

/// The program itself: its whole path.
pub fn program() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from(if cfg!(windows) { "opendaw.exe" } else { "opendaw" }))
}

/// The folder the program itself is in.
pub fn program_folder() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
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
