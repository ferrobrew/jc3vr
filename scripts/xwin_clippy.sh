#!/bin/sh
set -e
./scripts/ensure_ffmpeg_static.sh
cargo xwin clippy --xwin-cache-dir .xwin --target x86_64-pc-windows-msvc --all --all-targets -- -D warnings
