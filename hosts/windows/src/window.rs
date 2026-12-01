use std::cell::RefCell;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, ICoreWebView2Controller,
};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{Error, Result, w},
};

thread_local! { static CONTROLLER: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) }; }

fn client_frame(width: i32, height: i32, dpi: u32) -> RECT {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: (width * dpi as i32 + 48) / 96,
        bottom: (height * dpi as i32 + 48) / 96,
    };
    unsafe {
        let _ = AdjustWindowRectExForDpi(
            &mut rect,
            WS_OVERLAPPEDWINDOW,
            false,
            Default::default(),
            dpi,
        );
    }
    rect
}

pub fn create() -> Result<HWND> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("WorkbenchWindow");
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::from_thread());
        }
        let rect = client_frame(1440, 900, GetDpiForSystem());
        let hwnd = CreateWindowExW(
            Default::default(),
            class,
            w!("Workbench"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance),
            None,
        )?;
        crate::icon::sharpen(hwnd);
        Ok(hwnd)
    }
}

pub fn attach(hwnd: HWND, ctrl: &ICoreWebView2Controller) -> Result<()> {
    unsafe {
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect)?;
        ctrl.SetBounds(rect)?;
        ctrl.SetIsVisible(true)?;
        CONTROLLER.set(Some(ctrl.clone()));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    }
    Ok(())
}

pub fn detach() {
    CONTROLLER.set(None);
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_GETMINMAXINFO => {
                let size = client_frame(900, 600, GetDpiForWindow(hwnd).max(96));
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: size.right - size.left,
                    y: size.bottom - size.top,
                };
            }
            WM_DPICHANGED => {
                let rect = *(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                crate::icon::sharpen(hwnd);
            }
            WM_SIZE | WM_MOVE | WM_SETFOCUS => {
                let ctrl = CONTROLLER.with_borrow(Clone::clone);
                if let Some(ctrl) = ctrl {
                    match msg {
                        WM_SIZE => {
                            let mut rect = RECT::default();
                            if GetClientRect(hwnd, &mut rect).is_ok() {
                                let _ = ctrl.SetBounds(rect);
                            }
                            let _ = ctrl.SetIsVisible(wp.0 != SIZE_MINIMIZED as usize);
                        }
                        WM_MOVE => {
                            let _ = ctrl.NotifyParentWindowPositionChanged();
                        }
                        _ => {
                            let _ = ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                        }
                    }
                }
            }
            WM_CLOSE => {
                PostQuitMessage(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
