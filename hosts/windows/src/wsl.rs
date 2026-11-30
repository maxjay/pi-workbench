//! Running things inside WSL.

use std::os::windows::process::CommandExt;
use std::process::Command;

/// Keeps `wsl.exe` from opening a console window of its own.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A command run in the default WSL distro, without a shell around it.
pub fn command<'a>(args: impl IntoIterator<Item = &'a str>) -> Command {
    let mut command = Command::new("wsl.exe");
    command
        .arg("-e")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW);
    command
}
