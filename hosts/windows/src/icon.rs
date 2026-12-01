//! The window's icon, sharp in the title bar and in the taskbar.
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXSMICON, SendMessageW, WM_SETICON,
};
use windows::core::PCWSTR;

/// Where the program's own icon is among its resources.
const APP_ICON: usize = 32512;

/// Sets both icons for the screen the window is on. Called again when the
/// window moves to a screen of another scale. The few icons it loads live as
/// long as the program does.
pub fn sharpen(hwnd: HWND) {
    // SAFETY: plain calls on this window's own handle and this program's own resources.
    unsafe {
        let Ok(module) = GetModuleHandleW(PCWSTR::null()) else {
            return;
        };
        let small = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(hwnd));
        for (which, size) in [(ICON_SMALL, small), (ICON_BIG, small * 3 / 2)] {
            let loaded = LoadImageW(
                Some(module.into()),
                PCWSTR(APP_ICON as *const u16),
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            );
            if let Ok(icon) = loaded {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(which as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
    }
}
