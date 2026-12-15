#!/bin/sh
# Build the pinned static FFmpeg and OpenH264 libraries unless the current build is present.
#
# The check is one file read, so callers run this before every build that links the libraries; an
# older build, or none, is rebuilt. Linux hosts build through the nix dev shell, which provides the
# toolchain, nasm, and the AMF headers. Windows hosts build natively (the CI job does), and
# provision themselves first: MSYS2's build tools and nasm, and the pinned AMD AMF headers, which no
# package carries.
set -e
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/.." && pwd)
expected=ffmpeg-7.1.3-openh264-2.6.0-jc3vr-static-v5
marker="$repo/target/ffmpeg-static/jc3vr-build-id"
if [ -f "$marker" ] && [ "$(cat "$marker")" = "$expected" ]; then
    exit 0
fi

case "$(uname -s)" in
    MSYS* | MINGW* | CYGWIN* | Windows_NT)
        command -v pacman >/dev/null || {
            echo "ffmpeg static: pacman is not on PATH; the Windows build needs MSYS2 (the GitHub runner image ships it at C:\\msys64)" >&2
            exit 1
        }
        # make and pkgconf drive the build, nasm assembles the SIMD kernels, git fetches the AMF
        # headers below, and tar, xz, and gzip unpack the pinned sources; the rest are the POSIX
        # tools FFmpeg's configure and the openh264 makefile lean on.
        pacman -Sy --noconfirm --needed make pkgconf nasm git tar xz gzip gawk sed grep diffutils findutils which

        # The AMF headers the encoder's AMF path compiles against. The repository tarball is
        # several hundred megabytes, so fetch the include tree at the pinned v1.5.3 commit with a
        # sparse, blob-filtered clone instead.
        amf_commit=57ee0cfb0e1a08d9041f77435653794c1b012be0
        amf_dir="$repo/target/ffmpeg-source/amf-headers"
        if [ ! -d "$amf_dir/AMF" ]; then
            rm -rf "$amf_dir" "$amf_dir.tmp"
            git init -q "$amf_dir.tmp"
            git -C "$amf_dir.tmp" remote add origin https://github.com/GPUOpen-LibrariesAndSDKs/AMF.git
            git -C "$amf_dir.tmp" config core.sparseCheckout true
            echo "amf/public/include" > "$amf_dir.tmp/.git/info/sparse-checkout"
            git -C "$amf_dir.tmp" fetch -q --depth 1 --filter=blob:none origin "$amf_commit"
            git -C "$amf_dir.tmp" checkout -q FETCH_HEAD
            mkdir -p "$amf_dir"
            mv "$amf_dir.tmp/amf/public/include" "$amf_dir/AMF"
            rm -rf "$amf_dir.tmp"
        fi
        export AMF_HEADERS="$amf_dir"
        ;;
esac
exec "$here/build_ffmpeg_static.sh"
