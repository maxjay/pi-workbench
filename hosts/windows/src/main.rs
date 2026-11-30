//! One Win32 window and the embedded UI, which talks to the wbd daemon in WSL over a WebSocket.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod daemon;
mod icon;
mod launch;
mod webview;
mod window;
mod wsl;

use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, Mutex},
};
use windows::{
    Win32::{Foundation::*, System::Com::*, UI::WindowsAndMessaging::*},
    core::{Error, HSTRING, w},
};
type AppResult<T> = Result<T, Box<dyn std::error::Error>>;
const DAEMON_EVENT: u32 = WM_APP + 1;

fn run() -> AppResult<()> {
    let hwnd = window::create()?;
    let inbox = Arc::new(Mutex::new(Vec::new()));
    let queued = inbox.clone();
    let address = hwnd.0 as usize;
    let worker = daemon::Worker::spawn(move |event| {
        let mut batch = queued.lock().unwrap();
        let wake = batch.is_empty();
        batch.push(event);
        drop(batch);
        if wake {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(address as *mut _)),
                    DAEMON_EVENT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    });
    let generation = Rc::new(Cell::new(0));
    let ctrl = webview::create(hwnd, worker.tx.clone(), generation.clone())?;
    let view = unsafe { ctrl.CoreWebView2()? };
    window::attach(hwnd, &ctrl)?;
    unsafe {
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_thread().into()),
                0 => break,
                _ if msg.hwnd == hwnd && msg.message == DAEMON_EVENT => {
                    let batch = std::mem::take(&mut *inbox.lock().unwrap());
                    for event in batch {
                        if event.generation == generation.get() {
                            view.PostWebMessageAsString(&HSTRING::from(event.message))?;
                        }
                    }
                }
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
