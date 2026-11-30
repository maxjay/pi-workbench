//! The real wbd, run as the app runs it: `wbd start` makes a daemon, and a page connects to it
//! over a WebSocket. Each test has a data folder, and so a daemon, of its own.
#![allow(dead_code)] // Each test file uses some of this.

use std::ffi::OsString;
use std::net::TcpStream;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use tungstenite::{Message, WebSocket};

pub struct Wbd {
    pub dir: tempfile::TempDir,
    env: Vec<(String, OsString)>,
    /// What `wbd start` printed.
    pub address: Value,
}

impl Wbd {
    /// Starts a daemon with this environment, besides a data folder of its own.
    pub fn start(env: &[(&str, &Path)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut all: Vec<(String, OsString)> = env
            .iter()
            .map(|(name, value)| (name.to_string(), value.as_os_str().to_owned()))
            .collect();
        all.push(("WB_DATA_DIR".into(), dir.path().join("data").into()));
        let mut wbd = Wbd {
            dir,
            env: all,
            address: Value::Null,
        };
        wbd.address = wbd.started();
        wbd
    }

    /// Runs `wbd start`, and returns what it printed.
    pub fn started(&self) -> Value {
        let output = self.command("start").output().expect("wbd runs");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "wbd start failed: {said}");
        serde_json::from_slice(&output.stdout).expect("JSON")
    }

    pub fn command(&self, arg: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_wbd"));
        command.arg(arg).envs(self.env.iter().map(|(k, v)| (k, v)));
        command
    }

    pub fn port(&self) -> u16 {
        self.address["port"].as_u64().expect("a port") as u16
    }

    /// A page, connected with the token.
    pub fn page(&self) -> Page {
        let token = self.address["token"].as_str().expect("a token");
        self.connect(&format!("/?token={token}"), None)
            .expect("the page connects")
    }

    /// Connects at `path`, saying it comes from `origin` if given.
    pub fn connect(&self, path: &str, origin: Option<&str>) -> Result<Page, tungstenite::Error> {
        let stream = TcpStream::connect(("127.0.0.1", self.port())).expect("wbd listens");
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let url = format!("ws://127.0.0.1:{}{path}", self.port());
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
}

impl Drop for Wbd {
    fn drop(&mut self) {
        let _ = self.command("stop").output();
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
