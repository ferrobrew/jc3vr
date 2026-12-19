# Tracking recorder

The tracking recorder writes what the OpenXR runtime gives the mod each frame to a file, with the mod's own decisions beside it as events, so that a headset session can be studied afterwards without the game: printed, evaluated against the body rig offline, or scrubbed in Rerun beside the take's video. Recordings are evidence, not something to play back: the game is not deterministic, so the same input would not reproduce what followed.

The recorder is `crates/jc3vr-view/src/recorder/`, the format `crates/tracking-format/` (its own crate so host tools build it), the world samplers `crates/jc3vr-tooling/src/diagnostics/`, the controllers' notes `crates/jc3vr-body/src/controllers/telemetry/`, and the offline tools `tools/tracking-synth/`.

## Starting and stopping

By default, a session recording starts automatically on the first game update, regardless of `testing.enabled`. The payload's `auto-recording` Cargo feature controls startup recording ([capture.md](../capture.md#session-recording)); manual recording remains available when the feature is disabled. Its tracking half starts when a player character is available, under the same stamp as the video ([capture.md](../capture.md#session-recording)). F1 stops or restarts both. `testing.enabled` gates the request file. The game looks for `test_request.toml` in the configuration directory ([settings.md](../settings.md)) every second (every frame in a capture harness session), reads and deletes it, and acts on `command = "record"` or `"stop_recording"`; the capture harness's commands share the file ([fast-comparison.md](fast-comparison.md), [benchmark.md](benchmark.md)), and `testing.request_file` turns the watch off.

## What a recording holds

A recording needs a player character to mark its start at, and samples once per VR frame after the views are located and the controllers sampled. Each frame records what the mod published, not the runtime's raw answers: the eyes' poses and fields of view, both controllers' published frames (with the hand joints under `testing.record_hand_joints`), the semantic actions, the session state, the STAGE floor, and the recenters that took effect. The header holds the start marker, the build stamp, and the action schema's version.

Beside the frames the recording carries events (`tracking_format::event::EventKind`). The payload's enums are recorded as labels and nested values as `Debug` text, so the file does not change when the payload's types do. The ones a reader reaches for most:

- `controller_state`, once per game frame: the mode, the hands' IK, the aim rays, the rig's posture and root, where the cockpit sits in the world, the camera's tick poses and the rendered scene camera with the loading-view flag, how the view follows the body, the grapple, the vehicle with its condition and velocity, the firm ragdoll's spell, weight, and hips offset, and the proxy's support state. Its fields are separately read snapshots, not one instant.
- `pose`, twice per pose-finalization pass: Rico's bones before the HumanIK solves and after them and the mod's joint writes. The pre-IK sample is read at the solve gate after every supplier has queued its targets, with the solve step the pass ran at.
- `ik_body`, at each pose pass's solve gate since version 9: the IK body's state and stand-down reason, weights, FK pelvis and seeded hips, each foot's contact and target, the hip and ankle targets it applied, the solve's step and gaps, and the estimator's headings, age, and staleness.
- `rig` and `rig_config`: the grounded rig's inputs exactly as the payload built them and its outputs, so it can be replayed offline.
- `grip_acquisition`, `grip_release`, `gun_release`, and `throw`: why a grip took what it took ([physical-hands.md](../input/physical-hands.md#interaction-evidence)) and how each item left a hand.
- `bodies`, `held`, and `force`: the dynamic bodies near Rico, each hand's held body, and each velocity write or impulse the mod made with the source line that asked, so the mod's share of a body's motion can be told from the world's.
- `mod_bodies`, once per simulation step since version 9: the mod's own keyframed bodies, the torso capsules, sampled from their owner with their raw collision-filter words whatever their group, and their poses, orientations, and velocities.
- `diagnostic`: a refusal or another moment a playtest needs explained, written by `controllers::telemetry::report`, which logs the same text, so the log and the recording agree; or a sample of a continuous stream, written by `record` or a `Stream` ([The log and the recording](#the-log-and-the-recording)). A frame that hitched is one, with source `perf`: the frame timing's report of the frame's longest scopes, lock waits, and graphics card timing ([performance.md](../performance/performance.md#hitches)).
- `drawn_arms`, once per palette sequence the first eye draws since version 10: the joints of Rico's drawn arms (the shoulders, elbows, and wrists where the presentation's bone palette draws them) in model space, with the palette's sequence and the frame's interpolation fraction. Before version 10 the same joints were `presentation` diagnostics with the numbers as text.
- `settings`, every setting as TOML at the start and on each change, and `frame_timing`, the [frame breakdown](../performance/performance.md#the-frame-breakdown) each second.

### The log and the recording

The session log and the recording hold different things. The log is read first, in order, and keeps what happened: events, changes of state, refusals, warnings, and periodic summaries (the frame-loop health, the frame breakdown, the single-pass and shadow summaries). The recording keeps what ran: every per-frame and per-tick stream, as typed events where a stream has one (`controller_state`, `pose`, `drawn_arms`, `mod_bodies`) and as `diagnostic` samples where it has not. A line that would repeat every frame or tick is a stream and does not belong in the log, where it would bury the lines around it; the recording holds it with the frames it belongs to, and `tracking-synth dump` and the Rerun export show it.

`jc3vr_view::recorder::diagnostic` gives a producer three ways to say something, and `controllers::telemetry` re-exports them to the crates above the view:

- `report` is a moment: one log line and one `diagnostic` carrying the same text.
- `record` is a sample of a stream: the `diagnostic` alone, built only while a recording or the lookback collects.
- `Stream::sample` is a stream the log should still name the start of: every sample is recorded, and the first one after the stream has been quiet for the recorder tuning's `stream_quiet_s` is reported as well, so a run of per-tick samples is one log line and the recording's samples.

A stream with fields a reader plots or draws earns an event kind of its own rather than text (the drawn arms did, with version 10, since their text was 104,000 of the 18 December take's diagnostics and flooded the Rerun export's refusals). A new kind is added behind a version (`tracking_format::VERSION`, `event_codec`'s `*_VERSION` constants), with the encoder, the decoder, the bound check, a round-trip test and a test that the earlier container refuses it, and `dump` and the export taught to show it in the same change.

The file goes to `recordings/<stamp>/tracking.jc3trk` in the session folder ([sessions.md](../sessions.md)). A writer thread appends each frame with its events as one queue batch, so queue pressure drops whole batches, each counted as a dropped frame and marked by an input-loss boundary on the next batch; encoding and I/O errors are failures, not drops.

### Lookback

While motion controllers and the runtime are up, the recorder keeps the last batches, encoded once as a recording writes them, over the view tuning's `recorder.lookback_window_s` and a byte bound. "Save the last N s" in Tracking capture, or a take marker while no recording runs, writes it to `recordings/<stamp>/lookback.jc3trk`. Its times start where the window started, and when earlier batches were evicted the file opens with an input discontinuity.

### Input observations

The sampler captures the raw controls and the semantic actions in one unordered sync group, so neither the sampling order nor the runtime's change times say in which order buttons were pressed. History loss produces an explicit discontinuity rather than merged taps.

### File format

The format is a versioned wire format (`tracking_format::VERSION`): the magic `JC3VRTRK`, a `u16` version, the header, and then tagged, length-prefixed records, each batch an independent checksummed chunk stored with LZ4 when smaller. Each version keeps the previous one's layouts and adds fields behind a presence byte or new event kinds (version 10 added the drawn arms), so the reader accepts every version back to 1. A truncated final chunk keeps the complete ones before it, so a file cut off by a crash reads; any other malformed field is an error naming the field and its offset. The layouts are in `crates/tracking-format/src/codec.rs` and `event_codec/`. The payload converts its types to the crate's field by field, so a field added to a recorded type does not build until the format accounts for it.

## Offline tools

`tools/tracking-synth` reads any recording. On Linux it needs `--target x86_64-unknown-linux-gnu`, because the workspace builds for Windows by default; `--help` lists the commands.

- `dump` prints a recording, one line per frame and event or JSON with `--json`, over an inclusive `--from`/`--to` stretch given in recording seconds or as an OpenXR display time (`xr:<ns>`), the clock a video sidecar stamps its frames with. A `body_state` event prints its rule state by the name the mod recorded, or, when an older recording has only the hash, by the name the repository's `data/tooling/rule_state_names.toml` gives that hash (`state_names`); a hash outside the table prints as hex, and `export-rerun` labels the states the same way.
- `rig-eval` runs the grounded rig's solver (`body-rig`) over a recording and writes a CSV row per grounded frame, optionally fed the recorded rig inputs to diff against the rig the game ran ([rig.md](../body/rig.md#offline-evaluation), [ik-body.md](../body/ik-body.md#the-offline-replay)); `tools/analysis/plot_rig_eval.py` plots it.
- `export-rerun` and `scan-view` write a Rerun recording and scan the video for flashes ([rerun.md](rerun.md)).
- `estimate-body` runs the learned body estimator over a stretch ([body-estimator.md](../body/body-estimator.md)).

## Synthetic recordings

With no command, `tracking-synth` writes its built-in scripts to `target/tracking-synth/<script>.jc3trk` (`--list` names them), so the rig and the tools can be exercised without a headset; the files are regenerated, not committed. A script (`src/scripts.rs`) describes the player as a body with eased tracks, and the rig (`src/rig.rs`) poses a 1.8 m player and reads the devices off the skeleton, so evaluate with `rig-eval`'s default 1.8 m body. A synthetic recording is clean: no tracking loss, jitter, dropped frames, or hand joints.
