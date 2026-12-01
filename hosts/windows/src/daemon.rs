//! The worker owns `wbd start --hold` in WSL. Only the UI thread touches WebView2.
//!
//! wbd is a daemon of its own: `wbd start` starts it unless it runs, and prints where it listens.
//! The page then connects to it directly. `--hold` keeps that `wsl.exe` open while the window
//! is, which keeps WSL running.
use std::{
    io::{BufRead, BufReader},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::launch;

pub enum Command {
    Start(u64),
    Stop,
}

pub struct Event {
    pub generation: u64,
    pub message: String,
}

pub struct Worker {
    pub tx: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn spawn(notify: impl Fn(Event) + Send + Clone + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            let mut running = None;
            for command in rx {
                match command {
                    Command::Start(id) => {
                        drop(running.take());
                        let deliver = notify.clone();
                        let started = Running::start(move |message| {
                            deliver(Event {
                                generation: id,
                                message,
                            })
                        });
                        match started {
                            Ok(child) => running = Some(child),
                            Err(reason) => notify(Event {
                                generation: id,
                                message: format!("exit:{reason}"),
                            }),
                        }
                    }
                    Command::Stop => break,
                }
            }
        });
        Self {
            tx,
            thread: Some(thread),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Running {
    child: Child,
    stdin: Option<ChildStdin>,
}

impl Running {
    /// Runs `wbd start --hold`. Tells the page `address:` and what it printed, or `exit:` and
    /// why it could not.
    fn start(notify: impl Fn(String) + Send + 'static) -> Result<Self, String> {
        let mut child = launch::command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("couldn't start wbd: {e}"))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let errors = thread::spawn(move || {
            let mut last = None;
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                eprintln!("wbd: {line}");
                last = Some(line);
            }
            last
        });
        thread::spawn(move || {
            let mut lines = BufReader::new(stdout).lines();
            if let Some(Ok(address)) = lines.next() {
                notify(format!("address:{address}"));
                // Held open until the window lets go; nothing more is said.
                for _ in lines {}
                return;
            }
            let message = match errors.join().ok().flatten() {
                Some(last) => format!("exit:{last}"),
                None => {
                    "exit:wbd did not start. Is it installed in WSL? workbench.maxjay.dev says how."
                        .into()
                }
            };
            notify(message);
        });
        Ok(Self { child, stdin })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // EOF ends the hold. wbd itself goes on.
        self.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
