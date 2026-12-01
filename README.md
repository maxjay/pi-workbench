# Workbench

A Windows window for Pi or Claude Code, working on your code in WSL.

- **Scratchpad**: ask the agent anything, no repo needed.
- **Codespaces**: files, editor, terminals and the agent, in a worktree of your repo.
- **Pull requests and tickets** from Azure DevOps, reviewed with the agent, through [dova](https://dova.maxjay.dev).

Two programs: `workbench.exe` (the window, on Windows) and `wbd` (the daemon, in WSL). The window talks to `wbd` on `127.0.0.1:7140`.

## Install

You need Windows 10/11, WSL 2, and Pi or Claude Code in WSL. Pull requests and tickets need dova 0.7.0+.

1. **wbd**, in WSL:

   ```sh
   curl -fsSLo /tmp/wbd.deb https://workbench.maxjay.dev/wbd.deb && sudo apt install /tmp/wbd.deb
   ```

2. **Run it**, from a shell that has `pi`, `claude` and `dova` on its PATH. Keep it running however you like.

   ```sh
   wbd serve
   ```

3. **The app**: download [workbench.exe](https://workbench.maxjay.dev/workbench.exe) and run it. It's unsigned, so Windows may ask: More info, then Run anyway.

To update, do the same again and restart `wbd serve`.

## Troubleshooting

| Problem | Fix |
|---|---|
| "wbd isn't running in WSL" | Start `wbd serve`. |
| "Is wbd running already?" | Another `wbd` has port 7140. |
| An agent or dova "not found in WSL" | Put it on the PATH of the shell running `wbd`, or set `WB_PI`, `WB_CLAUDE`, `WB_DOVA`. |

Settings → This machine → Log shows everything `wbd` did. Its files are in `~/.local/share/workbench`; codespaces are in `~/.workbench`.

## Develop

| Path | What |
|---|---|
| `app/ui` | The page: Solid + TypeScript |
| `hosts/windows` | The window: WebView2 around the page |
| `crates/wbd` | The daemon |
| `crates/protocol` | JSON-RPC messages; generates the page's TypeScript types |

```sh
cd app/ui && npm install
npm run dev        # the page in a browser, at 127.0.0.1:5173
npm run desktop    # the native window
npm run check
```

The page and the window need `wbd serve` running. Tests, in WSL: `cargo test -p protocol -p wbd`.

## Release

- **App**: bump the root `Cargo.toml`, push tag `v2.x.y`.
- **wbd**: bump `crates/wbd/Cargo.toml`, push tag `wbd-vx.y.z`.

CI publishes to GitHub releases and [workbench.maxjay.dev](https://workbench.maxjay.dev).

## Licence

Copyright 2026 Max Jay. All rights reserved. Not open source. See [LICENSE](LICENSE).
