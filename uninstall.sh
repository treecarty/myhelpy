#!/usr/bin/env bash
set -eu
pkill -x myhelpy 2>/dev/null || true
pkill -x helpy-pet 2>/dev/null || true
rm -f "${HOME}/.local/bin/myhelpy" \
      "${HOME}/.local/share/applications/myhelpy.desktop" \
      "${HOME}/.local/share/icons/hicolor/256x256/apps/myhelpy.png" \
      "${HOME}/.local/bin/helpy-pet" \
      "${HOME}/.local/share/applications/helpy-pet.desktop" \
      "${HOME}/.local/share/icons/hicolor/256x256/apps/helpy-pet.png"
echo "Removed. (Your settings are still in ~/.config/myhelpy, delete that folder if you want them gone too.)"
