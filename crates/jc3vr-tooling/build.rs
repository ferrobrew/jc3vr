use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=JC3VR_FFMPEG_STATIC_DIR");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    if env::var_os("CARGO_FEATURE_STATIC_FFMPEG").is_none() {
        return;
    }
    let target = env::var("TARGET").expect("target triple");
    assert_eq!(
        target, "x86_64-pc-windows-msvc",
        "static-ffmpeg: only x86_64-pc-windows-msvc is supported"
    );
    assert!(
        !env::var("CARGO_CFG_TARGET_FEATURE")
            .unwrap_or_default()
            .split(',')
            .any(|feature| feature == "crt-static"),
        "static-ffmpeg: the libraries require the dynamic MSVC CRT"
    );
    let root = env::var_os("JC3VR_FFMPEG_STATIC_DIR")
        .or_else(|| env::var_os("FFMPEG_DIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ffmpeg-static")
        });
    let marker = root.join("jc3vr-build-id");
    println!("cargo:rerun-if-changed={}", marker.display());
    let id = std::fs::read_to_string(&marker).unwrap_or_else(|error| {
        panic!(
            "static-ffmpeg: {}: {error}; run scripts/ensure_ffmpeg_static.sh",
            marker.display()
        )
    });
    assert_eq!(
        id.trim(),
        "ffmpeg-7.1.3-openh264-2.6.0-jc3vr-static-v5",
        "static-ffmpeg: {} names another build configuration; run scripts/ensure_ffmpeg_static.sh",
        marker.display()
    );
    let lib = root.join("lib");
    println!("cargo:rustc-link-search=native={}", lib.display());
    for name in ["avformat", "avcodec", "swscale", "avutil"] {
        let archive = lib.join(format!("{name}.lib"));
        println!("cargo:rerun-if-changed={}", archive.display());
        assert!(
            archive.is_file(),
            "static-ffmpeg: {} is missing",
            archive.display()
        );
    }
    let openh264 = lib.join("openh264.lib");
    println!("cargo:rerun-if-changed={}", openh264.display());
    assert!(
        openh264.is_file(),
        "static-ffmpeg: {} is missing",
        openh264.display()
    );
    println!("cargo:rustc-link-lib=static=openh264");
    for name in ["mfuuid", "strmiids", "ole32", "user32", "bcrypt", "msvcprt"] {
        println!("cargo:rustc-link-lib={name}");
    }
}
