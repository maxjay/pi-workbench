//! Serve only files indexed by the build. No server, socket, or unpack directory.
use crate::webview::ORIGIN;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::*, WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::{Foundation::E_OUTOFMEMORY, UI::Shell::SHCreateMemStream},
    core::{HSTRING, PWSTR, Result, w},
};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

const POLICY: &str = "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'";

pub fn serve(view: &ICoreWebView2, env: ICoreWebView2Environment) -> Result<()> {
    let mut token = 0;
    unsafe {
        view.AddWebResourceRequestedFilter(
            &HSTRING::from(format!("{ORIGIN}*")),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        view.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    respond(&env, &args)?;
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

fn respond(
    env: &ICoreWebView2Environment,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
) -> Result<()> {
    unsafe {
        let mut uri = PWSTR::null();
        args.Request()?.Uri(&mut uri)?;
        let uri = take_pwstr(uri);
        let entry = uri
            .split(['?', '#'])
            .next()
            .and_then(|url| url.strip_prefix(ORIGIN))
            .and_then(|path| asset(if path.is_empty() { "index.html" } else { path }));
        let (stream, status, reason, mime) = match entry {
            Some((mime, id)) => {
                let bytes = crate::resources::read(id)?;
                let stream = SHCreateMemStream(Some(bytes)).ok_or(E_OUTOFMEMORY)?;
                (Some(stream), 200, w!("OK"), mime)
            }
            None => (None, 404, w!("Not Found"), "text/plain"),
        };
        let headers = format!(
            "Content-Type: {mime}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {POLICY}"
        );
        args.SetResponse(&env.CreateWebResourceResponse(
            stream.as_ref(),
            status,
            reason,
            &HSTRING::from(headers),
        )?)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn index_resource_matches_ui_build() {
        let (_, id) = super::asset("index.html").expect("index.html is in the asset table");
        let embedded = crate::resources::read(id).expect("index.html is in the PE resources");
        assert_eq!(embedded, include_bytes!("../../../app/ui/dist/index.html"));
    }
}
