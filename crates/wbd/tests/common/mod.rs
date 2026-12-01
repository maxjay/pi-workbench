//! The real wbd, run as systemd runs it: `wbd serve`, and a page connects to it over a
//! WebSocket. Each test has a daemon of its own, with its own data folder and port.
#![allow(dead_code)] // Each test file uses some of this.

use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use tungstenite::{Message, WebSocket};

pub struct Wbd {
    pub dir: tempfile::TempDir,
    child: Child,
    port: u16,
}

impl Wbd {
    /// Runs `wbd serve` with this environment, besides a data folder of its own and any port.
    pub fn start(env: &[(&str, &Path)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_wbd"))
            .arg("serve")
            .envs(env.iter().map(|(name, value)| (name, value.as_os_str())))
            .env("WB_DATA_DIR", dir.path().join("data"))
            .env("WBD_PORT", "0")
            .stdout(Stdio::piped())
            .spawn()
            .expect("wbd runs");
        let mut said = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut said)
            .expect("wbd says where it listens");
        let port = said
            .trim()
            .rsplit(':')
            .next()
            .and_then(|port| port.parse().ok())
            .unwrap_or_else(|| panic!("wbd said {said:?}"));
        Wbd { dir, child, port }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// A page, as the dev server connects: no browser, so it says nothing of where it is from.
    pub fn page(&self) -> Page {
        self.connect(None).expect("the page connects")
    }

    /// Connects, saying it comes from `origin` if given.
    pub fn connect(&self, origin: Option<&str>) -> Result<Page, tungstenite::Error> {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).expect("wbd listens");
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let url = format!("ws://127.0.0.1:{}/", self.port);
        let mut request = tungstenite::client::IntoClientRequest::into_client_request(url)?;
        if let Some(origin) = origin {
            request
                .headers_mut()
                .insert("origin", origin.parse().unwrap());
        }
        let (socket, _) = tungstenite::client(request, stream).map_err(|err| match err {
            tungstenite::HandshakeError::Failure(err) => err,
            tungstenite::HandshakeError::Interrupted(_) => panic!("the stream blocks"),
        })?;
        Ok(Page { socket })
    }

    /// Stops it the way systemd does, and waits until it has ended what it ran.
    pub fn stop(&mut self) -> std::process::ExitStatus {
        unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) };
        self.child.wait().expect("wbd ends")
    }
}

impl Drop for Wbd {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.stop();
        }
    }
}

pub struct Page {
    socket: WebSocket<TcpStream>,
}

impl Page {
    pub fn send(&mut self, line: Value) {
        self.socket
            .send(Message::text(line.to_string()))
            .expect("wbd reads");
    }

    pub fn send_text(&mut self, text: &str) {
        self.socket.send(Message::text(text)).expect("wbd reads");
    }

    /// The next thing wbd says.
    pub fn next(&mut self) -> Value {
        loop {
            match self.socket.read().expect("wbd hung up") {
                Message::Text(text) => return serde_json::from_str(text.as_str()).expect("JSON"),
                Message::Close(_) => panic!("wbd hung up"),
                _ => continue,
            }
        }
    }

    /// The next thing wbd says that `wanted` picks, skipping the rest.
    pub fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let line = self.next();
            if wanted(&line) {
                return line;
            }
        }
    }
}
