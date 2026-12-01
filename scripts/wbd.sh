#!/bin/sh
# Builds wbd inside WSL, puts it in ~/.local/bin, and restarts the wbd service on it. Run it
# from the repo, in WSL:
#
#   wsl -e sh -l scripts/wbd.sh
#
# The build goes to a folder inside WSL, because building on the Windows drive from Linux is
# slow. Without the .deb installed, the service is installed for you alone.
set -e
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/workbench-target}"
cargo build -p wbd
mkdir -p "$HOME/.local/bin"
install -m 755 "$CARGO_TARGET_DIR/debug/wbd" "$HOME/.local/bin/wbd"
if [ ! -f /usr/lib/systemd/user/wbd.service ]; then
  install -D -m 644 crates/wbd/dist/wbd.service "$HOME/.config/systemd/user/wbd.service"
  systemctl --user daemon-reload
  systemctl --user enable wbd.service
fi
systemctl --user restart wbd.service
echo "wbd $("$HOME/.local/bin/wbd" --version) is in ~/.local/bin and running"
