#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs the app in a private virtual display with its own empty home and a
# log file as the transmitter: scripts/shot-run.sh DIR "SCRIPT"
# Needs Xvfb and dbus-run-session. Several can run at once. SCHEME=dark for the dark look.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$(realpath -m "$1")
mkdir -p "$dir/data" "$dir/config" "$dir/run"
chmod 700 "$dir/run"
# Only a close button, as on a phone.
mkdir -p "$dir/config/gtk-4.0"
printf '[Settings]\ngtk-decoration-layout=:close\n' >"$dir/config/gtk-4.0/settings.ini"
[ -e "$dir/ir.log" ] || : >"$dir/ir.log"
export XDG_DATA_HOME="$dir/data" XDG_CONFIG_HOME="$dir/config" XDG_RUNTIME_DIR="$dir/run"
export OMAREMOTE_DEVICE="$dir/ir.log" GDK_BACKEND=x11 GSK_RENDERER=cairo GSETTINGS_BACKEND=memory
export GDK_DEBUG=no-portals
export ADW_DEBUG_COLOR_SCHEME="prefer-${SCHEME:-light}" NO_AT_BRIDGE=1 GTK_A11Y=none
unset WAYLAND_DISPLAY

# Xvfb picks a free display itself, so several of these can run at once.
exec {fd}<> <(:)
Xvfb -displayfd "$fd" -screen 0 450x1000x24 -nolisten tcp 2>/dev/null &
trap 'kill %1' EXIT
read -r -u "$fd" display
DISPLAY=":$display" timeout "${LIMIT:-50}" \
	dbus-run-session -- "${APP:-target/debug/omaremote}" --script "$2"
