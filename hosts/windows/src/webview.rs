use crate::{AppResult, daemon::Command};
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PWSTR, w},
};

// The origin and profile are part of the on-disk format for existing review notes.
pub(crate) const ORIGIN: &str = "http://tauri.localhost/";

fn document(uri: &str) -> bool {
    matches!(
        uri.split(['?', '#'])
            .next()
            .and_then(|s| s.strip_prefix(ORIGIN)),
        Some("" | "index.html")
    )
}

pub fn create(
    hwnd: HWND,
    commands: mpsc::Sender<Command>,
    generation: Rc<Cell<u64>>,
) -> AppResult<ICoreWebView2Controller> {
    unsafe {
        let local = take_pwstr(SHGetKnownFolderPath(
            &FOLDERID_LocalAppData,
            KF_FLAG_DEFAULT,
            None,
        )?);
        let profile = PathBuf::from(local).join("dev.maxjay.workbench");
        std::fs::create_dir_all(&profile)?;
        let profile = HSTRING::from(profile.as_os_str());
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |cb| {
                Ok(CreateCoreWebView2EnvironmentWithOptions(
                    None, &profile, None, &cb,
                )?)
            }),
            Box::new(move |hr, env| {
                hr?;
                let _ = tx.send(env);
                Ok(())
            }),
        )?;
        let env = rx.recv()?.ok_or("missing WebView2 environment")?;
        let (tx, rx) = mpsc::channel();
        let factory = env.clone();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |cb| Ok(factory.CreateCoreWebView2Controller(hwnd, &cb)?)),
            Box::new(move |hr, ctrl| {
                hr?;
                let _ = tx.send(ctrl);
                Ok(())
            }),
        )?;
        let ctrl = rx.recv()?.ok_or("missing WebView2 controller")?;
        let view = ctrl.CoreWebView2()?;
        ctrl.cast::<ICoreWebView2Controller2>()?
            .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 14,
                G: 15,
                B: 13,
            })?;
        // The page is an application surface, not a general-purpose browser.
        // In particular, never let a dropped file become a navigation or expose
        // its path/content to page script.
        ctrl.cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        let settings = view.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        let mut token = 0;
        crate::assets::serve(&view, env)?;
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    args.SetCancel(!document(&take_pwstr(uri)))?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut ptr = PWSTR::null();
                args.Source(&mut ptr)?;
                if !document(&take_pwstr(ptr)) {
                    return Ok(());
                }
                args.TryGetWebMessageAsString(&mut ptr)?;
                let message = take_pwstr(ptr);
                if message == "start" {
                    let id = generation.get() + 1;
                    generation.set(id);
                    let _ = commands.send(Command::Start(id));
                } else if let Some(line) = message.strip_prefix("send:") {
                    if !line.contains(['\r', '\n']) {
                        let _ = commands.send(Command::Send(line.into()));
                    }
                } else if let Some(url) = message.strip_prefix("open:")
                    && url.starts_with("https://")
                    && !url.chars().any(char::is_control)
                {
                    ShellExecuteW(
                        Some(hwnd),
                        w!("open"),
                        &HSTRING::from(url),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    );
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.Navigate(&HSTRING::from(ORIGIN))?;
        Ok(ctrl)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_storage_uses_the_original_origin() {
        assert!(document("http://tauri.localhost/"));
        assert!(document("http://tauri.localhost/index.html#review"));
        assert!(!document("https://tauri.localhost/"));
        assert!(!document("http://tauri.localhost.other/"));
        assert!(!document("http://tauri.localhost/assets/file.js"));
    }
}
