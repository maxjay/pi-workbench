//! The worker owns the WSL child and its stdin. Only the UI thread touches WebView2.
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::launch;

pub enum Command {
    Start(u64),
    Send(String),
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
            let mut generation = 0;
            for command in rx {
                let result = match command {
                    Command::Start(id) => {
                        generation = id;
                        drop(running.take());
                        let deliver = notify.clone();
                        Running::start(move |message| {
                            deliver(Event {
                                generation: id,
                                message,
                            })
                        })
                        .map(|child| running = Some(child))
                    }
                    Command::Send(line) => match running.as_mut() {
                        Some(child) => writeln!(child.stdin.as_mut().unwrap(), "{line}")
                            .map_err(|e| format!("couldn't reach wbd: {e}")),
                        None => continue, // A failed start already reported the reason.
                    },
                    Command::Stop => break,
                };
                if let Err(reason) = result {
                    notify(Event {
                        generation,
                        message: format!("exit:{reason}"),
                    });
                    drop(running.take());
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
    fn start(notify: impl Fn(String) + Send + 'static) -> Result<Self, String> {
        let mut child = launch::command()?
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
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                notify(format!("line:{line}"));
            }
            let message = match errors.join().ok().flatten() {
                Some(last) => format!("exit:wbd stopped: {last}"),
                None => "exit:wbd stopped".into(),
            };
            notify(message);
        });
        Ok(Self { child, stdin })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stdin.take(); // EOF lets wbd clean up its agent sessions and PTYs.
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
