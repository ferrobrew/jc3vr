#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")/.." && pwd)"
JC3BOOT="${JC3BOOT_DIR:-$DIR/../jc3boot}"
STEAM="${STEAM_ROOT:-$HOME/.steam/steam}"
APPID="${JC3_APPID:-225540}"
PROTON="${PROTON_DIR:-$STEAM/steamapps/common/Proton - Experimental}"
BUS="${JC3_BUS_NAME:-com.jc3boot.JustCause3}"
SNIPER="$STEAM/steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point"

find_library() {
  awk -v app="\"$APPID\"" '
    /"path"/ { p = $0; sub(/^[^"]*"path"[ \t]*"/, "", p); sub(/"[ \t]*$/, "", p) }
    $1 == app { print p; exit }
  ' "$STEAM/steamapps/libraryfolders.vdf" 2>/dev/null
}
LIBRARY="${JC3_LIBRARY:-$(find_library || true)}"
LIBRARY="${LIBRARY:-$STEAM}"
COMPAT_DATA="$LIBRARY/steamapps/compatdata/$APPID"
GAME="${JC3_EXE:-$LIBRARY/steamapps/common/Just Cause 3/JustCause3.exe}"
[ -d "$COMPAT_DATA" ] || { echo "vr_launch.sh: no compatdata for app $APPID at $COMPAT_DATA" >&2; exit 1; }
[ -f "$GAME" ] || { echo "vr_launch.sh: game executable not found at $GAME" >&2; exit 1; }

PROFILE=debug
CARGO_PROFILE_FLAG=""
CARGO_FEATURE_FLAGS=""
USE_JC3BOOT=1
USE_GAMESCOPE=0
ARGS=()
for arg in "$@"; do
  case "$arg" in
    --no-jc3boot) USE_JC3BOOT=0 ;;
    --no-auto-recording) CARGO_FEATURE_FLAGS="--no-default-features --features jc3vr_payload/profiler,jc3vr_payload/in-process-recording" ;;
    --release) PROFILE=release; CARGO_PROFILE_FLAG="--release" ;;
    --gamescope) USE_GAMESCOPE=1 ;;
    --gamescope=*) USE_GAMESCOPE=1; GAMESCOPE_OPTS="${arg#--gamescope=}" ;;
    *) ARGS+=("$arg") ;;
  esac
done

# Stage the pinned OpenXR loader beside the payload, which loads it from the install root.
"$DIR/scripts/fetch_openxr_loader.sh"

# The payload links the static FFmpeg tree, so ensure_ffmpeg_static.sh runs before every payload
# build: it returns at once when the tree is the current build and rebuilds an older one. A rebuild
# compiles against the Windows SDK that cargo-xwin downloads, so the injector builds first, which
# fetches the SDK on a fresh checkout and is otherwise already up to date.
XWIN_BUILD="cargo xwin build --xwin-cache-dir .xwin --target x86_64-pc-windows-msvc"
nix-shell "$DIR/shell.nix" --run \
  "cd '$DIR' && $XWIN_BUILD -p jc3vr_injector $CARGO_PROFILE_FLAG && ./scripts/ensure_ffmpeg_static.sh && $XWIN_BUILD -p jc3vr_payload -p jc3vr_injector $CARGO_PROFILE_FLAG $CARGO_FEATURE_FLAGS"
BOOT_ARGS=()
if [ "$USE_JC3BOOT" -eq 1 ]; then
  [ -f "$JC3BOOT/shell.nix" ] || { echo "vr_launch.sh: jc3boot checkout not found at $JC3BOOT (set JC3BOOT_DIR or pass --no-jc3boot)" >&2; exit 1; }
  nix-shell "$JC3BOOT/shell.nix" --run \
    "cd '$JC3BOOT' && cargo xwin build --xwin-cache-dir .xwin --target x86_64-pc-windows-msvc -p jc3boot_payload"
  BOOT_DLL="$JC3BOOT/target/x86_64-pc-windows-msvc/debug/jc3boot_payload.dll"
  BOOT_ARGS=(--jc3boot "Z:${BOOT_DLL//\//\\}")
fi
INJECTOR="$DIR/target/x86_64-pc-windows-msvc/$PROFILE/jc3vr_injector.exe"
ROOT_WINDOWS="Z:${DIR//\//\\}"
GAME_WINDOWS="Z:${GAME//\//\\}"

# Expose the host OpenXR runtime (e.g. WiVRn) inside the pressure-vessel
# container, so Proton's Wine->host OpenXR bridge (wineopenxr.so, which NEEDs the
# host libopenxr_loader.so.1) can resolve it -- on NixOS that loader lives in
# /nix/store, off the container's default search path. pressure-vessel reads
# PRESSURE_VESSEL_* from its ambient environment, which jc3boot's launcher (via
# steam-run) inherits, so setting it here is enough; jc3boot need not name it.
export PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES=1

# Force Proton's startup OpenVR probe through xrizer, so our OpenXR path works.
#
# Proton's steam_helper runs an OpenVR probe at container startup and records the
# outcome in the prefix registry (HKCU\Software\Wine\VR "state"). wineopenxr --
# the Wine->host OpenXR bridge our payload loads -- blocks on that state and
# returns XR_ERROR_INITIALIZATION_FAILED until the probe succeeds (Linux SteamVR's
# xrCreateInstance hangs if SteamVR was never brought up, so the bridge gates on
# OpenVR having come up first). The OpenVR probe is therefore *required*, not
# redundant: if it fails, our OpenXR bring-up fails with it, before any native
# OpenXR call is ever made.
#
# The probe must resolve to xrizer (the OpenVR->OpenXR shim over whichever OpenXR
# runtime is active -- Monado, WiVRn), not SteamVR. Once SteamVR is installed
# (Monado's Lighthouse driver needs it) it registers itself first in
# openvrpaths.vrpath and shadows xrizer, so the probe tries -- and fails on -- a
# SteamVR that is not running. Point VR_OVERRIDE straight at xrizer's runtime dir
# so the probe deterministically brings up xrizer -> the active runtime and sets
# the state wineopenxr waits for. Honour a caller-set VR_OVERRIDE; otherwise read
# xrizer's path out of openvrpaths.vrpath, so there is no hardcoded store path.
if [ -z "${VR_OVERRIDE:-}" ]; then
  OPENVR_PATHS="${XDG_CONFIG_HOME:-$HOME/.config}/openvr/openvrpaths.vrpath"
  XRIZER_RT="$(grep -oE '"[^"]*xrizer[^"]*/lib/xrizer"' "$OPENVR_PATHS" 2>/dev/null | tr -d '"' | head -1 || true)"
  if [ -n "$XRIZER_RT" ] && [ -d "$XRIZER_RT" ]; then
    export VR_OVERRIDE="$XRIZER_RT"
  else
    echo "vr_launch.sh: could not find the xrizer OpenVR runtime in $OPENVR_PATHS;" >&2
    echo "  VR bring-up will likely fail -- wineopenxr gates on a successful OpenVR probe." >&2
    echo "  Set VR_OVERRIDE to xrizer's runtime dir, or ensure xrizer is registered." >&2
  fi
fi

# Where the payload writes its session folders (logs, recordings, captures):
# sessions/ in this workspace, outside target/, so cleaning the build does not
# take them. The payload converts it to a Windows path through wine; the
# container shares $HOME, so the same path works on both sides. Created here so
# wine can map it. Honour a caller-set value. See docs/mod/sessions.md.
export JC3VR_SESSIONS_DIR="${JC3VR_SESSIONS_DIR:-$DIR/sessions}"
mkdir -p "$JC3VR_SESSIONS_DIR"

launch=(
  steam-run env
  "PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES=$PRESSURE_VESSEL_IMPORT_OPENXR_1_RUNTIMES"
  "JC3VR_SESSIONS_DIR=$JC3VR_SESSIONS_DIR"
)
if [ -n "${VR_OVERRIDE:-}" ]; then
  launch+=("VR_OVERRIDE=$VR_OVERRIDE")
fi
launch+=(
  STEAM_COMPAT_CLIENT_INSTALL_PATH="$STEAM"
  STEAM_COMPAT_DATA_PATH="$COMPAT_DATA"
  STEAM_COMPAT_APP_ID="$APPID" SteamAppId="$APPID" SteamGameId="$APPID"
  "$SNIPER" --verb=waitforexitandrun --
  steam-runtime-launcher-service --bus-name="$BUS" --hint --
  "$PROTON/proton" waitforexitandrun "$INJECTOR" --root "$ROOT_WINDOWS"
  --spawn "$GAME_WINDOWS" "${BOOT_ARGS[@]}" "${ARGS[@]}"
)
# Older than every take this launch records, so the export after the game exits finds them.
LAUNCH_MARKER="$(mktemp)"
trap 'rm -f "$LAUNCH_MARKER"' EXIT
status=0
if [ "$USE_GAMESCOPE" -eq 1 ]; then
  command -v gamescope >/dev/null || { echo "vr_launch.sh: gamescope not found" >&2; exit 1; }
  gamescope ${GAMESCOPE_OPTS:--f} -- setpriv --inh-caps=-all --ambient-caps=-all "${launch[@]}" || status=$?
else
  "${launch[@]}" || status=$?
fi

# Once the game has exited, crash or not, export each take this launch recorded as a Rerun
# recording beside it (scripts/rerun_take.sh, docs/mod/testing/rerun.md). JC3VR_CAPTURE_RERUN=0
# skips it.
if [ "${JC3VR_CAPTURE_RERUN:-1}" != 0 ]; then
  while IFS= read -r take; do
    [ -f "$take/tracking.jc3trk" ] || continue
    echo "vr_launch.sh: exporting $take to Rerun (log: $take/rerun.log)" >&2
    nix-shell "$DIR/shell.nix" --run "cd '$DIR' && ./scripts/rerun_take.sh '$take'" \
      || echo "vr_launch.sh: the Rerun export of $take failed; see its rerun.log" >&2
  done < <(find "$JC3VR_SESSIONS_DIR" -mindepth 3 -maxdepth 3 -type d -path '*/recordings/*' \
    -newer "$LAUNCH_MARKER" | sort)
fi
exit "$status"
