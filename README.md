# Workbench

A window on Claude Code or Pi, on Windows, with the agent, your code and your terminals in WSL. Three things in it:

- **The scratchpad**: ask something from Home, with no repo needed.
- **Codespaces**: a folder in WSL with its files, an editor, terminals, and the agent beside them.
- **Pull requests and tickets**: yours on Home, and each one in a tab of its own, through [dova](https://dova.maxjay.dev) 0.7.0 or newer.

**Status:** version 2, written from nothing. The Windows app runs directly from `workbench.exe`, and `wbd` is installed in WSL on its own. It includes the scratchpad, codespaces with their files, editor and terminals, your pull requests on Home, and creating a pull request from a branch. The design of those is the canvas [Workbench: pull requests first](https://claude.ai/artifact/MZ8HA4JYAe6RkNRzP4NKni).

After the plan, the pull request's tab and the ticket's tab were written again from the canvas [Pull request review](https://claude.ai/artifact/UiMMnaYNVHsSe3XExdGkFP):

- **A pull request's tab** (`app/ui/src/views/pull`). The changed files as a tree, a file's diff in one column or split, and what is said under the lines it is about. A thread is one chat: comments other people see, and what you and the agent say to each other, which only you see. Ask is a switch on the line you write in (Tab): on, Enter goes to the agent; off, Enter posts. Draft has the agent write the comment for you to change and post. A right-click on lines gives Comment and Ask. Review has the agent read the whole change: its summary is in the chat on the right and what it finds is under the lines, for you alone. The overview has the title and description (yours to change, with pictures), the tickets, what must be true to complete, and the threads about the whole of it. Your vote and what becomes of it are two buttons in the bar.
- **A ticket's tab** (`app/ui/src/views/ticket`). What it has depends on its type. The parts of its text, its fields, its states and the type that goes under it are read from Azure DevOps: the type's form, its states and the project's backlog levels. Fields are changed where they are, the tickets under it are added by typing and ticked off in place, and its discussion is the same chat as a thread.
- What you and the agent say to each other, and which files you have read, are kept in the window's own storage. They never go to Azure DevOps.

## How it's built

```
 Windows                                   WSL
┌─────────────────────────────┐          ┌────────────────────────────┐
│ app/ui       the page       │WebSocket │ crates/wbd                 │
│  Solid + TypeScript         │◄────────►│  Rust, a daemon: it does   │
│                             │  JSON    │  the work pages ask for,   │
│ hosts/windows  the app      │          │  next to the code, the     │
│  a window; runs `wbd start` │─wsl.exe─►│  agents and dova           │
└─────────────────────────────┘          └────────────────────────────┘
        crates/protocol: every message both sides can send
```

- **The page** draws everything and keeps a copy of what `wbd` last told it.
- **The app** embeds the built page and opens it in the system WebView2 runtime. It runs `wbd start --hold` through `wsl.exe`, which starts the daemon unless it runs and prints its port and a token, and hands those to the page. It keeps that `wsl.exe` open while the window is, so WSL keeps running.
- **wbd** is a daemon inside WSL, one per user, and does the work. What it runs, the agents and the terminals, outlives the window: close it and open it again, and they are still there. `wbd stop` ends it. A `wbd start` from a newer build replaces a daemon from an older one.
- **The protocol** is JSON-RPC 2.0, one object per WebSocket message, on `127.0.0.1`. A page shows the token from `wbd.json` in `wbd`'s data folder, readable only by you. The Rust types in `crates/protocol` are the source, and the TypeScript types in `app/ui/src/protocol` are generated from them by `cargo test -p protocol`.

## Develop

`wbd` is built inside WSL, the page and the app on Windows.

```sh
wsl -e sh -l scripts/wbd.sh        # build wbd and put it in ~/.local/bin, in WSL
cd app/ui && npm install
npm run dev                        # the page in a browser, at 127.0.0.1:5173
npm run desktop                    # build the page and run the native Windows host
npm run check                      # Biome and TypeScript
```

In WSL: `cargo test -p protocol -p wbd`.

## Release

To build the standalone Windows executable, run `.\scripts\build-windows.ps1` from the repository root. The resulting file is `target/x86_64-pc-windows-msvc/release/workbench.exe`.

The app and `wbd` are released apart, each with a version of its own.

- **The app**: set the version in the root `Cargo.toml`, then push a matching tag such as `v2.0.0-alpha.2`. CI publishes `workbench.exe`.
- **wbd**: set the version in `crates/wbd/Cargo.toml`, then push a matching tag such as `wbd-v0.1.0`. CI publishes the static `wbd` and `wbd_0.1.0_amd64.deb`, which puts it in `/usr/bin`. `scripts/deb.sh` makes the package.

After either, [workbench.maxjay.dev](https://workbench.maxjay.dev) serves the newest of both: `workbench.exe` and `wbd.deb`. A `wbd` release needs no app release, and the other way round. A newer `wbd` replaces the running daemon the next time the window starts it.

A `wbd` in `~/.local/bin`, from `scripts/wbd.sh`, comes before the installed one on the usual PATH.

## Licence

Copyright 2026 Max Jay. All rights reserved. This is not open source. See [LICENSE](LICENSE).
