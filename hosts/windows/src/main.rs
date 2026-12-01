//! One Win32 window and the embedded UI, which talks to the wbd daemon in WSL over a WebSocket.
//! The window doesn't start or touch WSL: wbd runs there on its own, and the page connects.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod icon;
mod webview;
mod window;

use windows::{
    Win32::{System::Com::*, UI::WindowsAndMessaging::*},
    core::{Error, HSTRING, w},
};
type AppResult<T> = Result<T, Box<dyn std::error::Error>>;

fn run() -> AppResult<()> {
    let hwnd = window::create()?;
    let ctrl = webview::create(hwnd)?;
    window::attach(hwnd, &ctrl)?;
    unsafe {
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_thread().into()),
                0 => break,
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        window::detach();
        ctrl.Close()?;
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}

fn main() {
    let result = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(Into::into)
            .and_then(|()| {
                let result = run();
                CoUninitialize();
                result
            })
    };
    if let Err(err) = result {
        let message = HSTRING::from(format!(
            "Workbench couldn't open its window. Check that Microsoft Edge WebView2 Runtime is installed.\n\n{err}"
        ));
        unsafe {
            MessageBoxW(None, &message, w!("Workbench"), MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }
}
