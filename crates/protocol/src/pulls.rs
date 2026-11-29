//! Pull requests, as dova reports them from Azure DevOps. The field names
//! are dova's own, so what it prints is read straight into these.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub id: u64,
    pub title: String,
    /// `active`, `completed` or `abandoned`.
    pub status: String,
    pub is_draft: bool,
    pub source_branch: String,
    pub target_branch: String,
    pub project: String,
    pub repo: String,
    /// Its page on Azure DevOps.
    pub url: String,
}

/// A pipeline run. `result` is nothing while it runs.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PipelineRun {
    pub id: u64,
    pub name: String,
    pub status: String,
    /// `succeeded`, `failed`, `canceled`, or nothing yet.
    pub result: Option<String>,
    pub queued_at: Option<String>,
    pub url: String,
}

/// One of your pull requests, as Home lists it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PullRow {
    #[serde(flatten)]
    pub pr: PullRequest,
    /// Its latest check, if it has one.
    pub check: Option<PipelineRun>,
    pub open_threads: u32,
    /// Where it opens from: the codespace that has its repo, by its id, or else a clone of
    /// the repo in your repos folder, by its path. Nothing when neither is there.
    #[serde(default)]
    pub codespace: Option<String>,
    /// Who opened it.
    #[serde(default)]
    pub author: Option<String>,
    /// Set when you or a team you are in is a reviewer of it: how you stand on it.
    #[serde(default)]
    pub review: Option<Reviewing>,
}

/// How you stand on a pull request you were asked to review.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct Reviewing {
    /// Your vote, in dova's word: `none`, `approved`, `approved with suggestions`,
    /// `waiting for author`, `rejected`.
    pub vote: String,
}

/// Someone in the organization, by their account there.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct Person {
    pub id: String,
    pub name: String,
    /// What they sign in with: it tells two people of one name apart.
    pub mail: Option<String>,
}

/// A team you are in, with who else is in it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct Team {
    pub name: String,
    pub project: String,
    pub members: Vec<Person>,
}

/// A repo, by its project and its name.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct RepoName {
    pub project: String,
    pub repo: String,
}

/// A repo you chose to see the pull requests of, or with no repo the whole of a project.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct RepoPick {
    pub project: String,
    pub repo: Option<String>,
}

/// A folder Home's list of pull requests was made from, and what was done with it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct Asked {
    /// The codespace's name.
    pub name: String,
    /// Where it is cloned from, when it has a remote. Without any sign-in that was written in it.
    pub remote: Option<String>,
    /// The project its pull requests were asked for in. None when its remote is not on
    /// Azure Repos: it was passed over.
    pub project: Option<String>,
}

/// A work item a pull request is for.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct WorkItemRef {
    pub id: u64,
    pub title: Option<String>,
    /// `Bug`, `Product Backlog Item` and so on.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub state: Option<String>,
}

/// A branch and its pull request, as the codespace shows them: what dova's
/// `status` says. `pr` is None for a branch that has none yet.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PullView {
    /// The branch the folder has checked out. None on a detached HEAD.
    pub branch: Option<String>,
    pub pr: Option<PullRequest>,
    pub work_items: Vec<WorkItemRef>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: u64,
    pub author: Option<String>,
    pub published_at: Option<String>,
    pub text: String,
}

/// What a pull request from a branch would hold: the commits it is ahead
/// of its base by, the newest first.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct PullBefore {
    /// The branch it would go into, such as `origin/main`.
    pub base: String,
    pub commits: Vec<Commit>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, derive(TS), ts(export))]
pub struct Commit {
    pub sha: String,
    pub subject: String,
}
