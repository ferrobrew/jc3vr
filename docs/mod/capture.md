# Session capture

A session recording's video is made inside the game process: the payload packs both eyes into one frame on the GPU, reads it back without stalling, and encodes H.264 with AAC audio from the default output into the take's `video.mkv`. The encoder and muxer are linked into the payload, so no capture host or external `ffmpeg` process is required. The payload writes a per-frame pose sidecar that lines up with the video.

The payload side is `crates/jc3vr-tooling/src/recorder/`. `scripts/build_ffmpeg_static.sh` builds the pinned LGPL FFmpeg and OpenH264 libraries that the in-process encoder links.

## Session recording

By default, a session recording starts automatically on the first game update, regardless of `testing.enabled`. The payload's `auto-recording` Cargo feature controls this startup behavior, and `in-process-recording` enables the static encoder; both are default features. Build `jc3vr_payload` with `--no-default-features --features jc3vr_payload/profiler,jc3vr_payload/in-process-recording` to disable only the automatic start, or pass `--no-auto-recording` to `scripts/vr_launch.sh` for the same build. Manual recording remains available in either build. Video starts immediately; tracking starts under the same stamp when a player character is available. The session recording contains a video take and a tracking recording ([testing/recorder.md](testing/recorder.md)) in one `recordings/<stamp>/` folder ([sessions.md](sessions.md)). F1 stops or restarts both, as do Numpad / through the director's keymap and the Video feature's button. There is no video-only recording. When the encoder cannot open, the session carries on as tracking only and the Video feature says why. Neither half has a length limit or grows in memory with the take. Video begins after the first eye views arrive, so the first rendered frames may precede the video.

The two halves line up by the OpenXR predicted display time, which the sidecar's `predicted_display_time_ns` and the tracking frames' `display_time_ns` share; `tracking-synth dump --from xr:<ns>` prints the tracking around a sidecar frame.

Every route to a take marker (F2, the headset chord, the director's Numpad 3 and Mark buttons) drops it into whatever records, and with no tracking recording running also saves the tracking lookback to `recordings/<stamp>/lookback.jc3trk`, so a moment is kept even when nothing records. The headset chord is described in [input/bindings.md](input/bindings.md#chords). A marker goes into the take's sidecar while a video take runs and into the session's `markers.jsonl` otherwise, and into the tracking timeline as a `take_marker` event while tracking collects, so the copies join by `index` and `stamp`.

## What the video shows

The take shows both eyes as the headset receives them, side by side at the Video feature's eye width, or with the right eye at half size for a machine that cannot keep up. The eyes are captured after the HUD, the panels, and the in-world overlays are drawn into them, so the clean view ([hud.md](hud.md)) at the everything scope takes those out of the footage; the desktop scope affects only the mirror window.

## The in-process capture

On the render thread, once both eyes' captures hold the frame and a stream frame is due, one fullscreen pass (`recorder/convert/`) packs both eyes into planar 4:2:0 YUV in a single texture. It is copied into a ring of staging textures, and the one written two captures earlier is mapped without waiting; if its copy has not completed, the previous image repeats rather than stalling.

The stream holds a constant rate by the wall clock (`recorder/pacing.rs`): a frame that owes no stream frame is not captured, and a frame the writer's queue cannot take passes its debt to the next, so the video stays as long as the take and in step with the captured audio. The readback and encode are the cost to watch; growing dropped counters in the Video feature mean the encoder or its queue cannot keep up, and a narrower eye width is the lever.

## Encoding and the take

The encoder (`recorder/encoder.rs`) tries NVIDIA NVENC, AMD AMF, Intel Quick Sync, Media Foundation's H.264 transform, and OpenH264, using the first that opens, and writes AAC in Matroska. The static build enables NVENC, AMF, and Media Foundation; Quick Sync needs Intel's Windows oneVPL dispatcher and is not built. OpenH264, the software encoder, runs on as many threads as `recording.encoder_threads` in `data/tooling/tooling.toml` allows, no more than the machine's processors and OpenH264's own limit of four, and cuts each frame into one slice per thread so the threads share it. The session log names the encoder that opened, with OpenH264's thread and slice counts. Its writer thread owns FFmpeg, so the render thread only queues converted frames. Audio comes from WASAPI loopback of the default output (`recorder/audio/`), is downmixed to stereo f32, and is placed on the take's timeline with silence for gaps. The video bitrate and the AAC bitrate are tuning values in `data/tooling/tooling.toml`; the audio uses the default output's mix rate.

Under Proton Experimental, NVENC, AMF, and Media Foundation fail to open: `nvcuda.dll` is unavailable, `amfrt64.dll` is unavailable, and the Media Foundation transform cannot be created. OpenH264 then encodes the take. The same failure occurs under the project's Wine 11 prefix. Native Linux NVENC works on the test GPU, but that is the host API, not the Windows DLL path the payload calls. The tested Proton runtime therefore records in software.

The software encoder's speed comes from its SIMD kernels, which the static build assembles with nasm for both OpenH264 and FFmpeg, and from its threads. The ignored `encoder_throughput` test in `recorder/encoder.rs` measures it on the full-size side-by-side stream (two 1920-wide eyes, 3840x1908, 30 fps, at the take's bitrate) panning across a synthetic scene; run it with `scripts/xwin_test.sh -p jc3vr-tooling --features static-ffmpeg --lib encoder_throughput -- --ignored --nocapture`. On the test machine under wine, OpenH264 encodes about 75 frames per second on four threads and 27 on one, and without the kernels about 30 and 12. In a take the game's own threads compete for the processors, so the margin over the stream's rate is what keeps fresh frames from being refused.

The take thread (`recorder/take/`) writes the sidecar and owns the writer. The writer opens the encoder once the render thread publishes the first eye views' format, then encodes each queued frame in order.

## Files and alignment

A take writes into its `recordings/<stamp>/` folder:

- `frames.jsonl`, the sidecar: a line per rendered frame with both eyes' located pose in LOCAL space, their fields of view, and the clocks, plus marker lines.
- `frame_map.jsonl`: the sidecar frame each video frame shows.
- `video.mkv` (Matroska, so a take cut short by a crash plays up to the cut) and `stream.json`, the encoder's metadata with the video's first-frame wall clock.

Video frame `n` is `frame_map.jsonl`'s `stream_frame` `n`, at `n / frame_rate` seconds. The take markers give a second reference.

## Operating it

`scripts/build_ffmpeg_static.sh` builds the static FFmpeg libraries: Linux hosts cross-compile against the cargo-xwin SDK once it is present, inside the nix shell, which provides nasm and the rest of the toolchain, and Windows hosts build natively against the installed Windows SDK inside a Visual Studio developer environment. `scripts/ensure_ffmpeg_static.sh` runs the build when the libraries are missing or the tree's `jc3vr-build-id` names another build, and otherwise returns at once; on Windows it first installs MSYS2's make, pkg-config, and nasm and fetches the pinned AMF headers. The CI Checks job runs it, as do `scripts/xwin_build.sh`, `scripts/xwin_test.sh`, and `scripts/xwin_clippy.sh`, and on Linux `scripts/vr_launch.sh` runs it before every payload build, so a changed build recipe rebuilds the tree at the next launch. Recording starts automatically; F1 stops or restarts it. The Video feature and the Status page show the encoder, the audio state, the counters, and any refusal. To export a finished take for Rerun and scan its view, run `scripts/rerun_take.sh <take folder>` by hand ([testing/rerun.md](testing/rerun.md)).

## Distribution

The encoder statically links FFmpeg (LGPL 2.1 or later) and OpenH264 (BSD). A distributed payload needs the license texts, the exact corresponding source and build configuration, and a practical way for a recipient to relink the payload against modified LGPL components. `scripts/build_ffmpeg_static.sh` copies the FFmpeg and OpenH264 licenses and records its configuration, but it does not package those materials or a relinking route. Cisco's H.264 patent-pool coverage applies to Cisco's own OpenH264 binary and not automatically to a library built from source; review the patent terms before distributing a build.
