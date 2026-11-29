#!/bin/sh
# Checks, or writes, the comments in data/*/*.toml against the Rust doc comments on the structs that
# read them (docs/mod/tuning.md, "Documenting a value").
#
#   ./scripts/tuning_docs.sh check    exits nonzero on any drift or missing doc
#   ./scripts/tuning_docs.sh write    regenerates the file comments from the docs
#
# The docs are read from rustdoc's JSON output, which needs the nightly-only `--output-format json`.
# The layer crates target Windows, and rustdoc only has to type-check them, so the JSON is
# generated for the Windows target through the same xwin setup as the other scripts; the stable
# toolchain takes the unstable flag through RUSTC_BOOTSTRAP, so no nightly Windows target is needed.
# The tool itself is host-native.
set -e
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
cd "$repo"

# The JSON directory is shared, so two runs at once (two worktrees, or two agents) take turns.
if [ -z "$TUNING_DOCS_LOCKED" ] && command -v flock >/dev/null 2>&1; then
    mkdir -p target
    TUNING_DOCS_LOCKED=1 exec flock target/.tuning_docs.lock "$0" "$@"
fi

mode=${1:-check}
case "$mode" in
    check | write) ;;
    *)
        echo "usage: $0 <check|write>" >&2
        exit 2
        ;;
esac

target=x86_64-pc-windows-msvc
json_dir="target/$target/doc"
mkdir -p "$json_dir"
rm -f "$json_dir"/*.json

RUSTC_BOOTSTRAP=1 \
RUSTDOCFLAGS="-Z unstable-options --output-format json --document-private-items" \
    cargo xwin doc --xwin-cache-dir .xwin --target "$target" --no-deps --quiet \
    -p jc3vr-core -p jc3vr-input -p jc3vr-view -p jc3vr-render -p jc3vr-body -p jc3vr-weapons \
    -p jc3vr-physical -p jc3vr-vehicles -p jc3vr-grapple -p jc3vr-gameplay -p jc3vr-hud \
    -p jc3vr-tooling -p jc3vr-ui -p body-rig 2>/dev/null

cargo run --quiet -p tuning-docs --target x86_64-unknown-linux-gnu -- "$mode" --json-dir "$json_dir"
