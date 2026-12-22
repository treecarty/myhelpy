#!/usr/bin/env bash
# Installs MyHelpy for the current user (no root needed).
set -euo pipefail
cd "$(dirname "$0")"

BIN="${HOME}/.local/bin"
APPS="${HOME}/.local/share/applications"
ICONS="${HOME}/.local/share/icons/hicolor/256x256/apps"

cargo build --release

# stop and remove the old "helpy-pet" version if it is there
pkill -x helpy-pet 2>/dev/null || true
rm -f "$BIN/helpy-pet" "$APPS/helpy-pet.desktop" "$ICONS/helpy-pet.png"

pkill -x myhelpy 2>/dev/null || true
mkdir -p "$BIN" "$APPS" "$ICONS"
install -Dm755 target/release/myhelpy "$BIN/myhelpy"
install -Dm644 packaging/myhelpy.png "$ICONS/myhelpy.png"
# absolute Exec path so launchers work even if ~/.local/bin isn't on their PATH
sed "s|^Exec=myhelpy|Exec=$BIN/myhelpy|" packaging/myhelpy.desktop > "$APPS/myhelpy.desktop"

command -v update-desktop-database >/dev/null && update-desktop-database "$APPS" || true
command -v gtk-update-icon-cache  >/dev/null && gtk-update-icon-cache -q -t "${HOME}/.local/share/icons/hicolor" || true

echo "Installed. Launch 'MyHelpy' from your app menu, or run: myhelpy"
