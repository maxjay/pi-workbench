# Workbench

Windows app for Pi and Claude Code, working on your code in WSL. Scratchpads, codespaces, and Azure DevOps pull requests and tickets via [dova](https://dova.maxjay.dev).

## Install

In WSL:

```sh
curl -fsSLo /tmp/wbd.deb https://workbench.maxjay.dev/wbd.deb && sudo apt install /tmp/wbd.deb
wbd serve
```

On Windows: [workbench.exe](https://workbench.maxjay.dev/workbench.exe).

`wbd` listens on `127.0.0.1:7140` and runs whatever `pi`, `claude` and `dova` are on its PATH.

## Develop

```sh
cd app/ui && npm install
npm run dev        # page in a browser, 127.0.0.1:5173
npm run desktop    # native window
npm run check
cargo test -p protocol -p wbd    # in WSL
```

## Release

Tag `v2.x.y` for the app, `wbd-vx.y.z` for wbd, matching the version in `Cargo.toml` / `crates/wbd/Cargo.toml`.

## Licence

Copyright 2026 Max Jay. All rights reserved. See [LICENSE](LICENSE).
