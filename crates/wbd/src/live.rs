//! Pull requests kept up to date by dova. `pr.open` subscribes to Azure DevOps' own live
//! updates and answers with the whole pull request. After that, each `pr.changed` carries the
//! parts that changed, which take the place of the ones held here, and the page is told.
//! Nothing is asked again on a timer: what changes is said by Azure DevOps.

use std::collections::HashMap;
use std::sync::Mutex;

use protocol::{
    ChangedFile, Comment, Event, FileChange, Place, PullRequest, Review, Reviewer, Thread,
    WorkItemRef,
};
use serde_json::{Map, Value, json};

use crate::dova::Dova;
use crate::error::Error;
use crate::review::Reviews;

#[derive(Default)]
pub struct Live {
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// Each opened pull request, by dova's subscription. dova numbers them from one in each
    /// process, so the page is given a name of its own for each: see [`View::id`].
    views: HashMap<String, View>,
    /// What dova said about a subscription before its opening was done here: it can say a change
    /// the moment it has answered. Kept only while something is being opened.
    early: HashMap<String, Early>,
    /// How many pull requests are being opened.
    opening: usize,
    /// How many times dova has stopped.
    ended: u64,
}

#[derive(Default)]
struct Early {
    changes: Map<String, Value>,
    /// dova stopped keeping it up to date.
    gone: bool,
}

struct View {
    /// What the page calls it: dova's subscription and which dova it is of.
    id: String,
    dir: String,
    pr: u64,
    /// The pull request as dova last said it, by its parts.
    snapshot: Value,
    /// Who you are to its organization, to know your vote.
    me: Option<String>,
}

impl Live {
    /// Opens a pull request: it is kept up to date until it is closed. Gives the name the page
    /// knows it by, and the pull request.
    pub async fn open(
        &self,
        dova: &Dova,
        reviews: &Reviews,
        dir: &str,
        pr: u64,
    ) -> Result<(String, Review), Error> {
        // dova can stop while it is asked. What it answered then is of no use: it is asked again.
        for _ in 0..2 {
            let ended = {
                let mut held = self.held.lock().expect("not poisoned");
                held.opening += 1;
                held.ended
            };
            let (opened, me) = tokio::join!(
                // Each picture is put where its link is: the link loads only signed in.
                dova.call("pr.open", dir, json!({ "id": pr, "inlineImages": true })),
                reviews.me(dova, dir)
            );
            let dead = {
                let mut held = self.held.lock().expect("not poisoned");
                held.opening -= 1;
                let mut opened = match opened {
                    Ok(opened) => opened,
                    Err(err) => {
                        held.settle();
                        return Err(err);
                    }
                };
                let subscription = text(&opened["subscription"]);
                let early = held.early.remove(&subscription).unwrap_or_default();
                held.settle();
                if subscription.is_empty() {
                    return Err(Error::Dova(format!(
                        "dova didn't keep pull request {pr} open"
                    )));
                }
                if held.ended == ended && !early.gone {
                    let mut view = View {
                        id: format!("{}-{subscription}", held.ended),
                        dir: dir.to_string(),
                        pr,
                        snapshot: opened["snapshot"].take(),
                        me: me.ok(),
                    };
                    for (part, value) in early.changes {
                        view.snapshot[part] = value;
                    }
                    let made = (view.id.clone(), review(&view.snapshot, view.me.as_deref()));
                    held.views.insert(subscription, view);
                    return Ok(made);
                }
                subscription
            };
            // Closed in case the dova that answered is still there.
            let asked = json!({ "subscription": dead });
            let _ = dova.call("pr.close", dir, asked).await;
        }
        Err(Error::Dova(format!(
            "dova stopped while pull request {pr} was being opened"
        )))
    }

    /// Stops keeping a pull request up to date, by the name the page knows it by.
    pub async fn close(&self, dova: &Dova, id: &str) {
        let found = {
            let mut held = self.held.lock().expect("not poisoned");
            let subscription = held
                .views
                .iter()
                .find(|(_, view)| view.id == id)
                .map(|(subscription, _)| subscription.clone());
            subscription.and_then(|subscription| held.views.remove_entry(&subscription))
        };
        if let Some((subscription, view)) = found {
            let asked = json!({ "subscription": subscription });
            let _ = dova.call("pr.close", &view.dir, asked).await;
        }
    }

    /// The pull request as it is now, if it is open.
    pub fn latest(&self, dir: &str, pr: u64) -> Option<Review> {
        let held = self.held.lock().expect("not poisoned");
        let view = held
            .views
            .values()
            .find(|view| view.dir == dir && view.pr == pr)?;
        Some(review(&view.snapshot, view.me.as_deref()))
    }

    /// What the page is told about something dova said unasked.
    pub fn heard(&self, note: &Value) -> Vec<Event> {
        let mut held = self.held.lock().expect("not poisoned");
        let opening = held.opening > 0;
        let Held {
            views,
            early,
            ended,
            ..
        } = &mut *held;
        let params = &note["params"];
        let subscription = params["subscription"].as_str().unwrap_or_default();
        match note["method"].as_str() {
            Some("pr.changed") => {
                let changes = params["changes"].as_object().into_iter().flatten();
                let Some(view) = views.get_mut(subscription) else {
                    if opening {
                        let kept = early.entry(subscription.to_string()).or_default();
                        kept.changes
                            .extend(changes.map(|(part, value)| (part.clone(), value.clone())));
                    }
                    return Vec::new();
                };
                let mut sections = Vec::new();
                for (part, value) in changes {
                    view.snapshot[part] = value.clone();
                    sections.push(part.clone());
                }
                if sections.is_empty() {
                    return Vec::new();
                }
                vec![Event::Review {
                    subscription: view.id.clone(),
                    review: Box::new(review(&view.snapshot, view.me.as_deref())),
                    sections,
                }]
            }
            Some("pr.disconnected") => match views.remove(subscription) {
                Some(view) => vec![gone(&view.id)],
                None => {
                    if opening {
                        early.entry(subscription.to_string()).or_default().gone = true;
                    }
                    Vec::new()
                }
            },
            // Everything dova kept live went with it.
            Some("dova.ended") => {
                *ended += 1;
                early.clear();
                views.drain().map(|(_, view)| gone(&view.id)).collect()
            }
            _ => Vec::new(),
        }
    }
}

impl Held {
    /// With nothing being opened, nothing said early is waited for.
    fn settle(&mut self) {
        if self.opening == 0 {
            self.early.clear();
        }
    }
}

fn gone(subscription: &str) -> Event {
    Event::ReviewGone {
        subscription: subscription.to_string(),
    }
}

/// A pull request as the tab shows it, from dova's snapshot of it.
fn review(snapshot: &Value, me: Option<&str>) -> Review {
    let details = &snapshot["details"];
    let iteration = &snapshot["files"]["iteration"];
    let reviewers = list(&snapshot["reviewers"]);
    let vote = reviewers
        .iter()
        .find(|reviewer| {
            me.zip(reviewer["id"].as_str())
                .is_some_and(|(me, id)| me.eq_ignore_ascii_case(id))
        })
        .map_or(0, vote_of);
    Review {
        pr: PullRequest {
            id: details["id"].as_u64().unwrap_or_default(),
            title: text(&details["title"]),
            status: details["status"].as_str().unwrap_or("unknown").to_string(),
            is_draft: details["isDraft"].as_bool() == Some(true),
            source_branch: text(&details["sourceBranch"]),
            target_branch: text(&details["targetBranch"]),
            project: text(&details["project"]),
            repo: text(&details["repo"]),
            url: text(&details["url"]),
        },
        author: text(&details["author"]),
        description: text(&details["description"]),
        merge: details["mergeStatus"].as_str().map(str::to_string),
        reviewers: reviewers
            .iter()
            .map(|reviewer| Reviewer {
                name: text(&reviewer["name"]),
                vote: vote_of(reviewer),
                required: reviewer["required"].as_bool() == Some(true),
            })
            .collect(),
        vote,
        work_items: list(&snapshot["workItems"])
            .iter()
            .filter_map(|item| {
                Some(WorkItemRef {
                    id: item["id"].as_u64()?,
                    title: item["title"].as_str().map(str::to_string),
                    kind: item["type"].as_str().map(str::to_string),
                    state: item["state"].as_str().map(str::to_string),
                })
            })
            .collect(),
        threads: list(&snapshot["discussion"])
            .iter()
            .filter_map(thread)
            .collect(),
        files: list(&snapshot["files"]["entries"])
            .iter()
            .map(file)
            .collect(),
        base: text(&iteration["base"]),
        head: text(&iteration["head"]),
    }
}

/// A thread people wrote in. None for one with nothing but what Azure DevOps said itself.
fn thread(raw: &Value) -> Option<Thread> {
    let comments: Vec<Comment> = list(&raw["comments"])
        .iter()
        .filter(|comment| comment["kind"].as_str() != Some("system"))
        .map(|comment| Comment {
            id: comment["id"].as_u64().unwrap_or_default(),
            author: comment["author"].as_str().map(str::to_string),
            published_at: comment["publishedAt"].as_str().map(str::to_string),
            text: text(&comment["text"]),
        })
        .collect();
    if comments.is_empty() {
        return None;
    }
    let at = &raw["location"];
    let line = |key: &str| at[key].as_u64().map(|line| line as u32);
    Some(Thread {
        id: raw["id"].as_u64()?,
        // A thread with no status is a plain comment: there is nothing to resolve.
        status: raw["status"]
            .as_str()
            .filter(|status| *status != "unknown")
            .unwrap_or("closed")
            .to_string(),
        unresolved: raw["unresolved"].as_bool() == Some(true),
        place: at["file"].as_str().map(|file| Place {
            file: file.trim_start_matches('/').to_string(),
            from: line("line"),
            line: line("endLine").or(line("line")),
            old: at["side"].as_str() == Some("old"),
            outdated: at["outdated"].as_bool() == Some(true),
        }),
        comments,
    })
}

/// A changed file by its name alone: what changed in it is asked for with `pull.files`.
fn file(raw: &Value) -> ChangedFile {
    let path = |key: &str| {
        raw[key]
            .as_str()
            .map(|p| p.trim_start_matches('/').to_string())
    };
    let change = match raw["change"].as_str() {
        Some("added") => FileChange::Added,
        Some("deleted") => FileChange::Deleted,
        Some("renamed") => FileChange::Renamed,
        _ => FileChange::Edited,
    };
    ChangedFile {
        path: path("path").unwrap_or_default(),
        // Only a file that moved has a path it moved from.
        old_path: path("oldPath").filter(|_| change == FileChange::Renamed),
        change,
        added: 0,
        removed: 0,
        mark: String::new(),
        binary: false,
        large: false,
        lines: Vec::new(),
        loaded: false,
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn vote_of(reviewer: &Value) -> i8 {
    reviewer["vote"].as_i64().unwrap_or_default() as i8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// dova's snapshot of pull request 9 in the test organization, cut down.
    fn snapshot() -> Value {
        json!({
            "details": { "id": 9, "title": "Every shape of change", "status": "active", "isDraft": false,
                "author": "Max Jay", "description": "For testing", "sourceBranch": "feature/diff-shapes",
                "targetBranch": "main", "project": "Storefront", "repo": "Storefront",
                "url": "https://dev.azure.com/o/Storefront/_git/Storefront/pullrequest/9", "mergeStatus": "succeeded" },
            "reviewers": [{ "id": "ABC", "name": "Max Jay", "vote": 10, "required": false }],
            "discussion": [
                { "id": 24, "status": "active", "unresolved": true,
                  "location": { "file": "/src/numbers.txt", "line": 16, "endLine": 17, "side": "new", "outdated": false },
                  "comments": [{ "id": 1, "author": "Max Jay", "publishedAt": "2026-11-19T02:00:57Z", "text": "Why a half?", "kind": "text" }] },
                { "id": 25, "status": "fixed", "unresolved": false,
                  "location": { "file": "/src/numbers.txt", "line": null, "endLine": null, "side": "new", "outdated": true },
                  "comments": [{ "id": 1, "author": "Max Jay", "text": "Gone", "kind": "text" }] },
                { "id": 26, "status": "active", "unresolved": true, "location": null,
                  "comments": [{ "id": 1, "author": "Max Jay", "text": "On all of it", "kind": "text" }] },
                { "id": 27, "status": null, "unresolved": false, "location": null,
                  "comments": [{ "id": 1, "text": "Max Jay pushed", "kind": "system" }] }
            ],
            "workItems": [{ "id": 3, "title": "A ticket", "type": "Task", "state": "Doing" }],
            "files": { "iteration": { "id": 16, "base": "106b7f9", "head": "1739fbc" },
                "entries": [
                    { "path": "/docs/doomed.md", "oldPath": "/docs/doomed.md", "change": "deleted" },
                    { "path": "/src/new-name.txt", "oldPath": "/src/old-name.txt", "change": "renamed" }
                ] }
        })
    }

    #[test]
    fn reads_dovas_snapshot() {
        let made = review(&snapshot(), Some("abc"));
        assert_eq!(made.pr.title, "Every shape of change");
        assert_eq!(made.pr.source_branch, "feature/diff-shapes");
        assert_eq!(made.vote, 10);
        assert_eq!(made.work_items[0].kind.as_deref(), Some("Task"));
        assert_eq!(
            (made.base.as_str(), made.head.as_str()),
            ("106b7f9", "1739fbc")
        );

        // Threads keep where they are, without the slash, and lose what only Azure DevOps said.
        assert_eq!(made.threads.len(), 3);
        let on = made.threads[0].place.as_ref().unwrap();
        assert_eq!(
            (on.file.as_str(), on.from, on.line, on.old),
            ("src/numbers.txt", Some(16), Some(17), false)
        );
        let gone = made.threads[1].place.as_ref().unwrap();
        assert!(gone.outdated && gone.from.is_none() && gone.line.is_none());
        assert!(made.threads[2].place.is_none());

        assert_eq!(made.files[0].path, "docs/doomed.md");
        assert_eq!(made.files[0].old_path, None);
        assert_eq!(made.files[1].old_path.as_deref(), Some("src/old-name.txt"));
        assert!(made.files.iter().all(|file| !file.loaded));

        // Not knowing who you are, your vote is none.
        assert_eq!(review(&snapshot(), None).vote, 0);
    }

    fn opened(live: &Live) {
        live.held.lock().unwrap().views.insert(
            "s1".into(),
            View {
                id: "0-s1".into(),
                dir: "/code".into(),
                pr: 9,
                snapshot: snapshot(),
                me: None,
            },
        );
    }

    #[test]
    fn a_change_takes_the_place_of_its_parts_and_is_told() {
        let live = Live::default();
        opened(&live);
        let note = json!({ "method": "pr.changed", "params": { "subscription": "s1",
            "changes": { "details": { "id": 9, "title": "Renamed", "status": "active" } } } });
        let told = live.heard(&note);
        let [
            Event::Review {
                subscription,
                review,
                sections,
            },
        ] = told.as_slice()
        else {
            panic!("one review event: {told:?}");
        };
        // The page is told by the view's own name, not dova's.
        assert_eq!(
            (subscription.as_str(), sections.as_slice()),
            ("0-s1", ["details".to_string()].as_slice())
        );
        assert_eq!(review.pr.title, "Renamed");
        // What did not change is as it was.
        assert_eq!(review.threads.len(), 3);
        assert_eq!(live.latest("/code", 9).unwrap().pr.title, "Renamed");

        // One with nothing in it is not told.
        let empty =
            json!({ "method": "pr.changed", "params": { "subscription": "s1", "changes": null } });
        assert!(live.heard(&empty).is_empty());
    }

    #[test]
    fn what_comes_before_a_view_is_kept_only_while_one_is_being_opened() {
        let live = Live::default();
        let early = json!({ "method": "pr.changed", "params": { "subscription": "s1",
            "changes": { "details": { "id": 9, "title": "Early" } } } });
        // Nothing is being opened: it belongs to no view, and is not kept.
        assert!(live.heard(&early).is_empty());
        assert!(live.held.lock().unwrap().early.is_empty());

        live.held.lock().unwrap().opening = 1;
        assert!(live.heard(&early).is_empty());
        let gone = json!({ "method": "pr.disconnected", "params": { "subscription": "s2" } });
        assert!(live.heard(&gone).is_empty());
        let mut held = live.held.lock().unwrap();
        assert_eq!(held.early["s1"].changes["details"]["title"], "Early");
        assert!(held.early["s2"].gone);

        // The last opening done, nothing early is kept any more.
        held.opening = 0;
        held.settle();
        assert!(held.early.is_empty());
    }

    #[test]
    fn a_view_that_ends_is_told_gone() {
        let live = Live::default();
        opened(&live);
        let ended = json!({ "method": "pr.disconnected", "params": { "subscription": "s1" } });
        assert!(
            matches!(live.heard(&ended).as_slice(), [Event::ReviewGone { subscription }] if subscription == "0-s1")
        );
        assert!(live.latest("/code", 9).is_none());

        // When dova stops, every view goes, and the next dova's are named apart.
        opened(&live);
        let stopped = json!({ "method": "dova.ended" });
        assert!(matches!(
            live.heard(&stopped).as_slice(),
            [Event::ReviewGone { .. }]
        ));
        assert!(live.heard(&stopped).is_empty());
        assert_eq!(live.held.lock().unwrap().ended, 2);
    }
}
