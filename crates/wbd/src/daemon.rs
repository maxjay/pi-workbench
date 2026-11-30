//! wbd as a daemon: one per user, running on its own in WSL, so what it runs outlives any
//! window. `wbd serve` is the daemon itself. `wbd start` makes sure one is running, starting it
//! if not, and says how to reach it. `wbd stop` ends it.
//!
//! The daemon holds a lock on `wbd.lock` in its data folder for as long as it runs, and writes
//! `wbd.json` there, readable only by you, once it listens: its port and the token a page must
//! show to connect.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How long `wbd start` waits for a daemon it started to listen, or one it stopped to end.
const PATIENCE: Duration = Duration::from_secs(10);

/// How to reach the daemon, and which build of wbd it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Running {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub version: String,
    /// The file it runs from, by device and inode: a wbd built or installed since is another.
    pub dev: u64,
    pub ino: u64,
}

/// What a page needs to connect, as `wbd start` prints it.
#[derive(Serialize)]
struct Address<'a> {
    port: u16,
    token: &'a str,
    version: &'a str,
}

enum State {
    Stopped,
    /// Locked, but not listening yet.
    Starting,
    Running(Running),
}

fn lock_path(data: &Path) -> PathBuf {
    data.join("wbd.lock")
}

fn running_path(data: &Path) -> PathBuf {
    data.join("wbd.json")
}

/// The lock the daemon holds while it runs. Released when dropped, or when the daemon ends.
pub struct Lock {
    _held: File,
}

/// Takes the daemon's lock. None if another daemon holds it.
pub fn lock(data: &Path) -> std::io::Result<Option<Lock>> {
    std::fs::create_dir_all(data)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(lock_path(data))?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        Ok(Some(Lock { _held: file }))
    } else {
        Ok(None)
    }
}

/// Says how to reach this daemon, in a file only you can read.
pub fn announce(data: &Path, port: u16, token: &str) -> std::io::Result<()> {
    let exe = std::fs::metadata("/proc/self/exe")?;
    let running = Running {
        pid: std::process::id(),
        port,
        token: token.into(),
        version: crate::VERSION.into(),
        dev: exe.dev(),
        ino: exe.ino(),
    };
    let path = running_path(data);
    let new = path.with_extension("json.new");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&new)?;
    file.write_all(serde_json::to_string(&running)?.as_bytes())?;
    std::fs::rename(new, path)
}

/// Takes back what [`announce`] said, as the daemon ends.
pub fn withdraw(data: &Path) {
    let _ = std::fs::remove_file(running_path(data));
}

/// A token no one can guess: 32 random bytes, in hex.
pub fn token() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn state(data: &Path) -> State {
    match lock(data) {
        Ok(Some(_free)) => State::Stopped,
        // A data folder that can't be written to: starting will say why.
        Err(_) => State::Stopped,
        Ok(None) => std::fs::read(running_path(data))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Running>(&bytes).ok())
            .filter(|running| Path::new("/proc").join(running.pid.to_string()).exists())
            .map_or(State::Starting, State::Running),
    }
}

/// Whether the daemon runs from another file than this wbd does: an older build, or another wbd.
fn other_build(running: &Running) -> bool {
    std::fs::metadata("/proc/self/exe")
        .is_ok_and(|exe| (exe.dev(), exe.ino()) != (running.dev, running.ino))
}

/// `wbd start`: makes sure a daemon of this very build is running, and prints how to reach it,
/// as one line of JSON. With `hold`, it then stays until its input closes: the app keeps it
/// open, so WSL keeps running while its window does.
pub fn start(data: &Path, hold: bool) -> ExitCode {
    let running = match ensure(data) {
        Ok(running) => running,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    let address = Address {
        port: running.port,
        token: &running.token,
        version: &running.version,
    };
    let line = serde_json::to_string(&address).expect("an address is JSON");
    let mut stdout = std::io::stdout();
    if writeln!(stdout, "{line}")
        .and_then(|()| stdout.flush())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    if hold {
        for _ in std::io::stdin().lock().lines() {}
    }
    ExitCode::SUCCESS
}

fn ensure(data: &Path) -> Result<Running, String> {
    let deadline = Instant::now() + PATIENCE;
    let mut started = false;
    loop {
        match state(data) {
            State::Running(running) if !other_build(&running) => return Ok(running),
            // A wbd built or installed since replaces the one that runs.
            State::Running(running) => stop_pid(data, running.pid)?,
            State::Starting => {}
            State::Stopped if started => return Err(failed(data)),
            State::Stopped => {
                spawn(data)?;
                started = true;
            }
        }
        if Instant::now() > deadline {
            return Err(match started {
                true => failed(data),
                false => "wbd is starting, but did not finish".into(),
            });
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Starts `wbd serve` in a session of its own, so it outlives whatever started it.
fn spawn(data: &Path) -> Result<(), String> {
    std::fs::create_dir_all(data)
        .map_err(|err| format!("couldn't make {}: {err}", data.display()))?;
    let exe = std::env::current_exe().map_err(|err| format!("couldn't find wbd itself: {err}"))?;
    let errors = OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("wbd.err"))
        .map_err(|err| format!("couldn't open wbd.err: {err}"))?;
    let mut command = Command::new(exe);
    command
        .arg("serve")
        .current_dir(std::env::var_os("HOME").unwrap_or_else(|| "/".into()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(errors);
    // Forked twice: the daemon is no child of this, so nothing here has to wait for it, and in
    // a session of its own, so nothing that ends here ends it.
    unsafe {
        command.pre_exec(|| match libc::fork() {
            -1 => Err(std::io::Error::last_os_error()),
            0 => {
                libc::setsid();
                Ok(())
            }
            _ => libc::_exit(0),
        });
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("couldn't start wbd: {err}"))?;
    let _ = child.wait();
    Ok(())
}

/// Why a daemon that was started is not running: the last thing it wrote to `wbd.err`.
fn failed(data: &Path) -> String {
    let said = std::fs::read_to_string(data.join("wbd.err")).unwrap_or_default();
    match said.lines().rev().find(|line| !line.trim().is_empty()) {
        Some(last) => format!("wbd stopped: {last}"),
        None => "wbd stopped as it started".into(),
    }
}

/// `wbd stop`: ends the daemon, and with it every agent and terminal it runs.
pub fn stop(data: &Path) -> ExitCode {
    let result = match state(data) {
        State::Stopped => Ok(()),
        State::Running(running) => stop_pid(data, running.pid),
        State::Starting => Err("wbd is starting: stop it once it has".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

/// Asks the daemon to end, and waits until it has. One that won't is killed.
fn stop_pid(data: &Path, pid: u32) -> Result<(), String> {
    let pid = pid as libc::pid_t;
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        if matches!(state(data), State::Stopped) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
    std::thread::sleep(Duration::from_millis(200));
    match state(data) {
        State::Stopped => {
            withdraw(data);
            Ok(())
        }
        _ => Err(format!("wbd ({pid}) did not stop")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_daemon_holds_the_lock_and_says_how_to_reach_it() {
        let dir = tempfile::tempdir().unwrap();
        let held = lock(dir.path()).unwrap().expect("the lock is free");
        assert!(matches!(state(dir.path()), State::Starting));
        // flock is per open file: a second open of it does not get it.
        assert!(lock(dir.path()).unwrap().is_none());

        announce(dir.path(), 4321, "secret").unwrap();
        let mode = std::fs::metadata(running_path(dir.path())).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600, "only you can read the token");
        match state(dir.path()) {
            State::Running(running) => {
                assert_eq!((running.port, running.token.as_str()), (4321, "secret"));
                assert_eq!(running.pid, std::process::id());
                assert!(!other_build(&running), "the same file is the same build");
            }
            _ => panic!("it is running"),
        }

        // Another test's process, forked but not yet started, may hold the lock a moment longer.
        drop(held);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !matches!(state(dir.path()), State::Stopped) {
            assert!(Instant::now() < deadline, "the lock is free once let go");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn tokens_are_long_and_differ() {
        let (a, b) = (token().unwrap(), token().unwrap());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }
}
