//! Codespaces: a folder opened in the workbench, its files, and where its
//! git repository stands.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// A folder opened in the workbench. Nothing is written into the folder itself.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Codespace {
    pub id: String,
    /// Absolute, with links resolved.
    pub path: String,
    /// What it is called. For a folder you opened, the folder's own name. For one the
    /// workbench made, the main repo and the name of the work: `web-fix-login`.
    pub name: String,
    /// When it was last opened, in milliseconds since 1970.
    pub opened: u64,
    /// True for a scratchpad: a folder the workbench made, for something
    /// you asked that is not about a repo.
    #[serde(default)]
    pub scratch: bool,
    /// The repo the work started from, by its folder's name. None while there is no repo in
    /// it, and for a folder you opened.
    #[serde(default)]
    pub main: Option<String>,
    /// The name of the work, in a codespace the workbench made: the branch in every repo in it.
    #[serde(default)]
    pub work: Option<String>,
    /// True once the work was named. Until then its name is the first words you wrote.
    #[serde(default)]
    pub named: bool,
}

/// A codespace as Home lists it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CodespaceView {
    pub codespace: Codespace,
    /// False when the folder was moved or deleted.
    pub exists: bool,
    /// The branch it is on, read from the folder without running git: listing and opening a
    /// codespace never wait for git. None outside git.
    pub branch: Option<String>,
    /// The repos in it, by name, when its folder is not a repo itself: each a folder of its
    /// own directly inside.
    pub repos: Vec<String>,
}

/// Where things are kept, and what the workbench keeps there.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// The folder your clones are in, as you wrote it. `~` is your home folder.
    pub repos: String,
    /// The folder the workbench keeps its own things in, as you wrote it: a checkout for
    /// each pull request you work on with the agent.
    pub own: String,
    /// How many clones were found in `repos`.
    pub clones: u32,
    /// The checkouts of pull requests there are, each by its folder.
    pub checkouts: Vec<String>,
    /// The ones whose pull request ended that are kept all the same: they hold work that
    /// was not committed or not pushed.
    pub kept: Vec<String>,
    /// The Azure DevOps organizations that are asked for pull requests, by name.
    pub organizations: Vec<String>,
    /// True when you wrote them. False when they are the ones your clones are from.
    pub organizations_written: bool,
    /// Whether Claude Code asks you before it edits a file or runs a command. When not, it
    /// does anything without asking, as Pi does.
    pub claude_asks: bool,
}

/// A folder to pick when opening one.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub name: String,
    pub path: String,
    /// Its branch, when it is a git repository.
    pub branch: Option<String>,
}

/// A file, as the editor opens it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FileView {
    pub path: String,
    pub content: FileContent,
    /// When it last changed, in milliseconds since 1970. 0 for a missing file.
    pub modified: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FileContent {
    /// `truncated` when the file is longer than what was sent.
    Text {
        text: String,
        truncated: bool,
    },
    /// Not text. Only its size is sent.
    Binary {
        size: u64,
    },
    Missing,
}

/// Where a folder's repository stands.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub summary: GitSummary,
    /// What is staged for the next commit, relative to the folder asked about.
    pub staged: Vec<GitFile>,
    /// What changed and is not staged, new files too, relative to the folder asked about.
    pub files: Vec<GitFile>,
    /// What this branch's commits changed since it left the branch it came from. None on that
    /// branch itself, with no commits of its own, or where no such branch is found.
    pub base: Option<GitBase>,
}

/// What a branch's own commits changed, since the branch it came from.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct GitBase {
    /// The branch it came from, as git names it: `origin/main`.
    pub name: String,
    /// The commit it left that branch at: what its changes are against.
    pub fork: String,
    /// How many commits it has of its own.
    pub commits: u32,
    pub files: Vec<GitFile>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct GitSummary {
    pub branch: String,
    /// How many files changed.
    pub files: u32,
    /// Lines added and removed since the last commit.
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct GitFile {
    pub path: String,
    pub mark: GitMark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum GitMark {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

/// A terminal in a codespace's folder: a shell of its own.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Terminal {
    pub id: String,
    /// Where it started, absolute.
    pub cwd: String,
    /// What runs in it now, or the shell's name when nothing does.
    pub title: String,
    /// Something other than the shell is running.
    pub running: bool,
}
