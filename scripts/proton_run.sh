#!/usr/bin/env bash
# Build the payload + injector for x86-64 Windows and inject into a running
# Just Cause 3 by sending the injector *into the game's existing Proton
# container*, so it shares the game's wineserver and can see/inject the process.
#
# This requires the game to have been launched with a launcher service in its
# container — i.e. via jc3boot/scripts/proton_run.sh (which runs
# `steam-runtime-launcher-service --bus-name=$BUS`). We connect to that service
# with `steam-runtime-launch-client` and run the injector there via
# `proton runinprefix`, which attaches to the already-running wineserver
# instead of spinning up a private one.
#
# Why not just `proton run` ourselves: pressure-vessel gives every Proton
# session a private /tmp, so the wineserver socket (/tmp/.wine-$UID) isn't
# shared and a separate session sees no processes ("No processes found").
# Going through the launcher service lands us in the *same* container.
#
# Bonus: launch-client forwards stdio, so unlike `proton run` you actually see
# the injector's output. Re-run this script to re-inject during a session.
#
# After injecting, the injector stays running as the capture host for the
# payload's in-process recordings, encoding them with the ffmpeg.exe that
# scripts/fetch_ffmpeg.sh stages beside it, until the game exits; this script
# returns then. Under Wine that ffmpeg has only software encoders, so for the
# GPU's encoder start scripts/capture_host.sh before injecting: the injector
# finds the port taken and leaves the recording to it. `--no-capture-host`
# makes the injector exit after injecting, as it used to.
#
# On NixOS the launch-client runs under `steam-run` for the FHS env it needs.
#
# Overridable via env: STEAM_ROOT, PROTON_DIR, JC3_BUS_NAME. The bus name must
# match the one jc3boot's launcher claimed; the default mirrors jc3boot's, so
# only pass JC3_BUS_NAME here if it was also passed at launch.
# `--release` builds and injects the release profile (e.g. for representative
# profiler captures); any other args are forwarded to the injector.
#
# The payload loads its shipped files (data/, the OpenXR loader, the estimator's
# weights) from this checkout, passed to the injector as its install root; see
# docs/mod/tuning.md, "Install layout". Editing a data/<subject>/*.toml file applies
# live.
set -euo pipefail

DIR="$(cd "$(dirname "$0")/.." && pwd)"
STEAM="${STEAM_ROOT:-$HOME/.steam/steam}"
PROTON="${PROTON_DIR:-$STEAM/steamapps/common/Proton - Experimental}"
BUS="${JC3_BUS_NAME:-com.jc3boot.JustCause3}"
LAUNCH_CLIENT="$STEAM/steamapps/common/SteamLinuxRuntime_sniper/pressure-vessel/bin/steam-runtime-launch-client"

PROFILE=debug
CARGO_PROFILE_FLAG=""
ARGS=()
for arg in "$@"; do
  if [ "$arg" = "--release" ]; then
    PROFILE=release
    CARGO_PROFILE_FLAG="--release"
  else
    ARGS+=("$arg")
  fi
done
# The injector runs under wine, which opens the path the payload is handed, so the
# root goes in as a Windows path (wine's Z: drive is the host's root) whatever the
# container's working directory is. A `--root DIR` in the arguments after this one
# overrides it.
ROOT_WINDOWS="Z:${DIR//\//\\}"
INJECTOR="$DIR/target/x86_64-pc-windows-msvc/$PROFILE/jc3vr_injector.exe"

# Build with the cross toolchain (cargo-xwin lives in the nix shell, not under
# steam-run/Proton — keep the two invocations separate).
nix-shell "$DIR/shell.nix" --run \
  "cd '$DIR' && cargo xwin build --xwin-cache-dir .xwin --target x86_64-pc-windows-msvc -p jc3vr_payload -p jc3vr_injector $CARGO_PROFILE_FLAG"

# Send the injector into the game's container. The command inherits the
# container's environment (STEAM_COMPAT_DATA_PATH etc.), so `proton runinprefix`
# targets the right prefix and connects to the running game's wineserver.
exec steam-run "$LAUNCH_CLIENT" --bus-name="$BUS" -- \
  "$PROTON/proton" runinprefix "$INJECTOR" --root "$ROOT_WINDOWS" ${ARGS[@]+"${ARGS[@]}"}
