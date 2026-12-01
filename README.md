# Workbench

A Windows app for working with a coding agent, Pi or [Claude Code](https://www.anthropic.com/claude-code), on code that lives in WSL. Your code, your terminals and the agent all run in WSL. Workbench is the window you use them from.

In it:

- **The scratchpad**: ask the agent something from Home, with no repo needed.
- **Codespaces**: a folder in WSL with its files, an editor, terminals, and the agent beside them. Start one in a repo and it gets a worktree on a branch of its own.
- **Pull requests and tickets** from Azure DevOps: yours on Home, and each one in a tab of its own, where you review and work on it with the agent. These come through [dova](https://dova.maxjay.dev).

It's two programs:

- **`workbench.exe`**, the window, on Windows.
- **`wbd`**, the daemon, in WSL. It does the work: it reads and writes your files, runs the terminals and the agents, and talks to dova. The window connects to it on `127.0.0.1:7140`.

Status: version 2, in alpha.

## What you need

- Windows 10 or 11, with the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 11 has it already.
- WSL 2 with an x86-64 Linux distro. WSL's localhost forwarding must be on, so Windows reaches `127.0.0.1:7140` in WSL. It is unless you've turned it off.
- In WSL, Pi or Claude Code, or both, installed and signed in.
- For pull requests and tickets: [dova](https://dova.maxjay.dev) 0.7.0 or newer in WSL, signed in to Azure DevOps.

## Set up

### 1. Install wbd in WSL

```sh
curl -fsSLo /tmp/wbd.deb https://workbench.maxjay.dev/wbd.deb && sudo apt install /tmp/wbd.deb
```

This puts `wbd` in `/usr/bin`. On a distro without apt, take the static `wbd` binary from [its releases](https://github.com/maxjay/pi-workbench/releases?q=wbd-v&expanded=true) and put it on your PATH.

### 2. Run wbd

```sh
wbd serve
```

It prints `wbd 0.2.0 listening on 127.0.0.1:7140` and runs until you stop it with Ctrl+C or `SIGTERM`. Stopping it ends the agents and terminals it runs.

Run it from a shell whose PATH has `pi`, `claude` and `dova` on it, since it runs the ones it finds there. How you keep it running is up to you: a terminal, tmux, or a systemd user service of your own, such as this one in `~/.config/systemd/user/wbd.service`:

```ini
[Service]
ExecStart=/bin/sh -lc 'exec wbd serve'

[Install]
WantedBy=default.target
```

### 3. Run the app

Download [workbench.exe](https://workbench.maxjay.dev/workbench.exe) and run it. There's nothing to install. It isn't signed, so Windows may warn you: choose **More info**, then **Run anyway**.

The window connects to wbd by itself. If wbd isn't running, Home says "wbd isn't running in WSL", and the window connects as soon as it is.

## Use it

### Home

- **The ask line** at the top starts work. Write what you want and press **Start**.
  - With no repo picked, it starts a **scratchpad**: a folder of its own for the agent.
  - Pick a repo from the list beside it and it starts a **codespace** in that repo: a git worktree of your clone on a branch of its own, so your clone is left as it is.
- **Tickets** and **Pull requests**: yours, from Azure DevOps. Click one to open it in a tab.
- **To review**: pull requests by the people, teams, repos or projects you pick with **Choose**.
- **Codespaces**: everything you've started, to open again. **Open folder** opens any folder in WSL as a codespace.

### A codespace

The folder's files, an editor, terminals, and the conversation with the agent. What you and the agent change is on disk in WSL, so your own tools there see it too.

While it works, the agent can bring more of your repos into the codespace. It asks first, on a card in the conversation, and adds a worktree of each one you agree to. It can also name the work, which names the codespace and the branch in every repo in it.

Close the window and the agents and terminals carry on in wbd. Open it again and they're still there.

### A pull request

- The changed files as a tree, and a file's diff in one column or split, with what's been said under the lines it's about.
- A thread is one chat: comments other people see, and what you and the agent say to each other, which only you see. **Ask** is a switch on the line you write in, and Tab toggles it: on, Enter goes to the agent; off, Enter posts. **Draft** has the agent write a comment for you to change and post. Right-click on lines for **Comment** and **Ask**.
- **Review** has the agent read the whole change. Its summary goes in the chat on the right, and what it finds goes under the lines, for you alone.
- The overview has the title and description, which you can change and add pictures to, the linked tickets, what must be true to complete, and the threads about the whole change. Your vote, **Complete** and **Abandon** are in the bar.
- The agent works on a pull request in a checkout of its own, in the workbench's folder (see Settings). It's made from your clone the first time you ask the agent something, and removed when the pull request is completed or abandoned.

### A ticket

What a ticket shows depends on its type: its text, fields, states and the type that goes under it are read from Azure DevOps. Change fields where they are, add tickets under it by typing, and tick them off in place. Its discussion is a chat like a pull request's thread.

**Start** begins work on it in one of your repos: a new branch from the repo's main one, linked to the ticket, and the ticket assigned to you. The agent can take the ticket as its brief.

What you and the agent say to each other, and which files you've read, are kept in the window's own storage. They never go to Azure DevOps.

### Settings

- **Agents**: whether Pi and Claude Code were found in WSL, and which one new conversations start with. You can pick another agent, model or effort for any conversation, where you write. Whether Claude Code asks before it edits a file or runs a command is set here too.
- **Azure DevOps**: the organizations to ask. Leave it empty to use the ones your clones come from.
- **Folders**:
  - **Your repos**: `~/Developer` unless you change it. Your clones are found by looking in this folder, and nothing in them is changed by looking.
  - **The workbench's own**: `~/.workbench` unless you change it. Scratchpads, codespaces and pull request checkouts go here.
- **This machine**: the wbd version, the distro, the dova version, and the **Log** of everything wbd did. Check the log first when something goes wrong.

## When something's wrong

- **"wbd isn't running in WSL"**: start `wbd serve` in WSL. If it is running and the window still can't reach it, run `curl.exe 127.0.0.1:7140` in Windows PowerShell. "Empty reply from server" means Windows reaches wbd. "Couldn't connect" means it doesn't: WSL's localhost forwarding is off.
- **wbd says "couldn't listen on 127.0.0.1:7140 … Is wbd running already?"**: another wbd has the port. Only one runs at a time.
- **Settings says an agent or dova is "not found in WSL"**: it isn't on the PATH of the shell that ran `wbd serve`. Start wbd from a shell that has it, or set `WB_PI`, `WB_CLAUDE` or `WB_DOVA` to its path.
- **Pull requests or tickets don't load**: run `dova` in WSL yourself and check that you're signed in.

### Where things are kept

- wbd's own files, such as settings, conversations and the log: `~/.local/share/workbench`, or `$WB_DATA_DIR` if you set it.
- Scratchpads, codespaces and pull request checkouts: the workbench's own folder, `~/.workbench` unless Settings says otherwise.
- The window's own storage: `%LOCALAPPDATA%\dev.maxjay.workbench` on Windows.

### Updating

- **The app**: download the new `workbench.exe` and use it in place of the old one.
- **wbd**: install the new `.deb` the same way as the first, then restart `wbd serve`.

The two are released apart, each with its own version.

## How it's built

```
 Windows                                   WSL
┌─────────────────────────────┐          ┌────────────────────────────┐
│ app/ui       the page       │WebSocket │ crates/wbd                 │
│  Solid + TypeScript         │◄────────►│  Rust, a daemon: it does   │
│                             │  JSON,   │  the work pages ask for,   │
│ hosts/windows  the app      │  :7140   │  next to the code, the     │
│  a window around the page   │          │  agents and dova           │
└─────────────────────────────┘          └────────────────────────────┘
        crates/protocol: every message both sides can send
```

- **The page** draws everything and keeps a copy of what wbd last told it.
- **The app** embeds the built page and opens it in the system WebView2 runtime. That's all: it doesn't start or touch WSL.
- **wbd** does the work. Every page that connects hears what it says, and what it runs outlives the page that started it.
- **The protocol** is JSON-RPC 2.0, one object per WebSocket message. wbd refuses any browser page but the app's. The Rust types in `crates/protocol` are the source, and the TypeScript types in `app/ui/src/protocol` are generated from them by `cargo test -p protocol`.
- **`wb`** is wbd under another name, on the PATH of every agent wbd starts. It's how the agent asks the workbench for things: `wb repos`, `wb add` and `wb name`.

## Develop

The page and the app need `wbd serve` running in WSL.

```sh
cd app/ui && npm install
npm run dev                        # the page in a browser, at 127.0.0.1:5173
npm run desktop                    # build the page and run the native Windows host
npm run check                      # Biome and TypeScript
```

In WSL: `cargo test -p protocol -p wbd`.

## Release

To build the standalone Windows executable, run `.\scripts\build-windows.ps1` from the repository root. The resulting file is `target/x86_64-pc-windows-msvc/release/workbench.exe`.

The app and wbd are released apart, each with a version of its own.

- **The app**: set the version in the root `Cargo.toml`, then push a matching tag such as `v2.0.0-alpha.2`. CI publishes `workbench.exe`.
- **wbd**: set the version in `crates/wbd/Cargo.toml`, then push a matching tag such as `wbd-v0.1.0`. CI publishes the static `wbd` and `wbd_0.1.0_amd64.deb`, which puts it in `/usr/bin`. `scripts/deb.sh` makes the package.

After either, [workbench.maxjay.dev](https://workbench.maxjay.dev) serves the newest of both: `workbench.exe` and `wbd.deb`.

## Licence

Copyright 2026 Max Jay. All rights reserved. This is not open source. See [LICENSE](LICENSE).
