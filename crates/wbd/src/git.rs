//! Git, asked through the `git` command: where a repository stands, and a
//! file as the last commit has it. A folder outside git, or no `git` at
//! all, is not an error: there's just nothing to say.

use std::path::{Path, PathBuf};

use protocol::{GitBase, GitFile, GitMark, GitStatus, GitSummary};
use tokio::process::Command;

use crate::log::{self, LogKind};

/// Runs git in `dir`, giving what it printed if it succeeded. These are asked often, and git
/// refusing one is an answer, such as a folder that is not a repo. So in the log they are
/// quiet: one is written only if it takes long or git could not be run.
async fn git(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    call(dir, args, None, true).await.ok()
}

/// Runs git in `dir` as [`git`] does: quiet in the log, and None if it refused.
pub async fn quiet(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    git(dir, args).await
}

/// Runs git in `dir`, giving what it printed, or why it failed. With `patience`, it is given
/// up on after that long.
pub async fn run(
    dir: &Path,
    args: &[&str],
    patience: Option<std::time::Duration>,
) -> Result<Vec<u8>, String> {
    call(dir, args, patience, false).await
}

async fn call(
    dir: &Path,
    args: &[&str],
    patience: Option<std::time::Duration>,
    quiet: bool,
) -> Result<Vec<u8>, String> {
    let running = log::begin(LogKind::Git, &args.join(" "), dir.to_str(), quiet);
    let going = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        // wbd's own stdin is the page's; nothing else may touch it.
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = match patience {
        Some(patience) => match tokio::time::timeout(patience, going).await {
            Ok(output) => output,
            Err(_) => Err(std::io::Error::other(format!(
                "it took more than {} s",
                patience.as_secs()
            ))),
        },
        None => going.await,
    };
    match output {
        Ok(output) if output.status.success() => {
            running.done();
            Ok(output.stdout)
        }
        Ok(output) => {
            let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
            match quiet {
                true => running.done(),
                false => running.failed(&why),
            }
            Err(why)
        }
        Err(err) => {
            let why = format!("couldn't run git: {err}");
            running.failed(&why);
            Err(why)
        }
    }
}

/// Where the repository `dir` is in stands, with changed files relative to
/// `dir`. None outside git.
pub async fn status(dir: &Path) -> Option<GitStatus> {
    let top = git(dir, &["rev-parse", "--show-toplevel"]).await?;
    let root = PathBuf::from(String::from_utf8_lossy(&top).trim());
    let listed = git(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "--branch",
            "--untracked-files=all",
            "-z",
            "--",
            ".",
        ],
    )
    .await?;
    let (branch, staged, changed) = parse_status(&String::from_utf8_lossy(&listed));
    let (added, removed) = match git(dir, &["diff", "--numstat", "HEAD", "--", "."]).await {
        Some(numstat) => parse_numstat(&String::from_utf8_lossy(&numstat)),
        // No commit yet: everything is new, and nothing is counted.
        None => (0, 0),
    };
    // git names files from the repository's top; the folder may be inside it.
    let inside = dir
        .canonicalize()
        .ok()
        .and_then(|dir| {
            dir.strip_prefix(root.canonicalize().ok()?)
                .ok()
                .map(Path::to_path_buf)
        })
        .unwrap_or_default();
    let here = |listed: Listed| -> Vec<GitFile> {
        listed
            .into_iter()
            .filter_map(|(path, mark)| {
                let path = Path::new(&path).strip_prefix(&inside).ok()?;
                Some(GitFile {
                    path: path.display().to_string(),
                    mark,
                })
            })
            .collect()
    };
    let (staged, files) = (here(staged), here(changed));
    Some(GitStatus {
        summary: GitSummary {
            branch,
            files: (staged.len() + files.len()) as u32,
            added,
            removed,
        },
        staged,
        files,
        base: base(dir).await,
    })
}

/// What this branch's commits changed since it left the branch it came from: the one `origin`
/// names as its own, or else `main` or `master`. Paths are relative to `dir`.
async fn base(dir: &Path) -> Option<GitBase> {
    let name = match git(dir, &["rev-parse", "--abbrev-ref", "origin/HEAD"]).await {
        Some(name) => String::from_utf8_lossy(&name).trim().to_string(),
        None => {
            let mut found = None;
            for name in ["origin/main", "origin/master", "main", "master"] {
                if git(dir, &["rev-parse", "--verify", "--quiet", name])
                    .await
                    .is_some()
                {
                    found = Some(name.to_string());
                    break;
                }
            }
            found?
        }
    };
    let fork = git(dir, &["merge-base", &name, "HEAD"]).await?;
    let fork = String::from_utf8_lossy(&fork).trim().to_string();
    let commits = git(dir, &["rev-list", "--count", &format!("{fork}..HEAD")]).await?;
    let commits = String::from_utf8_lossy(&commits).trim().parse().ok()?;
    if commits == 0 {
        return None;
    }
    let listed = git(
        dir,
        &["diff", "--name-status", "--relative", "-z", &fork, "HEAD"],
    )
    .await?;
    Some(GitBase {
        name,
        fork,
        commits,
        files: parse_name_status(&String::from_utf8_lossy(&listed)),
    })
}

/// Each file `diff --name-status -z` names, with its mark. A rename names the old path, then
/// the new one, which is the one kept.
fn parse_name_status(text: &str) -> Vec<GitFile> {
    let mut entries = text.split('\0').filter(|entry| !entry.is_empty());
    let mut files = Vec::new();
    while let (Some(code), Some(mut path)) = (entries.next(), entries.next()) {
        let mark = match code.as_bytes()[0] {
            b'A' => GitMark::Added,
            b'D' => GitMark::Deleted,
            b'R' | b'C' => {
                path = entries.next().unwrap_or(path);
                GitMark::Renamed
            }
            b'U' => GitMark::Conflicted,
            _ => GitMark::Modified,
        };
        files.push(GitFile {
            path: path.to_string(),
            mark,
        });
    }
    files
}

/// The files under `dir` that git tracks or would track, relative to `dir`:
/// what the repository ignores is left out. So is another repository inside
/// this one that git does not track: git names it as one folder, ending in
/// `/`. None outside git.
pub async fn files(dir: &Path) -> Option<Vec<String>> {
    let listed = git(
        dir,
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
    )
    .await?;
    let text = String::from_utf8_lossy(&listed);
    let names = text
        .split('\0')
        .filter(|name| !name.is_empty() && !name.ends_with('/'));
    Some(names.map(str::to_string).collect())
}

/// Where the folder's repository was cloned from. None outside git, or with no `origin`.
pub async fn origin(dir: &Path) -> Option<String> {
    let url = git(dir, &["remote", "get-url", "origin"]).await?;
    Some(String::from_utf8_lossy(&url).trim().to_string())
}

/// A file as a commit has it: `at`, or else the last one. None when it isn't in it, or isn't
/// text.
pub async fn original(path: &Path, at: Option<&str>) -> Option<String> {
    let dir = path.parent()?;
    let name = path.file_name()?.to_str()?;
    let at = at.unwrap_or("HEAD");
    // Only a commit's name: nothing git could read as an option.
    if at.starts_with('-') {
        return None;
    }
    let bytes = git(dir, &["show", &format!("{at}:./{name}")]).await?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

type Listed = Vec<(String, GitMark)>;

/// The branch from `status --branch`'s first entry, then each file as staged and each as
/// changed but not staged, with its mark: a file can be both. Entries end in NUL; a rename's
/// old name follows it.
fn parse_status(text: &str) -> (String, Listed, Listed) {
    let mut entries = text.split('\0').filter(|entry| !entry.is_empty());
    let mut branch = String::new();
    let (mut staged, mut changed) = (Vec::new(), Vec::new());
    while let Some(entry) = entries.next() {
        if let Some(head) = entry.strip_prefix("## ") {
            branch = branch_name(head);
            continue;
        }
        if entry.len() < 4 {
            continue;
        }
        let (code, path) = entry.split_at(3);
        let (x, y) = (code.as_bytes()[0], code.as_bytes()[1]);
        let path = path.to_string();
        match (x, y) {
            (b'?', _) => changed.push((path, GitMark::Untracked)),
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => {
                changed.push((path, GitMark::Conflicted))
            }
            _ => {
                let mark = match x {
                    b'R' | b'C' => {
                        entries.next();
                        Some(GitMark::Renamed)
                    }
                    b'A' => Some(GitMark::Added),
                    b'D' => Some(GitMark::Deleted),
                    b'M' | b'T' => Some(GitMark::Modified),
                    _ => None,
                };
                if let Some(mark) = mark {
                    staged.push((path.clone(), mark));
                }
                match y {
                    b'D' => changed.push((path, GitMark::Deleted)),
                    b'M' | b'T' => changed.push((path, GitMark::Modified)),
                    _ => {}
                }
            }
        }
    }
    (branch, staged, changed)
}

/// `main...origin/main [ahead 1]` is on main; `HEAD (no branch)` is on no
/// branch; `No commits yet on main` is on main too.
fn branch_name(head: &str) -> String {
    let head = head.strip_prefix("No commits yet on ").unwrap_or(head);
    let head = head.split(" [").next().unwrap_or(head);
    match head.split_once("...") {
        Some((branch, _)) => branch.to_string(),
        None if head.starts_with("HEAD") => "detached".to_string(),
        None => head.to_string(),
    }
}

/// Lines added and removed, from `diff --numstat`. Binary files count none.
fn parse_numstat(text: &str) -> (u32, u32) {
    text.lines().fold((0, 0), |(added, removed), line| {
        let mut parts = line.split('\t');
        let count = |part: Option<&str>| part.and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
        (added + count(parts.next()), removed + count(parts.next()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_branch_and_the_files() {
        let text = "## fix/guest...origin/fix/guest [ahead 2]\0 M src/Order.java\0?? notes.md\0R  new.rs\0old.rs\0A  added.rs\0 D gone.rs\0UU both.rs\0";
        let text = format!("{text}MM half.rs\0");
        let (branch, staged, changed) = parse_status(&text);
        assert_eq!(branch, "fix/guest");
        let of = |all: &[(&str, GitMark)]| -> Listed {
            all.iter().map(|(p, m)| (p.to_string(), *m)).collect()
        };
        assert_eq!(
            staged,
            of(&[
                ("new.rs", GitMark::Renamed),
                ("added.rs", GitMark::Added),
                ("half.rs", GitMark::Modified),
            ])
        );
        assert_eq!(
            changed,
            of(&[
                ("src/Order.java", GitMark::Modified),
                ("notes.md", GitMark::Untracked),
                ("gone.rs", GitMark::Deleted),
                ("both.rs", GitMark::Conflicted),
                ("half.rs", GitMark::Modified),
            ])
        );
    }

    #[test]
    fn reads_what_a_branch_changed() {
        let text = "M\0src/a.rs\0A\0b.rs\0R087\0old.rs\0new.rs\0D\0gone.rs\0";
        let files: Vec<_> = parse_name_status(text)
            .into_iter()
            .map(|f| (f.path, f.mark))
            .collect();
        assert_eq!(
            files,
            [
                ("src/a.rs".to_string(), GitMark::Modified),
                ("b.rs".to_string(), GitMark::Added),
                ("new.rs".to_string(), GitMark::Renamed),
                ("gone.rs".to_string(), GitMark::Deleted),
            ]
        );
    }

    #[test]
    fn names_odd_branches() {
        assert_eq!(branch_name("main"), "main");
        assert_eq!(branch_name("No commits yet on main"), "main");
        assert_eq!(branch_name("HEAD (no branch)"), "detached");
    }

    #[test]
    fn counts_lines() {
        assert_eq!(
            parse_numstat("3\t1\ta.rs\n-\t-\tlogo.png\n10\t0\tb.rs\n"),
            (13, 1)
        );
    }

    #[tokio::test]
    async fn asks_a_real_repository() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(args)
                .output()
                .unwrap()
        };
        run(&["init", "-q", "-b", "main"]);
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/a.txt"), "one\n").unwrap();
        run(&["add", "."]);
        run(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "first",
        ]);
        std::fs::write(dir.path().join("src/a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(dir.path().join("src/b.txt"), "new\n").unwrap();

        let status = status(&dir.path().join("src")).await.unwrap();
        assert_eq!(status.summary.branch, "main");
        assert_eq!((status.summary.added, status.summary.removed), (1, 0));
        let files: Vec<_> = status
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.mark))
            .collect();
        assert_eq!(
            files,
            [("a.txt", GitMark::Modified), ("b.txt", GitMark::Untracked)]
        );
        assert_eq!(
            original(&dir.path().join("src/a.txt"), None)
                .await
                .as_deref(),
            Some("one\n")
        );
        assert_eq!(original(&dir.path().join("src/b.txt"), None).await, None);
        assert_eq!(status.base, None);

        // A branch of its own, with a commit: what it changed since main.
        run(&["checkout", "-qb", "work"]);
        run(&["add", "."]);
        run(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "second",
        ]);
        std::fs::write(dir.path().join("src/c.txt"), "staged\n").unwrap();
        run(&["add", "src/c.txt"]);
        let status = super::status(&dir.path().join("src")).await.unwrap();
        let base = status.base.unwrap();
        assert_eq!((base.name.as_str(), base.commits), ("main", 1));
        // As the branch has it, and as it was where the branch began.
        let a = dir.path().join("src/a.txt");
        assert_eq!(original(&a, None).await.as_deref(), Some("one\ntwo\n"));
        assert_eq!(
            original(&a, Some(&base.fork)).await.as_deref(),
            Some("one\n")
        );
        assert_eq!(original(&a, Some("--output=x")).await, None);
        let files: Vec<_> = base
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.mark))
            .collect();
        assert_eq!(
            files,
            [("a.txt", GitMark::Modified), ("b.txt", GitMark::Added)]
        );
        let staged: Vec<_> = status
            .staged
            .iter()
            .map(|f| (f.path.as_str(), f.mark))
            .collect();
        assert_eq!(staged, [("c.txt", GitMark::Added)]);
        assert!(status.files.is_empty());
        let outside = tempfile::tempdir().unwrap();
        assert_eq!(super::status(outside.path()).await, None);
    }
}
