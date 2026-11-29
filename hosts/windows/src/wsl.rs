//! Resolve WSL safely and install the exact release daemon from a verified sidecar.
use sha2::{Digest, Sha256};
use std::{
    ffi::{OsString, c_void},
    io::{Read, Write},
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
};
use windows::{
    Win32::{Networking::WinHttp::*, System::SystemInformation::GetSystemDirectoryW},
    core::{HSTRING, PCWSTR},
};

include!(concat!(env!("OUT_DIR"), "/wbd.rs"));
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

pub fn command<'a>(args: impl IntoIterator<Item = &'a str>) -> Result<Command, String> {
    let mut command = Command::new(system_wsl()?);
    command
        .arg("-e")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

struct Internet(*mut c_void);
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn download() -> Result<Vec<u8>, String> {
    let rest = WBD_URL
        .strip_prefix("https://")
        .ok_or("wbd URL is not HTTPS")?;
    let (host, path) = rest.split_once('/').ok_or("wbd URL has no path")?;
    let fail = |what: &str| {
        format!(
            "couldn't download wbd ({what}): {}",
            std::io::Error::last_os_error()
        )
    };
    unsafe {
        let session = Internet(WinHttpOpen(
            &HSTRING::from("Workbench"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(fail("open session"));
        }
        let connection = Internet(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0));
        if connection.0.is_null() {
            return Err(fail("connect"));
        }
        let request = Internet(WinHttpOpenRequest(
            connection.0,
            &HSTRING::from("GET"),
            &HSTRING::from(format!("/{path}")),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(fail("open request"));
        }
        let redirect = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP.to_ne_bytes();
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&redirect),
        )
        .map_err(|e| format!("couldn't secure wbd redirects: {e}"))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)
            .map_err(|e| format!("couldn't download wbd (send): {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("couldn't download wbd (receive): {e}"))?;
        let (mut status, mut status_len, mut index) = (0u32, size_of::<u32>() as u32, 0u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            &mut index,
        )
        .map_err(|e| format!("couldn't read wbd response: {e}"))?;
        if status != 200 {
            return Err(format!(
                "couldn't download wbd: server returned HTTP {status}"
            ));
        }
        let mut bytes = Vec::with_capacity(WBD_LEN);
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
            .map_err(|e| format!("couldn't download wbd (read): {e}"))?;
            if read == 0 {
                break;
            }
            if bytes.len() + read as usize > WBD_LEN {
                return Err("downloaded wbd is larger than its release length".into());
            }
            bytes.extend_from_slice(&buffer[..read as usize]);
        }
        Ok(bytes)
    }
}

fn verified(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.len() != WBD_LEN {
        return Err(format!(
            "wbd length mismatch: expected {WBD_LEN}, got {}",
            bytes.len()
        ));
    }
    let actual: [u8; 32] = Sha256::digest(&bytes).into();
    if actual != WBD_SHA256 {
        return Err("wbd SHA-256 mismatch".into());
    }
    Ok(bytes)
}

fn sidecar() -> Result<Option<Vec<u8>>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("couldn't locate Workbench: {e}"))?;
    let path = exe
        .parent()
        .ok_or("Workbench has no parent directory")?
        .join("wbd");
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("couldn't open adjacent wbd: {err}")),
    };
    // An untrusted adjacent file must not make the host read unbounded data.
    let mut bytes = Vec::with_capacity(WBD_LEN);
    file.take(WBD_LEN as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("couldn't read adjacent wbd: {err}"))?;
    verified(bytes).map(Some)
}

fn expected_hex() -> String {
    WBD_SHA256
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn already_installed() -> Result<bool, String> {
    let script = r#"test -f "$HOME/.local/bin/wbd" && test "$(sha256sum "$HOME/.local/bin/wbd" | cut -d' ' -f1)" = "$0""#;
    let expected = expected_hex();
    command(["sh", "-c", script, &expected])?
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .map_err(|e| format!("couldn't verify the installed wbd: {e}"))
}

pub fn install() -> Result<(), String> {
    if already_installed()? {
        return Ok(());
    }
    let wbd = match sidecar()? {
        Some(bytes) => bytes,
        None => verified(download()?)?,
    };
    let script = r#"set -e
mkdir -p "$HOME/.local/bin"
tmp=$(mktemp "$HOME/.local/bin/.wbd.XXXXXX")
trap 'rm -f "$tmp"' EXIT
cat > "$tmp"
if cmp -s "$tmp" "$HOME/.local/bin/wbd"; then exit 0; fi
chmod 755 "$tmp"
mv -f "$tmp" "$HOME/.local/bin/wbd""#;
    let failed = |err: std::io::Error| format!("couldn't install wbd in WSL: {err}");
    let mut child = command(["sh", "-c", script, "wbd-install"])?
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let write = child.stdin.take().expect("stdin is piped").write_all(&wbd);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_url_is_immutable_https() {
        assert!(WBD_URL.starts_with("https://github.com/"));
        assert!(WBD_URL.contains("/releases/download/v"));
    }
    #[test]
    fn rejects_wrong_daemon() {
        assert!(verified(vec![0; WBD_LEN]).is_err());
    }
}
