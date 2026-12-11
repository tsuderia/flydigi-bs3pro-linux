#!/bin/sh
# Install for the current user only (no root): ~/.local/bin + desktop entry.
set -eu
cd "$(dirname "$0")"
cargo build --release
BIN="${CARGO_TARGET_DIR:-target}/release/bs3pro"
mkdir -p "$HOME/.local/share/applications"
install -Dm755 "$BIN" "$HOME/.local/bin/bs3pro"
sed "s|^Exec=bs3pro|Exec=$HOME/.local/bin/bs3pro|" assets/bs3pro.desktop \
  > "$HOME/.local/share/applications/bs3pro.desktop"
install -Dm644 assets/bs3pro.svg "$HOME/.local/share/icons/hicolor/scalable/apps/bs3pro.svg"
sed "s|/usr/bin/bs3pro|$HOME/.local/bin/bs3pro|" assets/bs3pro-auto.service \
  | install -Dm644 /dev/stdin "$HOME/.config/systemd/user/bs3pro-auto.service"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
echo "Installed: $HOME/.local/bin/bs3pro"
