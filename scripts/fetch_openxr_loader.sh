#!/bin/sh
# Fetch the official Khronos OpenXR loader and stage it in the install root.
#
# The payload loads the OpenXR loader dynamically at runtime, from an `openxr_loader.dll` in the
# install root (the injector's working directory; `jc3vr_core::paths`), because the `openxr` crate's
# `static` feature does not cross-build on Linux -- see the note in `payload/Cargo.toml`. This script
# provides that DLL from a pinned, checksum-verified Khronos release, so it never has to be staged by
# hand and a clean rebuild can restore it in one command.
#
# The script is idempotent: when the staged DLL is already the pinned one it does nothing, and
# otherwise it reuses what `.openxr/` has cached, so only the first run needs the network.
# `scripts/vr_launch.sh` runs it before every launch.
#
#   scripts/fetch_openxr_loader.sh    # stage into the repository root
set -eu

# Pinned Khronos OpenXR-SDK release. The `OpenXR.Loader` NuGet package is the lean asset (just the
# binaries); the x64 desktop loader lives at the member below, and its own hash is pinned so a staged
# copy can be checked without the package. Bump all four together, from
# https://github.com/KhronosGroup/OpenXR-SDK-Source/releases.
VERSION=1.1.61
SHA256=f9d5b5fee7038c470c6f80cf7bec1b802b55050c11d4f11179dae36c10082dae
URL="https://github.com/KhronosGroup/OpenXR-SDK-Source/releases/download/release-${VERSION}/OpenXR.Loader.${VERSION}.nupkg"
MEMBER="native/x64/release/bin/openxr_loader.dll"
DLL_SHA256=0c262c9384be6bc82634e03a324e2344cdff41a4140fa8935891666184e8c596

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
cache="$repo/.openxr"
pkg="$cache/OpenXR.Loader.${VERSION}.nupkg"
dll="$cache/openxr_loader.dll"
staged="$repo/openxr_loader.dll"

# Whether the file $2 exists and has the SHA-256 $1.
matches() {
    [ -f "$2" ] && printf '%s  %s\n' "$1" "$2" | sha256sum -c - >/dev/null 2>&1
}

if matches "$DLL_SHA256" "$staged"; then
    exit 0
fi

if ! matches "$DLL_SHA256" "$dll"; then
    mkdir -p "$cache"

    # Download once, verified against the pinned hash. Re-fetch if the cached package is missing or
    # its hash no longer matches (a partial or corrupt download).
    if ! matches "$SHA256" "$pkg"; then
        echo "fetch_openxr_loader: downloading the OpenXR loader $VERSION" >&2
        curl -fSL --retry 3 -o "$pkg" "$URL"
        matches "$SHA256" "$pkg" || {
            echo "fetch_openxr_loader: checksum mismatch for $pkg (expected $SHA256)" >&2
            exit 1
        }
    fi

    # Extract the x64 desktop loader from the package (a NuGet package is a zip; there is no `unzip`
    # in the dev shell, so use Python, which the other tooling already relies on).
    python3 -I - "$pkg" "$MEMBER" "$dll" "$VERSION" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    try:
        data = z.read(sys.argv[2])
    except KeyError:
        sys.exit(f"fetch_openxr_loader: expected member {sys.argv[2]!r} not found in {sys.argv[1]}; "
                 f"the NuGet package layout may have changed in version {sys.argv[4]}")
with open(sys.argv[3], "wb") as f:
    f.write(data)
PY
    matches "$DLL_SHA256" "$dll" || {
        rm -f "$dll"
        echo "fetch_openxr_loader: checksum mismatch for the loader in $pkg (expected $DLL_SHA256)" >&2
        exit 1
    }
fi

# Stage in the install root, which is the repository root in a checkout.
cp "$dll" "$staged"
echo "fetch_openxr_loader: staged -> $staged" >&2
