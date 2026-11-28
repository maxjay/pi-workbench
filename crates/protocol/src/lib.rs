//! Every message the page and wbd send each other. JSON-RPC 2.0, one object
//! per line, in both directions.
//!
//! The page asks:
//!   {"jsonrpc":"2.0","id":1,"method":"health"}
//! wbd answers with the same id, and either a result or an error:
//!   {"jsonrpc":"2.0","id":1,"result":{"kind":"health",...}}
//!   {"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"...","data":{"kind":"notFound"}}}
//! and says things on its own as events:
//!   {"jsonrpc":"2.0","method":"event","params":{"event":"ready","version":"2.0.0"}}
//!
//! These Rust types are the source. `cargo test -p protocol` writes the
//! TypeScript ones into app/ui/src/protocol.

mod codespace;
mod conversation;
mod pulls;
mod review;
mod tickets;

use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

pub use codespace::*;
pub use conversation::*;
pub use pulls::*;
pub use review::*;
pub use tickets::*;

/// What the page can ask.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
#[serde(tag = "method", content = "params")]
#[ts(export)]
pub enum Call {
    /// What wbd is, and what it found beside it.
    #[serde(rename = "health")]
    Health,

    /// The codespaces, the last opened first.
    #[serde(rename = "codespaces.list")]
    CodespacesList,
    /// Opens a folder as a codespace, or opens it again.
    #[serde(rename = "codespaces.open")]
    CodespacesOpen { path: String },
    /// Takes a codespace off the list. The folder is not touched.
    #[serde(rename = "codespaces.forget")]
    CodespacesForget { id: String },
    /// Makes a folder for what you asked and opens it as a codespace. With `repo`, the folder
    /// of one of your clones, a worktree of it is put in at once, on a branch of its own.
    #[serde(rename = "scratch.new")]
    ScratchNew { text: String, repo: Option<String> },
    /// The folders in `dir`, to pick one to open. `~` is your home folder.
    #[serde(rename = "folders.list")]
    FoldersList { dir: String },
    /// The clones in your repos folder, to pick one to put into a codespace.
    #[serde(rename = "repos.list")]
    ReposList,
    /// The repos directly inside a codespace's folder, each with its branch.
    #[serde(rename = "codespace.repos")]
    CodespaceRepos { dir: String },
    /// Puts a worktree of `clone` into the codespace at `dir`, in a folder named after the
    /// clone. Its branch is `branch`. Without one it is the codespace's work name, or the
    /// branch the repos already there are on.
    #[serde(rename = "codespace.add")]
    CodespaceAdd {
        dir: String,
        clone: String,
        branch: Option<String>,
    },

    /// The folders and files directly inside `dir`, for the tree.
    #[serde(rename = "folder.read")]
    FolderRead { dir: String },
    /// Every file under `dir`, relative to it, to find one by name.
    #[serde(rename = "files.list")]
    FilesList { dir: String },
    #[serde(rename = "file.read")]
    FileRead { path: String },
    /// Saves a file. With `expected`, only if the file still holds that text.
    #[serde(rename = "file.write")]
    FileWrite {
        path: String,
        text: String,
        expected: Option<String>,
    },
    /// When each file last changed.
    #[serde(rename = "files.stat")]
    FilesStat { paths: Vec<String> },

    /// Where the repository `dir` is in stands.
    #[serde(rename = "git.status")]
    GitStatus { dir: String },
    /// A file as the last commit has it.
    #[serde(rename = "git.original")]
    GitOriginal { path: String },

    /// The terminals that started in `dir` or under it.
    #[serde(rename = "terminals.list")]
    TerminalsList { dir: String },
    /// Starts your shell in `cwd`.
    #[serde(rename = "terminal.open")]
    TerminalOpen { cwd: String, cols: u16, rows: u16 },
    /// The last of what a terminal printed, to draw it again.
    #[serde(rename = "terminal.read")]
    TerminalRead { id: String },
    /// What you typed. Answered in the order sent.
    #[serde(rename = "terminal.input")]
    TerminalInput { id: String, data: String },
    #[serde(rename = "terminal.resize")]
    TerminalResize { id: String, cols: u16, rows: u16 },
    /// Hangs up on the shell and everything it started.
    #[serde(rename = "terminal.close")]
    TerminalClose { id: String },

    /// The conversations in a folder, the latest first.
    #[serde(rename = "conversations.list")]
    ConversationsList { cwd: String },
    /// Starts a conversation with an agent in a folder, with what you wrote.
    #[serde(rename = "conversation.start")]
    ConversationStart {
        agent: Agent,
        cwd: String,
        text: String,
        model: Option<String>,
        effort: Option<String>,
        /// What the agent is told before anything you write, and again each
        /// time it starts. A pull request's session gives the pull request here.
        brief: Option<String>,
    },
    /// Picks a conversation's model and effort. None leaves the agent's own.
    #[serde(rename = "conversation.set")]
    ConversationSet {
        id: String,
        model: Option<String>,
        effort: Option<String>,
    },
    /// What an agent offers: its models, their effort levels, whether it is signed in.
    #[serde(rename = "agent.offer")]
    AgentOffer { agent: Agent },
    /// A whole conversation, running or saved.
    #[serde(rename = "conversation.open")]
    ConversationOpen { id: String },
    /// Says something in a conversation. Starts the agent again if it isn't running.
    #[serde(rename = "conversation.send")]
    ConversationSend { id: String, text: String },
    /// Stops what the agent is doing now.
    #[serde(rename = "conversation.stop")]
    ConversationStop { id: String },
    /// Answers what the agent asked: one of its options, or what you wrote.
    #[serde(rename = "conversation.answer")]
    ConversationAnswer {
        id: String,
        ask: String,
        answer: Option<String>,
    },

    /// The pull requests you opened, in every project your codespaces are in.
    /// With `quick`, as Azure DevOps' own list has them, from one request:
    /// without a check and threads, which take requests for each one.
    #[serde(rename = "pulls.list")]
    PullsList {
        #[serde(default)]
        quick: bool,
    },
    /// The open pull requests of other people that you chose to see: the ones
    /// in these repos and projects, and the ones opened by these people, given
    /// by their accounts. With `both`, and with repos and people both given,
    /// only the ones by one of the people in one of the repos. Nothing is
    /// asked for that you did not choose. They come without a check and
    /// threads, and each says whether you or a team of yours is a reviewer.
    #[serde(rename = "pulls.chosen")]
    PullsChosen {
        people: Vec<String>,
        repos: Vec<RepoPick>,
        #[serde(default)]
        both: bool,
    },
    /// The teams you are in, each with who else is in it: the people whose pull
    /// requests you most likely want to see.
    #[serde(rename = "pulls.teams")]
    PullsTeams,
    /// The people, repos and projects of your organizations that have `text` in
    /// their name. A few of each: an organization can have thousands.
    #[serde(rename = "pulls.find")]
    PullsFind { text: String },
    /// A folder's branch and its pull request. With `pr`, that pull request
    /// whatever branch the folder is on.
    #[serde(rename = "pull.status")]
    PullStatus {
        dir: String,
        #[ts(type = "number | null")]
        pr: Option<u64>,
    },
    /// A pull request to review: its votes, its threads, and which files it
    /// changes. What changed in a file comes with it only once `pull.files`
    /// asked for that file, so opening costs the same however large it is.
    #[serde(rename = "pull.open")]
    PullOpen {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
    },
    /// Stops keeping an opened pull request up to date.
    #[serde(rename = "pull.close")]
    PullClose { subscription: String },
    /// What changed in some of a pull request's files.
    #[serde(rename = "pull.files")]
    PullFiles {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        paths: Vec<String>,
    },
    /// One changed file's diff with every line of the file, not only the changes.
    #[serde(rename = "pull.diff")]
    PullDiff {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        path: String,
    },
    /// Starts a thread: on lines of a file, or on the whole pull request.
    #[serde(rename = "pull.comment")]
    PullComment {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        text: String,
        place: Option<Place>,
    },
    /// Your vote. See `Reviewer.vote` for the numbers.
    #[serde(rename = "pull.vote")]
    PullVote {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        vote: i8,
    },
    /// Changes a pull request's title, its description, or both. What is left out stays as it is.
    #[serde(rename = "pull.edit")]
    PullEdit {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        title: Option<String>,
        description: Option<String>,
    },
    /// A pull request's description as it was written: its pictures are the links they are.
    #[serde(rename = "pull.description")]
    PullDescription {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
    },
    /// Keeps a picture in a file, so a description can name it and dova can send it.
    /// Answers with the file's path.
    #[serde(rename = "pull.picture")]
    PullPicture {
        /// What the file was called. Only its ending is kept.
        name: String,
        /// The picture, in base64.
        data: String,
    },
    /// Completes, abandons or reopens a pull request, or moves it in or out of draft.
    #[serde(rename = "pull.set")]
    PullSet {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        to: PullTo,
    },
    /// The pipeline runs on a pull request's branch, the newest first.
    #[serde(rename = "pull.checks")]
    PullChecks {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
    },
    /// A run's jobs and their steps.
    #[serde(rename = "pull.run")]
    PullRun {
        dir: String,
        #[ts(type = "number")]
        run: u64,
    },
    /// What one step of a run printed.
    #[serde(rename = "pull.steplog")]
    PullStepLog {
        dir: String,
        #[ts(type = "number")]
        run: u64,
        #[ts(type = "number")]
        log: u64,
    },
    /// Runs a run's failed jobs again.
    #[serde(rename = "pull.rerun")]
    PullRerun {
        dir: String,
        #[ts(type = "number")]
        run: u64,
    },
    /// Your tickets that are not finished. With `words`, every ticket whose title has them.
    #[serde(rename = "tickets.list")]
    TicketsList { words: String },
    /// A ticket, with what it is linked to and the states it can move to.
    #[serde(rename = "ticket.open")]
    TicketOpen {
        dir: String,
        #[ts(type = "number")]
        id: u64,
    },
    /// Moves a ticket to a state, or assigns it to you (`mine`) or to nobody.
    #[serde(rename = "ticket.set")]
    TicketSet {
        dir: String,
        #[ts(type = "number")]
        id: u64,
        state: Option<String>,
        mine: Option<bool>,
    },
    /// Changes a ticket's title, parts of its text, or both.
    #[serde(rename = "ticket.edit")]
    TicketEdit {
        dir: String,
        #[ts(type = "number")]
        id: u64,
        title: Option<String>,
        parts: Vec<PartEdit>,
    },
    /// Sets one field of a ticket, by Azure DevOps' own name for it. With no value, the field is emptied.
    #[serde(rename = "ticket.field")]
    TicketField {
        dir: String,
        #[ts(type = "number")]
        id: u64,
        field: String,
        value: Option<String>,
    },
    /// Files a ticket under another one, of the type that goes under it.
    #[serde(rename = "ticket.child")]
    TicketChild {
        dir: String,
        #[ts(type = "number")]
        id: u64,
        title: String,
    },
    /// Takes a ticket out from under another one. Neither is deleted.
    #[serde(rename = "ticket.unlink")]
    TicketUnlink {
        dir: String,
        #[ts(type = "number")]
        id: u64,
        #[ts(type = "number")]
        child: u64,
    },
    /// Ticks a ticket off, or takes the tick back.
    #[serde(rename = "ticket.done")]
    TicketDone {
        dir: String,
        #[ts(type = "number")]
        id: u64,
        done: bool,
    },
    /// Says something in a ticket's discussion.
    #[serde(rename = "ticket.comment")]
    TicketComment {
        dir: String,
        #[ts(type = "number")]
        id: u64,
        text: String,
    },
    /// Files a ticket of a type, such as `Bug` or `Task`, in the folder's project.
    #[serde(rename = "ticket.create")]
    TicketCreate {
        dir: String,
        title: String,
        kind: String,
        /// The team whose area and sprint it goes in. With none, the one dova remembers for the folder.
        team: Option<String>,
    },
    /// Starts work on a ticket in a folder: a new branch from the repo's
    /// main one, linked to the ticket, and the ticket assigned to you.
    #[serde(rename = "ticket.start")]
    TicketStart {
        dir: String,
        #[ts(type = "number")]
        id: u64,
    },
    /// What to tell the agent about a ticket. It works in the folder asked from.
    #[serde(rename = "ticket.session")]
    TicketSession {
        dir: String,
        #[ts(type = "number")]
        id: u64,
    },
    /// Where the agent's folder for a pull request is, or will be, in the workbench's own
    /// folder: a separate checkout of its branch when a clone of its repo is here, or else
    /// a folder with nothing in it. Asking makes nothing.
    #[serde(rename = "pull.place")]
    PullPlace {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
    },
    /// Removes the checkouts of pull requests that were completed or
    /// abandoned. One that holds work that was not committed or not pushed
    /// is kept.
    #[serde(rename = "pulls.sweep")]
    PullsSweep,
    /// The folder your clones are in and the workbench's own, and what is there.
    #[serde(rename = "settings.get")]
    SettingsGet,
    /// Changes those two folders, and the Azure DevOps organizations that are asked: their
    /// names, with commas or spaces between them. A folder left empty goes back to the usual
    /// one. With no organizations, they are the ones your clones are from.
    #[serde(rename = "settings.set")]
    SettingsSet {
        repos: String,
        own: String,
        #[serde(default)]
        organizations: String,
    },
    /// Makes the agent's folder for a pull request, if it is not there: a separate
    /// checkout of its branch, made from the repo's clone. With no clone here, `clone`
    /// clones the repo into your repos folder first; without it the folder holds nothing
    /// and the agent reads the pull request through dova. Answers with the folder and what
    /// to tell the agent.
    #[serde(rename = "pull.session")]
    PullSession {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        #[serde(default)]
        clone: bool,
    },
    /// Answers a thread, and resolves it too with `resolve`.
    #[serde(rename = "pull.reply")]
    PullReply {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        #[ts(type = "number")]
        thread: u64,
        text: String,
        resolve: bool,
    },
    /// Sets a thread's status without saying anything: `resolved`, or `active` to open it again.
    #[serde(rename = "pull.resolve")]
    PullResolve {
        dir: String,
        #[ts(type = "number")]
        pr: u64,
        #[ts(type = "number")]
        thread: u64,
        status: String,
    },
    /// What a pull request from a folder's branch would hold.
    #[serde(rename = "pull.before")]
    PullBefore { dir: String },
    /// Opens a pull request from a folder's branch, with the work items linked to it.
    #[serde(rename = "pull.create")]
    PullCreate {
        dir: String,
        title: String,
        body: String,
        draft: bool,
    },
    /// Links work items to a folder's branch, so its pull request carries them.
    #[serde(rename = "pull.link")]
    PullLink {
        dir: String,
        #[ts(type = "Array<number>")]
        ids: Vec<u64>,
    },
    /// What wbd wrote to its log file after byte `after`, the `end` an earlier answer gave,
    /// and what runs now. 0 asks for the end of the file.
    #[serde(rename = "log.read")]
    LogRead {
        #[ts(type = "number")]
        after: u64,
    },
}

/// A call, with the id its answer will carry.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub call: Call,
}

/// What wbd answers. `kind` says which, so the page can check it got the
/// answer it asked for.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum Answer {
    /// The call did what it was asked and has nothing to say.
    Done,
    Health(Health),
    Codespaces {
        list: Vec<CodespaceView>,
    },
    Codespace(CodespaceView),
    Folders {
        /// The folder listed, with `~` resolved.
        dir: String,
        folders: Vec<Folder>,
    },
    /// What one folder holds, as names, each list sorted without regard to case.
    Entries {
        folders: Vec<String>,
        files: Vec<String>,
    },
    Files {
        files: Vec<String>,
        /// True when there were more files than are listed.
        truncated: bool,
    },
    File(FileView),
    Saved {
        /// When the saved file last changed, in milliseconds since 1970.
        #[ts(type = "number")]
        modified: u64,
    },
    Stat {
        /// One per path asked, in order. 0 for a file that is gone.
        #[ts(type = "Array<number>")]
        modified: Vec<u64>,
    },
    Git {
        /// None outside git.
        status: Option<GitStatus>,
    },
    Original {
        /// None when the file isn't in the last commit, or isn't text.
        text: Option<String>,
    },
    Terminals {
        list: Vec<Terminal>,
    },
    Terminal(Terminal),
    /// What a terminal printed lately.
    Printed {
        text: String,
    },
    Conversations {
        list: Vec<Conversation>,
    },
    Conversation(ConversationView),
    Offer(Offer),
    Pulls {
        rows: Vec<PullRow>,
        /// Every folder that was looked at, so an empty list can say why it is empty.
        asked: Vec<Asked>,
        /// Every project whose pull requests were asked for: the ones of the folders, and the
        /// others in their organizations that have a pull request of yours.
        searched: Vec<String>,
    },
    Teams {
        teams: Vec<Team>,
    },
    Found {
        people: Vec<Person>,
        repos: Vec<RepoName>,
        projects: Vec<String>,
    },
    Pull(PullView),
    Before(PullBefore),
    Created(PullRequest),
    /// An opened pull request. It is kept up to date until `pull.close`: each change comes
    /// as a `review` event with the same subscription.
    Review {
        subscription: String,
        review: Review,
    },
    /// What changed in the files of a pull request that were asked for.
    Changed {
        files: Vec<ChangedFile>,
    },
    FileDiff {
        lines: Vec<DiffLine>,
    },
    Checks {
        runs: Vec<CheckRun>,
    },
    Run {
        steps: Vec<Step>,
        /// What the pipeline itself said went wrong, outside any step.
        errors: Vec<String>,
    },
    Session {
        /// The folder the agent works in.
        cwd: String,
        brief: String,
    },
    Place {
        cwd: String,
        /// True when the folder is, or will be, a checkout: a clone of the repo is here.
        checkout: bool,
    },
    Settings(Settings),
    Tickets {
        rows: Vec<TicketRow>,
    },
    Ticket(Ticket),
    /// The ticket that was filed.
    Filed {
        #[ts(type = "number")]
        id: u64,
    },
    /// Work was started on a ticket, on this branch.
    Started {
        branch: String,
    },
    Log {
        /// What was written to the log file since `after`: whole lines.
        text: String,
        /// Where the file ends now: what to give as `after` the next time.
        #[ts(type = "number")]
        end: u64,
        /// What runs now and has for more than a moment, the longest first.
        running: Vec<LogRunning>,
        /// Where the file is.
        file: String,
    },
}

/// Something wbd started that has not ended: a call from the page, something asked of dova,
/// or a command.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogRunning {
    /// `page`, `dova`, `git`, `run` or `wbd`.
    pub who: String,
    /// The call or the command, with what it was given.
    pub what: String,
    /// The folder it is about.
    pub place: Option<String>,
    /// How long it has run, in milliseconds.
    #[ts(type = "number")]
    pub ms: u64,
}

/// wbd, and the programs it works with. A program that isn't found has no version.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Health {
    /// wbd's own version.
    pub version: String,
    /// The WSL distro wbd runs in, if it runs in one.
    pub distro: Option<String>,
    pub pi: Option<String>,
    pub claude: Option<String>,
    pub dova: Option<String>,
}

/// What wbd says without being asked.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
#[serde(tag = "event", rename_all = "camelCase")]
#[ts(export)]
pub enum Event {
    /// Sent once, first: wbd is up and reading.
    Ready { version: String },
    /// What a terminal just printed.
    Terminal { id: String, data: String },
    /// Every terminal, whenever one opens, closes, or starts or finishes running something.
    Terminals { list: Vec<Terminal> },
    /// What changed in a conversation.
    Conversation { id: String, changes: Vec<Change> },
    /// A codespace was named, or got a repo: the list is to be asked for again.
    Codespaces,
    /// An opened pull request changed. `sections` names the parts of it that did, in dova's
    /// words: `details`, `reviewers`, `discussion`, `checks`, `statuses`, `labels`,
    /// `workItems`, `files`.
    Review {
        subscription: String,
        review: Box<Review>,
        sections: Vec<String>,
    },
    /// An opened pull request is no longer kept up to date. Open it again.
    ReviewGone { subscription: String },
}

/// Why a call wasn't answered: a JSON-RPC error.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct Failure {
    pub code: i32,
    pub message: String,
    pub data: FailureData,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct FailureData {
    pub kind: FailureKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FailureKind {
    /// The line wasn't a call wbd knows.
    BadRequest,
    /// The thing asked about isn't there.
    NotFound,
    /// Reading or writing failed.
    Io,
    /// A save was refused: the file changed since the editor read it.
    Conflict,
    /// The agent couldn't be started, or refused.
    Agent,
    /// dova has no sign-in to Azure DevOps.
    NotSignedIn,
    /// dova failed some other way.
    Dova,
}

impl Failure {
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        let code = match kind {
            FailureKind::BadRequest => -32600,
            FailureKind::NotFound
            | FailureKind::Io
            | FailureKind::Conflict
            | FailureKind::Agent
            | FailureKind::NotSignedIn
            | FailureKind::Dova => -32000,
        };
        Self {
            code,
            message: message.into(),
            data: FailureData { kind },
        }
    }
}

/// The line that answers call `id`.
pub fn reply(id: u64, answer: &Answer) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": answer }).to_string()
}

/// The line that refuses call `id`, or a line that had no id wbd could read.
pub fn failed(id: Option<u64>, failure: &Failure) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": failure }).to_string()
}

/// The line that carries an event.
pub fn event(event: &Event) -> String {
    json!({ "jsonrpc": "2.0", "method": "event", "params": event }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_read_with_or_without_the_envelope() {
        let full: Request =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":7,"method":"health"}"#).unwrap();
        assert_eq!((full.id, full.call), (7, Call::Health));
        let bare: Request = serde_json::from_str(r#"{"id":8,"method":"health"}"#).unwrap();
        assert_eq!(bare.id, 8);
    }

    #[test]
    fn an_unknown_method_is_not_a_call() {
        assert!(serde_json::from_str::<Request>(r#"{"id":1,"method":"nope"}"#).is_err());
    }

    #[test]
    fn the_lines_wbd_writes() {
        let health = Health {
            version: "2.0.0".into(),
            distro: Some("Ubuntu".into()),
            pi: Some("1.5.2".into()),
            claude: None,
            dova: Some("0.4.2".into()),
        };
        assert_eq!(
            reply(3, &Answer::Health(health)),
            r#"{"id":3,"jsonrpc":"2.0","result":{"claude":null,"distro":"Ubuntu","dova":"0.4.2","kind":"health","pi":"1.5.2","version":"2.0.0"}}"#
        );
        assert_eq!(
            failed(None, &Failure::new(FailureKind::BadRequest, "not JSON")),
            r#"{"error":{"code":-32600,"data":{"kind":"badRequest"},"message":"not JSON"},"id":null,"jsonrpc":"2.0"}"#
        );
        assert_eq!(
            event(&Event::Ready {
                version: "2.0.0".into()
            }),
            r#"{"jsonrpc":"2.0","method":"event","params":{"event":"ready","version":"2.0.0"}}"#
        );
    }
}
