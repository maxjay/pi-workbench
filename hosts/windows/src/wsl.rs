//! Running things inside WSL, and keeping wbd installed there. The app
//! carries a Linux build of wbd and copies it into `~/.local/bin` when
//! what is there is missing or is not that very file. The version alone
//! does not say: two builds of one version can differ, and a page with a
//! wbd from another build asks for things it does not know.

use std::ffi::OsString;
use std::io::Write;
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

/// The Linux wbd, as it was built. Empty in a build without one.
const BUNDLED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wbd"));

/// Keeps `wsl.exe` from opening a console window of its own.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Find the Windows copy explicitly. Searching for `wsl.exe` can execute an
/// attacker-controlled file beside a downloaded Workbench EXE or in its cwd.
fn system_wsl() -> Result<PathBuf, String> {
    unsafe {
        let required = GetSystemDirectoryW(None) as usize;
        if required == 0 {
            return Err(format!(
                "couldn't locate the Windows system directory: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut buffer = vec![0u16; required + 1];
        let count = GetSystemDirectoryW(Some(&mut buffer)) as usize;
        if count == 0 || count >= buffer.len() {
            return Err("couldn't read the Windows system directory".into());
        }
        Ok(PathBuf::from(OsString::from_wide(&buffer[..count])).join("wsl.exe"))
    }
}

/// A command run in the default WSL distro, without a shell around it.
pub fn command<'a>(args: impl IntoIterator<Item = &'a str>) -> Result<Command, String> {
    let mut command = Command::new(system_wsl()?);
    command
        .arg("-e")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

/// Puts the wbd this app carries into WSL, unless the one there is the same file.
pub fn install() -> Result<(), String> {
    if BUNDLED.is_empty() {
        return Ok(());
    }
    let wbd = BUNDLED;
    // Stream into a private temporary file, compare the actual bytes, then
    // move it into place atomically. A short checksum is not an integrity
    // check: a different executable can deliberately have the same CRC and
    // length as this one.
    let script = r#"set -e
mkdir -p "$HOME/.local/bin"
tmp=$(mktemp "$HOME/.local/bin/.wbd.XXXXXX")
trap 'rm -f "$tmp"' EXIT
cat > "$tmp"
if cmp -s "$tmp" "$HOME/.local/bin/wbd"; then
  exit 0
fi
chmod 755 "$tmp"
mv -f "$tmp" "$HOME/.local/bin/wbd""#;
    let failed = |err: std::io::Error| format!("couldn't install wbd in WSL: {err}");
    let mut child = command(["sh", "-c", script, "wbd-install"])?
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let write = child.stdin.take().expect("stdin is piped").write_all(wbd);
    let output = child.wait_with_output().map_err(failed)?;
    write.map_err(failed)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "couldn't install wbd in WSL: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
