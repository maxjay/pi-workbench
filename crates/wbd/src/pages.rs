//! The pages connected to wbd, each over a WebSocket on localhost: the app's window, or the
//! dev server. Every page hears what wbd says on its own; an answer goes only to the page that
//! asked. A page must show the token `wbd start` printed, and a browser page must be the app's.

use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use protocol::Event;
use tokio::net::TcpStream;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;

use crate::{Ctx, VERSION, respond};

/// The one page that may connect from a browser: the app's.
const ORIGIN: &str = "http://tauri.localhost";

/// Where each connected page hears from wbd.
#[derive(Clone, Default)]
pub struct Pages(Arc<Mutex<Vec<UnboundedSender<String>>>>);

impl Pages {
    /// Tells every page what wbd says on its own, as it says it.
    pub async fn tell(self, mut events: UnboundedReceiver<String>) {
        while let Some(line) = events.recv().await {
            let mut pages = self.0.lock().expect("not poisoned");
            pages.retain(|page| page.send(line.clone()).is_ok());
        }
    }

    fn join(&self, page: UnboundedSender<String>) {
        self.0.lock().expect("not poisoned").push(page);
    }
}

/// Whether a page may connect: it shows the token, and if it says where it is from, it is the
/// app's page. A program that is no browser says nothing of where it is from.
fn admitted(request: &Request, token: &str) -> bool {
    let shown = request
        .uri()
        .query()
        .into_iter()
        .flat_map(|query| query.split('&'))
        .find_map(|pair| pair.strip_prefix("token="));
    let origin = request.headers().get("origin");
    shown == Some(token) && origin.is_none_or(|origin| origin.as_bytes() == ORIGIN.as_bytes())
}

/// What you type in a terminal is answered in the order it came, not alongside the rest.
fn typed(line: &str) -> bool {
    line.contains(r#""method":"terminal.input""#) || line.contains(r#""method":"terminal.resize""#)
}

/// Talks with one page until it hangs up. What it started goes on without it.
#[allow(clippy::result_large_err)] // The refusal is the type tungstenite takes.
pub async fn serve(ctx: Arc<Ctx>, pages: Pages, stream: TcpStream, token: Arc<str>) {
    let check = |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
        if admitted(request, &token) {
            return Ok(response);
        }
        let mut refused = ErrorResponse::new(None);
        *refused.status_mut() = StatusCode::FORBIDDEN;
        Err(refused)
    };
    let Ok(socket) = tokio_tungstenite::accept_hdr_async(stream, check).await else {
        return;
    };
    let (mut sink, mut source) = socket.split();
    let (page, mut said) = mpsc::unbounded_channel::<String>();
    // A page hears first that wbd is ready, then which terminals it runs. Nothing is said in
    // between: wbd runs on one thread, and this does not wait.
    let _ = page.send(protocol::event(&Event::Ready {
        version: VERSION.into(),
    }));
    let _ = page.send(protocol::event(&Event::Terminals {
        list: ctx.terminals.list(),
    }));
    pages.join(page.clone());
    let writer = tokio::spawn(async move {
        while let Some(line) = said.recv().await {
            if sink.send(Message::text(line)).await.is_err() {
                break;
            }
        }
    });
    while let Some(Ok(message)) = source.next().await {
        let line = match message {
            Message::Text(text) => text.as_str().to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        if line.trim().is_empty() {
            continue;
        }
        if typed(&line) {
            let _ = page.send(respond(&ctx, &line).await);
            continue;
        }
        // Each call is answered on its own, so a slow one doesn't hold up the rest.
        let (page, ctx) = (page.clone(), ctx.clone());
        tokio::spawn(async move {
            let _ = page.send(respond(&ctx, &line).await);
        });
    }
    writer.abort();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::http;

    fn request(uri: &str, origin: Option<&str>) -> Request {
        let mut request = http::Request::builder().uri(uri);
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        request.body(()).unwrap()
    }

    #[test]
    fn only_a_page_with_the_token_from_the_app_or_no_browser_gets_in() {
        assert!(admitted(&request("/?token=abc", None), "abc"));
        assert!(admitted(&request("/?token=abc", Some(ORIGIN)), "abc"));
        assert!(!admitted(&request("/?token=abd", None), "abc"));
        assert!(!admitted(&request("/", None), "abc"));
        assert!(!admitted(
            &request("/?token=abc", Some("https://evil.example")),
            "abc"
        ));
        assert!(!admitted(
            &request("/?token=abc", Some("http://tauri.localhost.evil")),
            "abc"
        ));
    }
}
