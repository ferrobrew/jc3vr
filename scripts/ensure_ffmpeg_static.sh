#!/bin/sh
# Build the pinned static FFmpeg and OpenH264 libraries if they are not present.
set -e
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/.." && pwd)
expected=ffmpeg-7.1.3-openh264-2.6.0-jc3vr-static-v4
marker="$repo/target/ffmpeg-static/jc3vr-build-id"
if [ -f "$marker" ] && [ "$(cat "$marker")" = "$expected" ]; then
    exit 0
fi
exec "$here/build_ffmpeg_static.sh"
