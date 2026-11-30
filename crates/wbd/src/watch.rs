//! Says when what the page shows changes on disk, so the page never asks again on a timer.
//!
//! One codespace is watched at a time: the one on screen. Linux's inotify is told of every
//! folder in it that git does not ignore, of each folder open in its tree and the folder of each
//! file open in its editor even where git ignores them, and of each repo's git folder, where a
//! commit, a checkout, staging or a fetch shows. Nothing runs while nothing changes. What
//! inotify says over a moment is gathered and sent as one `changed` event, naming only what the
//! page shows: the folders whose list changed, the open files that were written, and the repos
//! where git may stand elsewhere now. A change to a file git ignores is no change to a repo.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{CString, OsStr};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use libc::{
    IN_CLOEXEC, IN_CLOSE_WRITE, IN_CREATE, IN_DELETE, IN_EXCL_UNLINK, IN_IGNORED, IN_ISDIR,
    IN_MOVED_FROM, IN_MOVED_TO, IN_NONBLOCK, IN_ONLYDIR, IN_Q_OVERFLOW,
};
use protocol::Event;
use tokio::io::unix::AsyncFd;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;

use crate::git;
use crate::log::{self, LogKind};

/// How long what inotify says is gathered before it is told: a save, a checkout or a build is
/// many changes at once.
const SETTLE: Duration = Duration::from_millis(150);
/// How many answers to whether a path is ignored a repo keeps.
const KNOWN: usize = 10_000;
/// How many paths git is asked about at once.
const CHUNK: usize = 200;

/// A folder's list changing.
const LISTED: u32 = IN_CREATE | IN_DELETE | IN_MOVED_FROM | IN_MOVED_TO;
const MASK: u32 = LISTED | IN_CLOSE_WRITE | IN_ONLYDIR | IN_EXCL_UNLINK;

/// What the page shows, as it gave it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub dir: Option<String>,
    pub repos: Vec<String>,
    pub folders: Vec<String>,
    pub files: Vec<String>,
}

/// Where wbd is told what to watch.
pub struct Watch {
    asked: UnboundedSender<Wanted>,
}

impl Watch {
    /// Starts the watcher. What it says goes to `out`.
    pub fn start(out: UnboundedSender<String>) -> Self {
        let (asked, wanted) = mpsc::unbounded_channel();
        tokio::spawn(run(wanted, out));
        Watch { asked }
    }

    /// Watches this from now on, instead of what was watched.
    pub fn set(&self, wanted: Wanted) {
        let _ = self.asked.send(wanted);
    }
}

async fn run(mut asked: UnboundedReceiver<Wanted>, out: UnboundedSender<String>) {
    let mut watched: Option<Watched> = None;
    // When what was heard is told. None while nothing was.
    let mut due: Option<Instant> = None;
    loop {
        let fd = watched.as_ref().map(|watched| watched.fd.clone());
        tokio::select! {
            wanted = asked.recv() => {
                let Some(mut wanted) = wanted else { return };
                // Only the last of several asks matters.
                while let Ok(next) = asked.try_recv() {
                    wanted = next;
                }
                watched = follow(watched.take(), wanted).await;
                due = None;
            }
            heard = hear(fd) => {
                let Some(now) = watched.as_mut() else { continue };
                match heard {
                    Ok(bytes) => {
                        now.take(&bytes);
                        if due.is_none() && !now.pending.is_empty() {
                            due = Some(Instant::now() + SETTLE);
                        }
                    }
                    Err(err) => {
                        log::note(LogKind::Wbd, &format!("stopped watching: {err}"));
                        watched = None;
                    }
                }
            }
            () = until(due) => {
                due = None;
                let Some(now) = watched.as_mut() else { continue };
                if now.settle(&out).await {
                    // A .gitignore changed: what is ignored is asked again from the start.
                    let wanted = now.wanted.clone();
                    watched = build(wanted).await;
                }
            }
        }
    }
}

/// Keeps what is watched when only the folders and files open changed. A codespace or a repo
/// that changed is watched from the start.
async fn follow(was: Option<Watched>, wanted: Wanted) -> Option<Watched> {
    wanted.dir.as_ref()?;
    match was {
        Some(mut was) if was.wanted.dir == wanted.dir && was.wanted.repos == wanted.repos => {
            was.declare(&wanted);
            was.wanted = wanted;
            Some(was)
        }
        _ => build(wanted).await,
    }
}

/// What inotify says next, as the bytes it gave. Never, while nothing is watched.
async fn hear(fd: Option<Arc<AsyncFd<OwnedFd>>>) -> io::Result<Vec<u8>> {
    let Some(fd) = fd else {
        return std::future::pending().await;
    };
    let mut bytes = vec![0u8; 64 * 1024];
    loop {
        let mut ready = fd.readable().await?;
        let read = ready.try_io(|inner| {
            let n =
                unsafe { libc::read(inner.as_raw_fd(), bytes.as_mut_ptr().cast(), bytes.len()) };
            match n {
                n if n < 0 => Err(io::Error::last_os_error()),
                n => Ok(n as usize),
            }
        });
        match read {
            Ok(Ok(n)) => {
                bytes.truncate(n);
                return Ok(bytes);
            }
            Ok(Err(err)) => return Err(err),
            Err(_would_block) => continue,
        }
    }
}

async fn until(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due).await,
        None => std::future::pending().await,
    }
}

/// A repo in the codespace.
struct Repo {
    /// Its folder, as the page named it.
    given: String,
    path: PathBuf,
    /// What git ignores in it: folders, whose insides are not watched, and files.
    ignored: HashSet<PathBuf>,
    /// Paths that changed since, and whether git ignores each.
    known: HashMap<PathBuf, bool>,
}

/// A folder inotify watches.
struct Dir {
    path: PathBuf,
    /// The repo it is in, if any.
    repo: Option<usize>,
    /// For a git folder, the repos it is the git folder of. Empty for one of the codespace's.
    git: Vec<usize>,
    /// A folder under `refs`, where a new folder is watched too.
    refs: bool,
}

/// What was heard and not told yet.
#[derive(Default)]
struct Pending {
    folders: HashSet<PathBuf>,
    files: HashSet<PathBuf>,
    repos: HashSet<usize>,
    /// Paths in a repo not known to be ignored or not, with whether each is a new folder.
    unsure: HashMap<PathBuf, (usize, bool)>,
    /// New folders to watch, with their repo.
    new: Vec<(PathBuf, Option<usize>)>,
    /// inotify lost track: everything may have changed.
    everything: bool,
    /// A .gitignore changed.
    rebuild: bool,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.folders.is_empty()
            && self.files.is_empty()
            && self.repos.is_empty()
            && self.unsure.is_empty()
            && self.new.is_empty()
            && !self.everything
            && !self.rebuild
    }
}

struct Watched {
    fd: Arc<AsyncFd<OwnedFd>>,
    wanted: Wanted,
    repos: Vec<Repo>,
    dirs: HashMap<i32, Dir>,
    wds: HashMap<PathBuf, i32>,
    /// The folders open in the tree and the files open in the editor, each with its name as
    /// the page gave it.
    folders: HashMap<PathBuf, String>,
    files: HashMap<PathBuf, String>,
    /// inotify can watch no more: it was said once.
    full: bool,
    pending: Pending,
}

/// Watches a codespace from the start: asks git what each repo ignores and where its git folder
/// is, then watches every folder but those.
async fn build(wanted: Wanted) -> Option<Watched> {
    let dir = PathBuf::from(wanted.dir.as_ref()?);
    let running = log::begin(LogKind::Wbd, "watch", wanted.dir.as_deref(), true);
    let fd = unsafe { libc::inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
    if fd < 0 {
        running.failed(&io::Error::last_os_error().to_string());
        return None;
    }
    // SAFETY: the fd was just opened, and the OwnedFd that holds it is only ever this one.
    let fd = match unsafe { AsyncFd::register(OwnedFd::from_raw_fd(fd)) } {
        Ok(fd) => Arc::new(fd),
        Err(err) => {
            running.failed(&err.to_string());
            return None;
        }
    };
    let mut repos = Vec::new();
    let mut gits = Vec::new();
    for given in &wanted.repos {
        let path = PathBuf::from(given);
        let Some(said) = git::quiet(
            &path,
            &["rev-parse", "--absolute-git-dir", "--git-common-dir"],
        )
        .await
        else {
            continue;
        };
        let said = String::from_utf8_lossy(&said);
        let mut lines = said.lines();
        let (Some(own), Some(common)) = (lines.next(), lines.next()) else {
            continue;
        };
        let common = std::fs::canonicalize(path.join(common)).unwrap_or_else(|_| path.join(common));
        let listed = git::quiet(
            &path,
            &[
                "ls-files",
                "-z",
                "--others",
                "--ignored",
                "--exclude-standard",
                "--directory",
            ],
        )
        .await
        .unwrap_or_default();
        repos.push(Repo {
            given: given.clone(),
            ignored: paths_in(&path, &listed),
            path,
            known: HashMap::new(),
        });
        gits.push((PathBuf::from(own), common));
    }
    let mut watched = Watched {
        fd,
        wanted: Wanted::default(),
        repos,
        dirs: HashMap::new(),
        wds: HashMap::new(),
        folders: HashMap::new(),
        files: HashMap::new(),
        full: false,
        pending: Pending::default(),
    };
    // A large repo has thousands of folders: they are walked off wbd's thread.
    let walked = tokio::task::spawn_blocking(move || {
        for (repo, (own, common)) in gits.into_iter().enumerate() {
            watched.add_git(&own, repo, false);
            if common != own {
                watched.add_git(&common, repo, false);
            }
            watched.walk_refs(&common.join("refs"), repo);
        }
        // What is open is watched first, so it is watched even when not all the rest can be.
        watched.declare(&wanted);
        watched.wanted = wanted;
        let top = watched.repo_of(&dir);
        watched.walk(vec![(dir, top)]);
        watched
    });
    match walked.await {
        Ok(watched) => {
            running.done();
            Some(watched)
        }
        Err(err) => {
            running.failed(&err.to_string());
            None
        }
    }
}

impl Watched {
    /// Takes in the folders and files the page has open. Each is watched even where git
    /// ignores it.
    fn declare(&mut self, wanted: &Wanted) {
        self.folders = wanted
            .folders
            .iter()
            .map(|given| (PathBuf::from(given), given.clone()))
            .collect();
        self.files = wanted
            .files
            .iter()
            .map(|given| (PathBuf::from(given), given.clone()))
            .collect();
        let mut dirs: Vec<PathBuf> = self.folders.keys().cloned().collect();
        dirs.extend(
            self.files
                .keys()
                .filter_map(|file| file.parent().map(Path::to_path_buf)),
        );
        for dir in dirs {
            let repo = self.repo_of(&dir);
            self.add(&dir, repo);
        }
    }

    /// The repo a path is in: the one whose folder is the longest start of it.
    fn repo_of(&self, path: &Path) -> Option<usize> {
        let inside = self
            .repos
            .iter()
            .enumerate()
            .filter(|(_, repo)| path.starts_with(&repo.path));
        inside
            .max_by_key(|(_, repo)| repo.path.as_os_str().len())
            .map(|(at, _)| at)
    }

    /// Watches one folder of the codespace. False when it could not be.
    fn add(&mut self, dir: &Path, repo: Option<usize>) -> bool {
        if self.wds.contains_key(dir) {
            return true;
        }
        let Some(wd) = self.watch(dir) else {
            return false;
        };
        self.dirs.entry(wd).or_insert_with(|| Dir {
            path: dir.to_path_buf(),
            repo,
            git: Vec::new(),
            refs: false,
        });
        self.wds.insert(dir.to_path_buf(), wd);
        true
    }

    /// Watches a git folder of `repo`. Two repos can share one: worktrees of one clone.
    fn add_git(&mut self, dir: &Path, repo: usize, refs: bool) -> bool {
        if let Some(wd) = self.wds.get(dir)
            && let Some(known) = self.dirs.get_mut(wd)
        {
            if !known.git.contains(&repo) {
                known.git.push(repo);
            }
            return true;
        }
        let Some(wd) = self.watch(dir) else {
            return false;
        };
        self.dirs.insert(
            wd,
            Dir {
                path: dir.to_path_buf(),
                repo: None,
                git: vec![repo],
                refs,
            },
        );
        self.wds.insert(dir.to_path_buf(), wd);
        true
    }

    fn watch(&mut self, dir: &Path) -> Option<i32> {
        let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
        let wd = unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), path.as_ptr(), MASK) };
        if wd >= 0 {
            return Some(wd);
        }
        if io::Error::last_os_error().raw_os_error() == Some(libc::ENOSPC) && !self.full {
            self.full = true;
            log::note(
                LogKind::Wbd,
                &format!(
                    "can't watch more than {} folders, so changes in the rest aren't seen. Raise fs.inotify.max_user_watches to see them.",
                    self.wds.len()
                ),
            );
        }
        None
    }

    /// Watches each folder from `starts` down, but for `.git` and what git ignores.
    fn walk(&mut self, starts: Vec<(PathBuf, Option<usize>)>) {
        let mut queue = VecDeque::from(starts);
        while let Some((dir, repo)) = queue.pop_front() {
            if !self.add(&dir, repo) {
                if self.full {
                    return;
                }
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                // A link is not followed: it can lead out of the codespace, or round in a circle.
                if !entry.file_type().is_ok_and(|kind| kind.is_dir()) || entry.file_name() == ".git"
                {
                    continue;
                }
                let path = entry.path();
                let repo = self
                    .repos
                    .iter()
                    .position(|repo| repo.path == path)
                    .or(repo);
                if repo.is_some_and(|repo| self.repos[repo].ignored.contains(&path)) {
                    continue;
                }
                queue.push_back((path, repo));
            }
        }
    }

    /// Watches `refs` and the folders in it, where a branch is a file.
    fn walk_refs(&mut self, refs: &Path, repo: usize) {
        let mut queue = VecDeque::from([refs.to_path_buf()]);
        while let Some(dir) = queue.pop_front() {
            if !self.add_git(&dir, repo, true) {
                continue;
            }
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    queue.push_back(entry.path());
                }
            }
        }
    }

    /// Stops watching a folder that went, and every folder in it.
    fn forget(&mut self, gone: &Path) {
        let inside: Vec<(PathBuf, i32)> = self
            .wds
            .iter()
            .filter(|(path, _)| path.starts_with(gone))
            .map(|(path, wd)| (path.clone(), *wd))
            .collect();
        for (path, wd) in inside {
            unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), wd) };
            self.wds.remove(&path);
            self.dirs.remove(&wd);
        }
    }

    /// Takes in what inotify said.
    fn take(&mut self, bytes: &[u8]) {
        let mut at = 0;
        while at + 16 <= bytes.len() {
            let word = |from: usize| {
                u32::from_ne_bytes(bytes[from..from + 4].try_into().expect("four bytes"))
            };
            let (wd, mask, len) = (word(at) as i32, word(at + 4), word(at + 12) as usize);
            let name = &bytes[at + 16..(at + 16 + len).min(bytes.len())];
            let name = &name[..name
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(name.len())];
            at += 16 + len;
            self.heard(wd, mask, OsStr::from_bytes(name));
        }
    }

    fn heard(&mut self, wd: i32, mask: u32, name: &OsStr) {
        if mask & IN_Q_OVERFLOW != 0 {
            self.pending.everything = true;
            return;
        }
        if mask & IN_IGNORED != 0 {
            if let Some(dir) = self.dirs.remove(&wd) {
                self.wds.remove(&dir.path);
            }
            return;
        }
        let Some(dir) = self.dirs.get(&wd) else {
            return;
        };
        let path = dir.path.join(name);
        let new_dir = mask & IN_ISDIR != 0 && mask & (IN_CREATE | IN_MOVED_TO) != 0;
        if !dir.git.is_empty() {
            // git takes a lock to write, and lets it go when it is done: only the second is news.
            if name.as_bytes().ends_with(b".lock") {
                return;
            }
            let (repos, refs) = (dir.git.clone(), dir.refs);
            if refs && new_dir {
                for repo in &repos {
                    self.walk_refs(&path, *repo);
                }
            }
            self.pending.repos.extend(repos);
            return;
        }
        let (folder, repo) = (dir.path.clone(), dir.repo);
        if mask & LISTED != 0 && self.folders.contains_key(&folder) {
            self.pending.folders.insert(folder);
        }
        if self.files.contains_key(&path) {
            self.pending.files.insert(path.clone());
        }
        if mask & IN_ISDIR != 0 && mask & IN_MOVED_FROM != 0 {
            self.forget(&path);
        }
        if name == ".git" {
            return;
        }
        let Some(at) = repo else {
            if new_dir {
                self.pending.new.push((path, None));
            }
            return;
        };
        if name == ".gitignore" {
            self.pending.rebuild = true;
            self.pending.repos.insert(at);
            return;
        }
        let repo = &self.repos[at];
        let ignored = match repo.ignored.contains(&path) {
            true => Some(true),
            false => repo.known.get(&path).copied(),
        };
        match ignored {
            Some(true) => {}
            Some(false) => {
                self.pending.repos.insert(at);
                if new_dir {
                    self.pending.new.push((path, Some(at)));
                }
            }
            None => {
                let unsure = self.pending.unsure.entry(path).or_insert((at, false));
                unsure.1 |= new_dir;
            }
        }
    }

    /// Tells the page what changed since it was last told. True when a .gitignore changed, so
    /// everything is to be watched again.
    async fn settle(&mut self, out: &UnboundedSender<String>) -> bool {
        let mut pending = std::mem::take(&mut self.pending);
        // Whether git ignores what changed, asked of each repo once.
        let mut asking: HashMap<usize, Vec<(PathBuf, bool)>> = HashMap::new();
        for (path, (repo, new_dir)) in pending.unsure.drain() {
            asking.entry(repo).or_default().push((path, new_dir));
        }
        for (at, paths) in asking {
            let ignored =
                ignored_among(&self.repos[at].path, paths.iter().map(|(path, _)| path)).await;
            let repo = &mut self.repos[at];
            if repo.known.len() > KNOWN {
                repo.known.clear();
            }
            for (path, new_dir) in paths {
                let is = ignored.iter().any(|ignored| path.starts_with(ignored));
                repo.known.insert(path.clone(), is);
                if !is {
                    pending.repos.insert(at);
                    if new_dir {
                        pending.new.push((path, Some(at)));
                    }
                }
            }
            // Inside a new folder, what git listed is ignored, so the walk leaves it out.
            repo.ignored.extend(ignored);
        }
        if !pending.new.is_empty() {
            self.walk(std::mem::take(&mut pending.new));
        }
        if pending.everything {
            pending.folders.extend(self.folders.keys().cloned());
            pending.files.extend(self.files.keys().cloned());
            pending.repos.extend(0..self.repos.len());
        }
        let named = |paths: &HashSet<PathBuf>, given: &HashMap<PathBuf, String>| -> Vec<String> {
            paths
                .iter()
                .filter_map(|path| given.get(path).cloned())
                .collect()
        };
        let changed = Event::Changed {
            folders: named(&pending.folders, &self.folders),
            files: named(&pending.files, &self.files),
            repos: pending
                .repos
                .iter()
                .map(|at| self.repos[*at].given.clone())
                .collect(),
        };
        if let Event::Changed {
            folders,
            files,
            repos,
        } = &changed
            && (!folders.is_empty() || !files.is_empty() || !repos.is_empty())
        {
            let _ = out.send(protocol::event(&changed));
        }
        pending.rebuild
    }
}

/// Which of `paths` git ignores in the repo at `dir`. For a folder git ignores whole, it names
/// the folder. Nothing, when git can't say.
async fn ignored_among<'a>(
    dir: &Path,
    paths: impl Iterator<Item = &'a PathBuf>,
) -> HashSet<PathBuf> {
    let paths: Vec<&PathBuf> = paths.collect();
    let mut ignored = HashSet::new();
    for chunk in paths.chunks(CHUNK) {
        let mut args: Vec<&str> = vec![
            "--literal-pathspecs",
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "--",
        ];
        args.extend(chunk.iter().filter_map(|path| path.to_str()));
        if let Some(listed) = git::quiet(dir, &args).await {
            ignored.extend(paths_in(dir, &listed));
        }
    }
    ignored
}

/// The paths git listed, each ended with NUL and relative to `dir`.
fn paths_in(dir: &Path, listed: &[u8]) -> HashSet<PathBuf> {
    listed
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| dir.join(OsStr::from_bytes(path.strip_suffix(b"/").unwrap_or(path))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let done = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    /// The next `changed` event, or None if there is none within a while.
    async fn next(lines: &mut UnboundedReceiver<String>) -> Option<serde_json::Value> {
        let line = tokio::time::timeout(Duration::from_secs(3), lines.recv())
            .await
            .ok()??;
        Some(serde_json::from_str::<serde_json::Value>(&line).unwrap()["params"].clone())
    }

    #[tokio::test(flavor = "current_thread")]
    async fn says_what_changed_and_nothing_git_ignores() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("build/deep")).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join(".gitignore"), "build/\n*.log\n").unwrap();
        std::fs::write(root.join("src/a.txt"), "a").unwrap();
        std::fs::write(root.join("server.log"), "").unwrap();
        let (root_s, src_s) = (
            root.display().to_string(),
            root.join("src").display().to_string(),
        );
        let file_s = root.join("src/a.txt").display().to_string();

        let (out, mut lines) = mpsc::unbounded_channel();
        let watch = Watch::start(out);
        watch.set(Wanted {
            dir: Some(root_s.clone()),
            repos: vec![root_s.clone()],
            folders: vec![root_s.clone(), src_s.clone()],
            files: vec![file_s.clone()],
        });
        tokio::time::sleep(Duration::from_millis(300)).await;

        // Written in a folder git ignores, and to a file it ignores: nothing to tell.
        std::fs::write(root.join("build/deep/out.o"), "x").unwrap();
        std::fs::write(root.join("server.log"), "x").unwrap();
        assert_eq!(next(&mut lines).await, None);

        // The open file written: the file, and its repo.
        std::fs::write(root.join("src/a.txt"), "b").unwrap();
        let said = next(&mut lines).await.unwrap();
        assert_eq!(said["files"], serde_json::json!([file_s]));
        assert_eq!(said["repos"], serde_json::json!([root_s]));
        assert_eq!(said["folders"], serde_json::json!([]));

        // A new file: the open folder it is in lists more.
        std::fs::write(root.join("src/b.txt"), "b").unwrap();
        let said = next(&mut lines).await.unwrap();
        assert_eq!(said["folders"], serde_json::json!([src_s]));

        // A new folder is watched too: what is written in it changes the repo.
        std::fs::create_dir(root.join("src/new")).unwrap();
        let _ = next(&mut lines).await.unwrap();
        std::fs::write(root.join("src/new/c.txt"), "c").unwrap();
        let said = next(&mut lines).await.unwrap();
        assert_eq!(said["repos"], serde_json::json!([root_s]));

        // Staging shows in the git folder.
        git(&root, &["add", "src/a.txt"]);
        let said = next(&mut lines).await.unwrap();
        assert_eq!(said["repos"], serde_json::json!([root_s]));

        // Stopped, nothing more is said.
        watch.set(Wanted::default());
        tokio::time::sleep(Duration::from_millis(100)).await;
        std::fs::write(root.join("src/a.txt"), "c").unwrap();
        assert_eq!(next(&mut lines).await, None);
    }
}
