#!/bin/sh
# Build the opt-in FFmpeg static libraries for the x86-64 Windows target.
#
# Linux and macOS hosts cross-compile with clang-cl against the cargo-xwin SDK; run inside the
# development shell after cargo-xwin has populated .xwin/xwin. Windows hosts build natively with
# the same clang-cl against the installed Windows SDK, which the compiler finds through the
# Visual Studio environment (INCLUDE and LIB); see scripts/ensure_ffmpeg_static.sh, which the CI
# job runs to provision a Windows host first. Both hosts assemble OpenH264's and FFmpeg's x86-64
# SIMD kernels with nasm, which the software encoder needs to keep up with a take.
# The output is a prototype, not an LGPL-compliant distribution package.
set -eu

version=7.1.3
sha256=f0bf043299db9e3caacb435a712fc541fbb07df613c4b893e8b77e67baf3adbe
openh264_version=2.6.0
openh264_sha256=558544ad358283a7ab2930d69a9ceddf913f4a51ee9bf1bfb9e377322af81a69
nvcodec_version=n12.0.16.1
nvcodec_sha256=37e31c7ed0c9bf2da74646a3ec426c38a6d29e60b1fb7bff3e03a99b9412e050
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/.." && pwd)
sdk="$repo/.xwin/xwin"
cache="$repo/target/ffmpeg-source"
output="$repo/target/ffmpeg-static"
archive="$cache/ffmpeg-$version.tar.xz"
openh264_archive="$cache/openh264-$openh264_version.tar.gz"
nvcodec_archive="$cache/nv-codec-headers-$nvcodec_version.tar.gz"

case "$(uname -s)" in
    Linux | Darwin) host=cross ;;
    MSYS* | MINGW* | CYGWIN* | Windows_NT) host=native ;;
    *) echo "ffmpeg static: unsupported host $(uname -s)" >&2; exit 1 ;;
esac

case "$host" in
    cross) tools_hint="enter nix-shell" ;;
    native) tools_hint="run scripts/ensure_ffmpeg_static.sh, which installs the MSYS2 packages the build needs" ;;
esac
for tool in clang-cl lld-link llvm-ar llvm-lib llvm-nm nasm pkg-config curl sha256sum tar make; do
    command -v "$tool" >/dev/null || { echo "ffmpeg static: missing $tool ($tools_hint)" >&2; exit 1; }
done
[ -n "${AMF_HEADERS:-}" ] && [ -d "$AMF_HEADERS/AMF" ] || {
    case "$host" in
        cross) echo "ffmpeg static: AMF_HEADERS is missing; enter nix-shell" >&2 ;;
        native) echo "ffmpeg static: AMF_HEADERS is missing; run scripts/ensure_ffmpeg_static.sh, which fetches the pinned headers" >&2 ;;
    esac
    exit 1
}
# On a cross host the SDK is pointed at explicitly; on a native one the Visual Studio environment
# (INCLUDE and LIB) already names the toolchain and the SDK, so no extra include or lib flags are
# emitted and the build is not marked as a cross build.
inc=
lib=
cross=
case "$host" in
    cross)
        [ -d "$sdk/crt/include" ] && [ -d "$sdk/sdk/lib/um/x86_64" ] || {
            echo "ffmpeg static: xwin SDK missing; run scripts/xwin_build.sh first" >&2; exit 1;
        }
        inc="-imsvc $sdk/crt/include -imsvc $sdk/sdk/include/ucrt -imsvc $sdk/sdk/include/um -imsvc $sdk/sdk/include/shared"
        lib="-libpath:$sdk/crt/lib/x86_64 -libpath:$sdk/sdk/lib/ucrt/x86_64 -libpath:$sdk/sdk/lib/um/x86_64"
        cross="--enable-cross-compile"
        ;;
    native)
        [ -n "${INCLUDE:-}" ] && [ -n "${LIB:-}" ] || {
            echo "ffmpeg static: INCLUDE and LIB do not name the Visual Studio toolchain and the Windows SDK; run the build inside a Visual Studio developer environment" >&2
            exit 1
        }
        ;;
esac
case "$repo" in *' '*) echo "ffmpeg static: paths containing spaces are not supported by FFmpeg configure" >&2; exit 1;; esac
mkdir -p "$cache"
if [ ! -f "$archive" ]; then
    tmp="$archive.part.$$"
    trap 'rm -f "$tmp"' EXIT HUP INT TERM
    curl -fL --retry 3 "https://ffmpeg.org/releases/ffmpeg-$version.tar.xz" -o "$tmp"
    printf '%s  %s\n' "$sha256" "$tmp" | sha256sum -c -
    mv "$tmp" "$archive"
    trap - EXIT HUP INT TERM
fi
printf '%s  %s\n' "$sha256" "$archive" | sha256sum -c -
if [ ! -f "$openh264_archive" ]; then
    tmp="$openh264_archive.part.$$"
    trap 'rm -f "$tmp"' EXIT HUP INT TERM
    curl -fL --retry 3 "https://codeload.github.com/cisco/openh264/tar.gz/refs/tags/v$openh264_version" -o "$tmp"
    printf '%s  %s\n' "$openh264_sha256" "$tmp" | sha256sum -c -
    mv "$tmp" "$openh264_archive"
    trap - EXIT HUP INT TERM
fi
printf '%s  %s\n' "$openh264_sha256" "$openh264_archive" | sha256sum -c -
if [ ! -f "$nvcodec_archive" ]; then
    tmp="$nvcodec_archive.part.$$"
    trap 'rm -f "$tmp"' EXIT HUP INT TERM
    curl -fL --retry 3 "https://github.com/FFmpeg/nv-codec-headers/archive/refs/tags/$nvcodec_version.tar.gz" -o "$tmp"
    printf '%s  %s\n' "$nvcodec_sha256" "$tmp" | sha256sum -c -
    mv "$tmp" "$nvcodec_archive"
    trap - EXIT HUP INT TERM
fi
printf '%s  %s\n' "$nvcodec_sha256" "$nvcodec_archive" | sha256sum -c -

work=$(mktemp -d "$repo/target/ffmpeg-build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT HUP INT TERM
tar -xf "$archive" -C "$work"
tar -xf "$openh264_archive" -C "$work"
tar -xf "$nvcodec_archive" -C "$work"
enc="-I$work/nv-codec-headers-$nvcodec_version/include -I$AMF_HEADERS"
openh264="$work/openh264"
mkdir -p "$openh264/include/wels" "$openh264/lib/pkgconfig" "$work/build"
# CFLAGS on the command line replaces every flag the makefile would add to it, so it restates the
# defines a release build with assembly gets: X86_ASM and HAVE_AVX2 select the nasm kernels (which
# USE_ASM assembles, as win64 objects for OS=msvc), and NDEBUG drops the asserts.
make -C "$work/openh264-$openh264_version" -j"${JC3VR_FFMPEG_JOBS:-4}" \
    OS=msvc ARCH=x86_64 CC=clang-cl CXX=clang-cl AR=llvm-lib USE_ASM=Yes \
    CFLAGS_OPT='-O2 -MD' \
    CFLAGS="-nologo -EHsc -D_VARIADIC_MAX=10 -DGENERATED_VERSION_HEADER -DX86_ASM -DHAVE_AVX2 -DNDEBUG -O2 -MD $inc" \
    openh264.lib
cp "$work/openh264-$openh264_version/openh264.lib" "$openh264/lib/"
cp "$work/openh264-$openh264_version/codec/api/wels/"*.h "$openh264/include/wels/"
cat > "$openh264/lib/pkgconfig/openh264.pc" <<EOF
prefix=$openh264
libdir=\${prefix}/lib
includedir=\${prefix}/include
Name: OpenH264
Description: OpenH264 static library
Version: $openh264_version
Libs: -L\${libdir} -lopenh264
Cflags: -I\${includedir}
EOF
nvcodec="$work/nv-codec-headers-$nvcodec_version"
mkdir -p "$nvcodec/pkgconfig"
cat > "$nvcodec/pkgconfig/ffnvcodec.pc" <<EOF
prefix=$nvcodec
includedir=\${prefix}/include
Name: ffnvcodec
Description: FFmpeg NVENC/CUVID headers
Version: ${nvcodec_version#n}
Cflags: -I\${includedir}
EOF
export PKG_CONFIG_PATH="$nvcodec/pkgconfig:$openh264/lib/pkgconfig"
unset PKG_CONFIG_LIBDIR
cd "$work/build"
"$work/ffmpeg-$version/configure" \
    --prefix="$output" --toolchain=msvc --cc=clang-cl --ld=lld-link \
    --ar=llvm-ar --nm=llvm-nm --arch=x86_64 --target-os=win64 $cross \
    --disable-autodetect --disable-everything --disable-programs \
    --disable-doc --disable-debug --disable-shared --enable-static --disable-network \
    --disable-avdevice --disable-avfilter --disable-swresample \
    --enable-avcodec --enable-avformat --enable-avutil --enable-swscale \
    --enable-mediafoundation --enable-ffnvcodec --enable-nvenc --enable-amf \
    --enable-libopenh264 --enable-encoder=aac,h264_mf,h264_nvenc,h264_amf,libopenh264 \
    --enable-protocol=file --enable-muxer=matroska --enable-demuxer=matroska \
    --extra-cflags="-MD $inc $enc" --extra-ldflags="$lib"
make -j"${JC3VR_FFMPEG_JOBS:-4}"
make install DESTDIR="$work/stage"
install="$work/stage$output"
for name in avcodec avformat avutil swscale; do
    cp "$install/lib/lib$name.a" "$install/lib/$name.lib"
done
cp ffbuild/config.mak "$install/config.mak"
cp "$work/ffmpeg-$version/COPYING.LGPLv2.1" "$install/"
cp "$work/openh264-$openh264_version/LICENSE" "$install/COPYING.OpenH264"
cp "$openh264/lib/openh264.lib" "$install/lib/"
printf '%s\n' "ffmpeg-$version-openh264-$openh264_version-jc3vr-static-v5" > "$install/jc3vr-build-id"
rm -rf "$output"
mv "$install" "$output"
echo "ffmpeg static: installed to $output" >&2
