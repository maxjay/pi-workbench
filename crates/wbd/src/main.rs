//! wbd: the workbench's daemon inside WSL, next to the code and the agents. It runs on its
//! own (see `daemon`), and pages connect to it over a WebSocket (see `pages`): JSON-RPC, one
//! object per message.

mod agent;
mod codespaces;
mod conversations;
mod daemon;
mod dova;
mod error;
mod files;
mod fold;
mod git;
mod health;
mod live;
mod log;
mod pages;
mod places;
mod pulls;
mod repos;
mod review;
mod terminals;
mod tickets;
mod watch;
mod wb;

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use codespaces::Codespaces;
use conversations::Conversations;
use error::Error;
use log::LogKind;
use protocol::{Answer, Call, CodespaceView, Event, Failure, FailureKind, Request};
use terminals::Terminals;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What wbd keeps between calls.
struct Ctx {
    /// What wbd says on its own, for every page.
    out: mpsc::UnboundedSender<String>,
    /// Where wbd keeps its own files.
    data: PathBuf,
    codespaces: Arc<Codespaces>,
    places: Arc<places::Places>,
    terminals: Terminals,
    conversations: Conversations,
    dova: dova::Dova,
    pulls: pulls::Pulls,
    reviews: review::Reviews,
    /// The pull requests dova keeps up to date.
    live: live::Live,
    forms: tickets::Forms,
    watch: watch::Watch,
}

const USAGE: &str =
    "wbd start            start the workbench daemon unless it runs, and print how to reach it
wbd start --hold     the same, then stay until input closes, keeping WSL up
wbd stop             stop the daemon, and every agent and terminal it runs
wbd serve            be the daemon, here
wbd --version";

fn main() -> ExitCode {
    // Under the name `wb` it is the command an agent runs, not the workbench's own process.
    let args: Vec<String> = std::env::args().collect();
    let named = args.first().map(|name| repos::name_of(Path::new(name)));
    if named.as_deref() == Some("wb") {
        return wb::client(&args[1..]);
    }
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    match rest.as_slice() {
        ["--version"] => {
            println!("{VERSION}");
            ExitCode::SUCCESS
        }
        ["serve"] => serve(data_dir()),
        ["start"] => daemon::start(&data_dir(), false),
        ["start", "--hold"] => daemon::start(&data_dir(), true),
        ["stop"] => daemon::stop(&data_dir()),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// The daemon: answers the pages that connect, until it is told to stop.
#[tokio::main(flavor = "current_thread")]
async fn serve(data: PathBuf) -> ExitCode {
    // A Windows program run from WSL reaches Windows through a socket. The one a session was
    // given goes when the session does; init's lasts as long as WSL. The daemon outlives the
    // session that started it, and so do the agents and shells it starts.
    let interop = Path::new("/run/WSL/1_interop");
    if interop.exists() {
        // Nothing else runs yet that reads the environment.
        unsafe { std::env::set_var("WSL_INTEROP", interop) };
    }
    let _lock = match daemon::lock(&data) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            eprintln!("wbd is running already");
            return ExitCode::FAILURE;
        }
        Err(err) => {
            eprintln!("couldn't take {}: {err}", data.join("wbd.lock").display());
            return ExitCode::FAILURE;
        }
    };
    // A bug that stops one call is written where the Log page shows it.
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::note(LogKind::Wbd, &format!("wbd failed: {info}"));
        before(info);
    }));
    log::open(&data);
    log::note(LogKind::Wbd, &format!("wbd {VERSION} started"));

    // What wbd says on its own goes to every page.
    let (out, events) = mpsc::unbounded_channel::<String>();
    let pages = pages::Pages::default();
    tokio::spawn(pages.clone().tell(events));

    // Where `wb` reaches this wbd. Without it the agents run as before.
    let door = wb::open(&data);
    let (env, socket) = match &door {
        Some(door) => (door.env.clone(), Some(door.socket.clone())),
        None => (Vec::new(), None),
    };
    let codespaces = Arc::new(Codespaces::new(&data));
    let places = Arc::new(places::Places::new(&data));
    let ctx = Arc::new(Ctx {
        out: out.clone(),
        codespaces: codespaces.clone(),
        places: places.clone(),
        terminals: Terminals::new(out.clone()),
        conversations: Conversations::new(&data, out.clone(), env, codespaces, places),
        data: data.clone(),
        dova: dova::Dova::default(),
        pulls: pulls::Pulls::default(),
        reviews: review::Reviews::default(),
        live: live::Live::default(),
        forms: tickets::Forms::default(),
        watch: watch::Watch::start(out.clone()),
    });
    ctx.terminals.start();
    if let Some(door) = door {
        tokio::spawn(wb::serve(door.listener, ctx.clone()));
    }

    // What dova says unasked, a change to a pull request it keeps up to date, goes to the page.
    let (notes, mut heard) = mpsc::unbounded_channel();
    ctx.dova.hear(notes);
    let hearing = ctx.clone();
    tokio::spawn(async move {
        while let Some(note) = heard.recv().await {
            for event in hearing.live.heard(&note) {
                let _ = hearing.out.send(protocol::event(&event));
            }
            // A view dova gave up on is still on its list until it is closed.
            if note["method"] == "pr.disconnected" {
                let closing = hearing.clone();
                let asked = serde_json::json!({ "subscription": note["params"]["subscription"] });
                tokio::spawn(async move {
                    let _ = closing.dova.call("pr.close", "/", asked).await;
                });
            }
        }
    });

    // Nothing is asked of dova unless the page asks: the checkouts of pull requests that ended
    // are removed when you complete or abandon one from here (`pulls.sweep`).

    let listening = async {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let token = daemon::token()?;
        daemon::announce(&data, listener.local_addr()?.port(), &token)?;
        std::io::Result::Ok((listener, Arc::<str>::from(token)))
    };
    let (listener, token) = match listening.await {
        Ok(listening) => listening,
        Err(err) => {
            eprintln!("couldn't listen for pages: {err}");
            return ExitCode::FAILURE;
        }
    };
    let (Ok(mut terminate), Ok(mut interrupt)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        eprintln!("couldn't listen for signals");
        return ExitCode::FAILURE;
    };
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    let page = pages::serve(ctx.clone(), pages.clone(), stream, token.clone());
                    tokio::spawn(page);
                }
            }
            _ = terminate.recv() => break,
            _ = interrupt.recv() => break,
        }
    }

    // Told to stop: end the agents and the shells, then go.
    daemon::withdraw(&data);
    ctx.conversations.shutdown();
    ctx.terminals.shutdown();
    if let Some(socket) = socket {
        let _ = std::fs::remove_file(socket);
    }
    log::note(LogKind::Wbd, "wbd stopped");
    ExitCode::SUCCESS
}

/// Where wbd keeps its own files: `WB_DATA_DIR`, or `workbench` in your data folder.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("WB_DATA_DIR") {
        return dir.into();
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    data.unwrap_or_else(|| ".".into()).join("workbench")
}

/// The line that answers one line from the page.
async fn respond(ctx: &Ctx, line: &str) -> String {
    match serde_json::from_str::<Request>(line) {
        Ok(Request { id, call }) => {
            let running = written(&call);
            match answer(ctx, call).await {
                Ok(answer) => {
                    if let Some(running) = running {
                        running.done();
                    }
                    protocol::reply(id, &answer)
                }
                Err(err) => {
                    let failure: Failure = err.into();
                    if let Some(running) = running {
                        running.failed(&failure.message);
                    }
                    protocol::failed(Some(id), &failure)
                }
            }
        }
        Err(err) => {
            let said = format!("the page sent a line that is not a call: {err}");
            log::note(LogKind::Wbd, &said);
            protocol::failed(
                id_of(line),
                &Failure::new(FailureKind::BadRequest, err.to_string()),
            )
        }
    }
}

/// Writes a call in the log, with what it was given. What you type in a terminal and the
/// reading of the log itself are left out. What the page asks whenever something on disk
/// changes is quiet.
fn written(call: &Call) -> Option<log::Running> {
    let quiet = match call {
        Call::LogRead { .. } | Call::TerminalInput { .. } | Call::TerminalResize { .. } => {
            return None;
        }
        Call::GitStatus { .. }
        | Call::FilesStat { .. }
        | Call::FolderRead { .. }
        | Call::Watch { .. } => true,
        _ => false,
    };
    let said = serde_json::to_value(call).ok()?;
    let params = &said["params"];
    let place = ["dir", "cwd", "path"]
        .into_iter()
        .find(|name| params[name].is_string());
    let given = log::given(params, place.unwrap_or_default());
    let what = format!("{} {given}", said["method"].as_str()?);
    let place = place.and_then(|name| params[name].as_str());
    Some(log::begin(LogKind::Call, what.trim_end(), place, quiet))
}

/// The answer to a call that only does something.
fn done(result: Result<(), Error>) -> Result<Answer, Error> {
    result.map(|()| Answer::Done)
}

async fn answer(ctx: &Ctx, call: Call) -> Result<Answer, Error> {
    Ok(match call {
        Call::Health => Answer::Health(health::check().await),

        Call::CodespacesList => {
            let mut list = Vec::new();
            for codespace in ctx.codespaces.all() {
                list.push(view(codespace));
            }
            Answer::Codespaces { list }
        }
        Call::CodespacesOpen { path } => Answer::Codespace(view(ctx.codespaces.open(&path)?)),
        Call::CodespacesForget { id } => done(ctx.codespaces.forget(&id))?,
        Call::ScratchNew { text, repo } => {
            let under = ctx.places.own().join("codespaces");
            let main = repo
                .as_deref()
                .map(|clone| repos::name_of(Path::new(clone)));
            let codespace = ctx.codespaces.scratch(&under, &text, main.as_deref())?;
            if let Some(clone) = repo {
                let folder = Path::new(&codespace.path);
                let work = codespace.work.clone().unwrap_or_default();
                // A codespace whose repo could not be put in is not left behind.
                if let Err(err) = repos::add(Path::new(&clone), folder, &work).await {
                    let _ = std::fs::remove_dir(folder);
                    ctx.codespaces.forget(&codespace.id)?;
                    return Err(err);
                }
            }
            Answer::Codespace(view(codespace))
        }
        Call::ReposList => {
            let found = ctx.places.found().await;
            let folder = |one: &places::Found| {
                let path = Path::new(&one.path);
                protocol::Folder {
                    name: repos::name_of(path),
                    path: one.path.clone(),
                    branch: codespaces::branch(path),
                }
            };
            Answer::Folders {
                dir: ctx.places.repos().display().to_string(),
                folders: found.iter().map(folder).collect(),
            }
        }
        Call::CodespaceRepos { dir } => Answer::Folders {
            folders: repos::inside(Path::new(&dir)),
            dir,
        },
        Call::CodespaceAdd { dir, clone } => {
            let folder = Path::new(&dir);
            if !repos::takes(folder) {
                return Err(Error::Conflict(
                    "this codespace is a repo itself. A repo is added to one that is not".into(),
                ));
            }
            let work = ctx
                .codespaces
                .at(folder)
                .and_then(|codespace| codespace.work);
            let branch = work.unwrap_or_else(|| repos::branch_for(folder));
            let added = repos::add(Path::new(&clone), folder, &branch).await?;
            ctx.codespaces.took(folder, &added.name)?;
            let _ = ctx.out.send(protocol::event(&Event::Codespaces));
            Answer::Done
        }
        Call::FoldersList { dir } => {
            let (dir, folders) = codespaces::folders(&dir)?;
            Answer::Folders { dir, folders }
        }

        Call::FolderRead { dir } => {
            // A big folder on a slow drive takes a while, so it is read off this thread.
            let reading = tokio::task::spawn_blocking(move || {
                let dir = Path::new(&dir);
                files::entries(dir).map_err(|err| Error::io(dir, err))
            });
            let (folders, files) = reading.await.map_err(|err| Error::Io(err.to_string()))??;
            Answer::Entries { folders, files }
        }
        Call::FilesList { dir } => {
            let (files, truncated) = files::list(Path::new(&dir)).await;
            Answer::Files { files, truncated }
        }
        Call::FileRead { path } => {
            let path = Path::new(&path);
            Answer::File(files::read(path).map_err(|err| Error::io(path, err))?)
        }
        Call::FileWrite {
            path,
            text,
            expected,
        } => {
            let path = Path::new(&path);
            match files::write(path, &text, expected.as_deref()) {
                Ok(modified) => Answer::Saved { modified },
                Err(files::Unsaved::Changed) => {
                    return Err(Error::Conflict(format!(
                        "{} changed since it was opened",
                        path.display()
                    )));
                }
                Err(files::Unsaved::Io(err)) => return Err(Error::io(path, err)),
            }
        }
        Call::FilesStat { paths } => Answer::Stat {
            modified: files::stat(&paths),
        },
        Call::Watch {
            dir,
            repos,
            folders,
            files,
        } => {
            ctx.watch.set(watch::Wanted {
                dir,
                repos,
                folders,
                files,
            });
            Answer::Done
        }

        Call::GitStatus { dir } => Answer::Git {
            status: git::status(Path::new(&dir)).await,
        },
        Call::GitOriginal { path, at } => Answer::Original {
            text: git::original(Path::new(&path), at.as_deref()).await,
        },

        Call::TerminalOpen { cwd, cols, rows } => {
            Answer::Terminal(ctx.terminals.open(Path::new(&cwd), cols, rows)?)
        }
        Call::TerminalRead { id } => Answer::Printed {
            text: ctx.terminals.read(&id)?,
        },
        Call::TerminalInput { id, data } => done(ctx.terminals.input(&id, &data))?,
        Call::TerminalResize { id, cols, rows } => done(ctx.terminals.resize(&id, cols, rows))?,
        Call::TerminalClose { id } => done(ctx.terminals.close(&id))?,

        Call::ConversationsList { cwd } => Answer::Conversations {
            list: ctx.conversations.list(&cwd),
        },
        Call::ConversationStart {
            agent,
            cwd,
            text,
            model,
            effort,
            brief,
            pictures,
        } => {
            let started = ctx
                .conversations
                .start(agent, &cwd, &text, &pictures, model, effort, brief);
            Answer::Conversation(started.await?)
        }
        Call::ConversationSet { id, model, effort } => {
            done(ctx.conversations.set(&id, model, effort).await)?
        }
        Call::AgentOffer { agent } => Answer::Offer(agent::offer(agent).await?),
        Call::ConversationOpen { id } => Answer::Conversation(ctx.conversations.open(&id)?),
        Call::ConversationSend { id, text, pictures } => {
            done(ctx.conversations.send(&id, &text, &pictures).await)?
        }
        Call::ConversationStop { id } => done(ctx.conversations.stop(&id).await)?,
        Call::PullOpen { dir, pr } => {
            let (subscription, review) = ctx.live.open(&ctx.dova, &ctx.reviews, &dir, pr).await?;
            Answer::Review {
                subscription,
                review,
            }
        }
        Call::PullClose { subscription } => {
            ctx.live.close(&ctx.dova, &subscription).await;
            Answer::Done
        }
        Call::PullFiles { dir, pr, paths } => Answer::Changed {
            files: ctx.reviews.files(&ctx.dova, &dir, pr, &paths).await?,
        },
        Call::PullDiff { dir, pr, path } => Answer::FileDiff {
            lines: {
                let pr = ctx.reviews.handle(&ctx.dova, &dir, pr).await;
                review::diff(&ctx.dova, &dir, &pr, &path).await?
            },
        },
        Call::PullComment {
            dir,
            pr,
            text,
            place,
        } => {
            let pr = ctx.reviews.handle(&ctx.dova, &dir, pr).await;
            done(review::comment(&ctx.dova, &dir, &pr, &text, place).await)?
        }
        Call::PullVote { dir, pr, vote } => {
            done(ctx.reviews.vote(&ctx.dova, &dir, pr, vote).await)?
        }
        Call::PullEdit {
            dir,
            pr,
            title,
            description,
        } => {
            let pr = ctx.reviews.handle(&ctx.dova, &dir, pr).await;
            done(review::edit(&ctx.dova, &dir, &pr, title, description).await)?
        }
        Call::PullDescription { dir, pr } => Answer::Printed {
            text: ctx.reviews.description(&ctx.dova, &dir, pr).await?,
        },
        Call::PullPicture { name, data } => Answer::Printed {
            text: review::keep_picture(&ctx.data, &name, &data)?,
        },
        Call::PullSet { dir, pr, to } => done(ctx.reviews.set(&ctx.dova, &dir, pr, to).await)?,
        Call::PullChecks { dir, pr } => Answer::Checks {
            runs: ctx.reviews.checks(&ctx.dova, &dir, pr).await?,
        },
        Call::PullRun { dir, run } => {
            let (steps, errors) = ctx.reviews.steps(&ctx.dova, &dir, run).await?;
            Answer::Run { steps, errors }
        }
        Call::PullStepLog { dir, run, log } => Answer::Printed {
            text: ctx.reviews.step_log(&ctx.dova, &dir, run, log).await?,
        },
        Call::PullRerun { dir, run } => done(ctx.reviews.rerun(&ctx.dova, &dir, run).await)?,
        Call::TicketsList { words } => Answer::Tickets {
            rows: {
                let found = ctx.places.found().await;
                let (clones, _) = pulls::clones(ctx.codespaces.all(), &found).await;
                tickets::list(&ctx.dova, &clones, &words).await?
            },
        },
        Call::TicketOpen { dir, id } => {
            Answer::Ticket(tickets::open(&ctx.dova, &ctx.reviews, &ctx.forms, &dir, id).await?)
        }
        Call::TicketEdit {
            dir,
            id,
            title,
            parts,
        } => done(tickets::edit(&ctx.dova, &dir, id, title, parts).await)?,
        Call::TicketField {
            dir,
            id,
            field,
            value,
        } => done(tickets::set_field(&ctx.dova, &dir, id, &field, value).await)?,
        Call::TicketChild { dir, id, title } => Answer::Filed {
            id: tickets::child(&ctx.dova, &ctx.reviews, &ctx.forms, &dir, id, &title).await?,
        },
        Call::TicketUnlink { dir, id, child } => {
            done(tickets::unlink(&ctx.dova, &dir, id, child).await)?
        }
        Call::TicketDone { dir, id, done: to } => {
            done(tickets::done(&ctx.dova, &ctx.forms, &dir, id, to).await)?
        }
        Call::TicketSet {
            dir,
            id,
            state,
            mine,
        } => done(tickets::set(&ctx.dova, &dir, id, state.as_deref(), mine).await)?,
        Call::TicketComment { dir, id, text } => {
            done(tickets::comment(&ctx.dova, &dir, id, &text).await)?
        }
        Call::TicketCreate {
            dir,
            title,
            kind,
            team,
        } => Answer::Filed {
            id: tickets::create(&ctx.dova, &dir, &title, &kind, team.as_deref()).await?,
        },
        Call::TicketStart { dir, id } => Answer::Started {
            branch: tickets::start(&ctx.dova, &ctx.reviews, &ctx.forms, &dir, id).await?,
        },
        Call::TicketSession { dir, id } => Answer::Session {
            brief: tickets::brief(&ctx.dova, &ctx.reviews, &ctx.forms, &dir, id).await?,
            cwd: dir,
        },
        Call::PullSession { dir, pr, clone } => {
            let (own, found) = (ctx.places.own(), ctx.places.found().await);
            let at = review::Folders {
                own: &own,
                data: &ctx.data,
                found: &found,
            };
            let repos = ctx.places.repos();
            // What the agent is told is the pull request as the tab has it open.
            let review = ctx
                .live
                .latest(&dir, pr)
                .ok_or_else(|| Error::NotFound(format!("pull request {pr} is not open")))?;
            let made = ctx
                .reviews
                .session(&ctx.dova, &at, &repos, &dir, pr, &review, clone);
            let made = made.await;
            if clone {
                ctx.places.changed();
            }
            let (cwd, brief) = made?;
            Answer::Session { cwd, brief }
        }
        Call::PullPlace { dir, pr } => {
            let (own, found) = (ctx.places.own(), ctx.places.found().await);
            let at = review::Folders {
                own: &own,
                data: &ctx.data,
                found: &found,
            };
            let (cwd, checkout) = ctx.reviews.place(&ctx.dova, &at, &dir, pr).await?;
            Answer::Place {
                cwd: cwd.display().to_string(),
                checkout,
            }
        }
        Call::PullsSweep => {
            let own = ctx.places.own();
            ctx.reviews.sweep(&ctx.dova, &own, &ctx.data).await;
            Answer::Done
        }
        Call::SettingsGet => Answer::Settings(settings(ctx).await),
        Call::SettingsSet {
            repos,
            own,
            organizations,
        } => {
            ctx.places.set(&repos, &own, &organizations)?;
            Answer::Settings(settings(ctx).await)
        }
        Call::SettingsClaude { asks } => {
            ctx.places.set_claude_asks(asks)?;
            Answer::Settings(settings(ctx).await)
        }
        Call::PullReply {
            dir,
            pr,
            thread,
            text,
            resolve,
        } => {
            let pr = ctx.reviews.handle(&ctx.dova, &dir, pr).await;
            done(pulls::reply(&ctx.dova, &dir, &pr, thread, &text, resolve).await)?
        }
        Call::PullResolve {
            dir,
            pr,
            thread,
            status,
        } => {
            let pr = ctx.reviews.handle(&ctx.dova, &dir, pr).await;
            done(pulls::resolve(&ctx.dova, &dir, &pr, thread, &status).await)?
        }
        Call::PullsTeams => Answer::Teams {
            teams: ctx
                .pulls
                .teams_with_members(
                    &ctx.dova,
                    &ctx.reviews,
                    ctx.codespaces.all(),
                    &ctx.places.found().await,
                    ctx.places.organizations().as_deref(),
                )
                .await?,
        },
        Call::PullsFind { text } => {
            let (people, repos, projects) = ctx
                .pulls
                .find(
                    &ctx.dova,
                    ctx.codespaces.all(),
                    &ctx.places.found().await,
                    ctx.places.organizations().as_deref(),
                    &text,
                )
                .await;
            Answer::Found {
                people,
                repos,
                projects,
            }
        }
        Call::PullsChosen {
            people,
            repos,
            both,
        } => Answer::Pulls {
            rows: ctx
                .pulls
                .chosen(
                    &ctx.dova,
                    &ctx.reviews,
                    ctx.codespaces.all(),
                    &ctx.places.found().await,
                    ctx.places.organizations().as_deref(),
                    pulls::Chosen {
                        people: &people,
                        repos: &repos,
                        both,
                    },
                )
                .await?,
            asked: Vec::new(),
            searched: Vec::new(),
        },
        Call::PullsList => {
            let (rows, asked, searched) = ctx
                .pulls
                .list(
                    &ctx.dova,
                    ctx.codespaces.all(),
                    &ctx.places.found().await,
                    ctx.places.organizations().as_deref(),
                )
                .await?;
            Answer::Pulls {
                rows,
                asked,
                searched,
            }
        }
        Call::ConversationAnswer { id, ask, answer } => {
            done(ctx.conversations.answer(&id, &ask, answer.as_deref()).await)?
        }
        Call::LogRead { after } => {
            let (text, end, running, file) = log::read(after);
            Answer::Log {
                text,
                end,
                running,
                file,
            }
        }
    })
}

/// A codespace as Home lists it: whether its folder is still there, and the branch it is on.
/// git is not run for it. In a large repo `git status` takes seconds, on a Windows drive far
/// longer, and nothing that lists or opens a codespace may wait for that.
fn view(codespace: protocol::Codespace) -> CodespaceView {
    let path = Path::new(&codespace.path);
    let exists = path.is_dir();
    let branch = exists.then(|| codespaces::branch(path)).flatten();
    // A folder that is a repo is not looked into for more.
    let inside = match exists && branch.is_none() {
        true => repos::inside(path),
        false => Vec::new(),
    };
    CodespaceView {
        branch,
        repos: inside.into_iter().map(|repo| repo.name).collect(),
        codespace,
        exists,
    }
}

/// The two folders as you wrote them, and what is in them now.
async fn settings(ctx: &Ctx) -> protocol::Settings {
    let (repos, own) = ctx.places.written();
    let (checkouts, kept) = ctx.reviews.kept(&ctx.places.own());
    let found = ctx.places.found().await;
    let (clones, _) = pulls::clones(ctx.codespaces.all(), &found).await;
    let written = ctx.places.organizations();
    protocol::Settings {
        repos,
        own,
        clones: found.len() as u32,
        checkouts,
        kept,
        organizations: pulls::organizations(written.as_deref(), &clones),
        organizations_written: written.is_some(),
        claude_asks: ctx.places.claude_asks(),
    }
}

/// The id of a line that couldn't be read as a call, if it has one.
fn id_of(line: &str) -> Option<u64> {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()?
        .get("id")?
        .as_u64()
}
