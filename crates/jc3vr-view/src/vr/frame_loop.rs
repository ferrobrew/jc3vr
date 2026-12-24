//! The per-frame OpenXR loop: [`frame_wait`] (`wait_frame` + `locate_views` and the controllers,
//! under the runtime state's brief lock), [`WaitedFrame::begin`] (`begin_frame`, taking the submit
//! side for the frame), the [`FrameContext`] that holds the submit side until the frame is
//! submitted, the per-eye views and swapchain images it hands to the blit, and the frame submit. The
//! session lifecycle around it lives in [`crate::vr::state`], the submit side in
//! [`crate::vr::submit`].

use std::{
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    time::Instant,
};

use anyhow::Context as _;
use jc3gi::camera::camera::Camera;
use jc3vr_core::{frame_timing, frame_timing::Slot};
use openxr as xr;
use parking_lot::MutexGuard;

use crate::{
    controllers::{
        origin_provenance,
        origin_provenance::{OriginEvidence, OriginUnavailable},
    },
    recorder::{CaptureSample, format::EyeSample},
    stereo::engine_context::EngineContext,
    vr::{
        Fov, FreezeMode, OffAxisProjection, VIEW_TYPE, VR_CONFIG, VrConfig, convert,
        convert::{posef, quat, vec3},
        harness,
        input::{
            config::{
                CONTROLLERS_ENABLED, HAPTICS_CONFIG, HapticOutput, INPUT_CONFIG, SamplingConfig,
            },
            flight_pose,
            flight_pose::LocatedHead,
            scripted,
            semantic::frame as input_frame,
        },
        live_tracking,
        live_tracking::LocatedTracking,
        pacing, pose_control,
        recenter::mid_pose,
        room_panel::RoomFrame,
        stage,
        state::{VrState, lock_state},
        submit::{Submitter, lock_submit},
        visibility_mask,
    },
};

/// Wait for the compositor's next frame and locate it: `wait_frame`, then `locate_views` and the
/// controllers at the predicted display time, under the runtime state's lock, which is released on
/// return. Returns `None` when no session is running or the wait failed (the caller then renders
/// flatscreen). The returned frame carries the per-eye poses (relative to the recenter baseline),
/// FOVs, off-axis projections, and the predicted display time, and must be begun
/// ([`WaitedFrame::begin`]) before the dispatches.
///
/// It may run while the previous frame's deferred tail still holds the submit side: OpenXR lets a
/// frame's `xrWaitFrame` follow the previous frame's `xrBeginFrame` without waiting for its
/// `xrEndFrame`. Called from the payload's `game_update_render`.
pub fn frame_wait() -> Option<WaitedFrame> {
    live_tracking::tracking_unavailable();
    let mut guard = lock_state();

    // No controller frame is sampled on either early return, so the last one published must not
    // keep standing for the controllers' state.
    if !guard.is_running() {
        flight_pose::unavailable();
        input_frame::clear();
        return None;
    }

    let cfg = VR_CONFIG.lock().clone();
    match guard.wait_frame(&cfg) {
        Ok(frame) => Some(WaitedFrame { frame: Some(frame) }),
        Err(e) => {
            flight_pose::unavailable();
            input_frame::clear();
            note_frame_begin_failure(&e);
            None
        }
    }
}

/// A frame the compositor has woken and the views are located for, not yet begun. Every waited
/// frame must be begun: the runtime blocks the next `xrWaitFrame` until it is, so dropping one
/// unbegun begins and ends it empty.
pub struct WaitedFrame {
    frame: Option<LocatedFrame>,
}

impl WaitedFrame {
    /// The frame's located views.
    pub fn located(&self) -> &LocatedFrame {
        self.frame
            .as_ref()
            .expect("a waited frame holds its data until it is begun")
    }

    /// Begin the frame: take the submit side, which blocks until the previous frame's deferred tail
    /// has submitted, and call `begin_frame`. Returns `None` when the session went away or the begin
    /// failed; the frame is then lost and the caller renders without submitting.
    pub fn begin(mut self) -> Option<FrameContext> {
        let frame = self.frame.take()?;
        let mut submit = lock_submit();
        let submitter = submit.as_mut()?;
        let begun = {
            let _timing = frame_timing::scope(Slot::VrBeginFrame);
            submitter
                .frame_stream
                .begin()
                .context("vr: begin_frame failed")
        };
        match begun {
            Ok(()) => {
                note_frame_begin_success();
                Some(FrameContext {
                    submit,
                    frame,
                    image_acquired: false,
                    room: None,
                })
            }
            Err(e) => {
                note_frame_begin_failure(&e);
                None
            }
        }
    }
}

impl Drop for WaitedFrame {
    fn drop(&mut self) {
        if self.frame.is_none() {
            return;
        }
        tracing::warn!(target: "vr", "a waited frame was dropped unbegun; ending it empty");
        if let Some(frame) = self
            .frame
            .take()
            .map(|frame| WaitedFrame { frame: Some(frame) })
            && let Some(frame) = frame.begin()
            && let Err(e) = frame.frame_end()
        {
            tracing::warn!(target: "vr", "ending an abandoned frame failed: {e:#}");
        }
    }
}

/// Record a successful frame begin, logging the end of a failure streak.
fn note_frame_begin_success() {
    // Recovered from a failure streak (if any): report how long it lasted, mirroring the transition
    // log below so the two bracket the outage in the log.
    if FRAME_BEGIN_FAILING.swap(false, Ordering::Relaxed) {
        let frames = FRAME_BEGIN_FAIL_COUNT.swap(0, Ordering::Relaxed);
        tracing::info!(target: "vr", frames, "frame begin recovered");
    }
}

/// Record a failed frame wait or begin.
fn note_frame_begin_failure(e: &anyhow::Error) {
    let count = FRAME_BEGIN_FAIL_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    // This runs once a frame, so a session state that fails `wait_frame`/`begin_frame` persistently
    // (rather than a one-off) would otherwise flood the log at the frame rate and scroll the actual
    // diagnosis out of view. Log in full at the transition into the failure streak, then only a
    // periodic reminder (roughly once a second at a 90 Hz frame rate) while it continues;
    // [`FRAME_BEGIN_FAILING`] resets on recovery.
    if !FRAME_BEGIN_FAILING.swap(true, Ordering::Relaxed) {
        tracing::warn!(target: "vr", "frame begin failed: {e:#}");
    } else if count.is_multiple_of(90) {
        tracing::warn!(target: "vr", count, "frame begin still failing: {e:#}");
    }
}

/// Run an OpenXR call that may record on the engine's immediate context under the engine's context
/// mutex. The runtime's D3D11 client works on the context it was given, the game's immediate
/// context, when it acquires, releases, and submits images (copies, flushes, and fence signals), and
/// the frame tail makes those calls while the next frame's render update may be issuing the engine's
/// own context work, which takes the same mutex call by call.
fn under_engine_context<R>(f: impl FnOnce() -> R) -> R {
    match EngineContext::get() {
        Some(context) => context.with_lock(|_| f()),
        None => f(),
    }
}

/// How old the head pose a frame was rendered from is when the frame is submitted: the time from
/// its `locate_views` to its `xrEndFrame`, summed over the submitted frames that located one, and
/// their count, since the payload loaded. A sampler takes the difference of two readings.
pub fn pose_age_totals() -> (u64, u64) {
    (
        POSE_AGE_NS.load(Ordering::Relaxed),
        POSE_AGES.load(Ordering::Relaxed),
    )
}

static POSE_AGE_NS: AtomicU64 = AtomicU64::new(0);
static POSE_AGES: AtomicU64 = AtomicU64::new(0);

/// A per-eye view for the frame in flight: pose relative to the recenter baseline, the raw HMD FOV,
/// and the off-axis projection built from it (both depth conventions, see [`crate::vr::projection`]).
#[derive(Copy, Clone)]
pub struct EyeView {
    /// The eye pose (position + orientation) relative to the recenter baseline, in the cockpit
    /// frame. When no baseline is set this is the raw LOCAL-space pose. This drives the *game camera*
    /// (so recentering re-orients the game world); it is NOT the compositor submission pose.
    pub pose: xr::Posef,
    /// The raw located eye pose in LOCAL space (before rebasing), i.e. where the eye actually is. This
    /// is the pose submitted to the compositor's projection layer: the layer is composited in LOCAL
    /// space, so its pose must describe the eye's true position, or the compositor reprojects the image
    /// to a plane offset by the recenter baseline. Equal to [`pose`](Self::pose) until the first
    /// recenter.
    pub(crate) raw_pose: xr::Posef,
    /// The eye's field of view, as reported by `locate_views`.
    pub fov: xr::Fovf,
    /// The off-axis projection for [`fov`](Self::fov). Write its
    /// [`standard_depth`](OffAxisProjection::standard_depth) into `m_Projection` before
    /// `SetupRenderCamera` (`docs/engine/rendering/rendering.md` §2.7).
    pub projection: OffAxisProjection,
}

/// A swapchain image reference for one eye, handed to the per-eye blit. The swapchain is a single
/// 2-slice texture array; both eyes share the same acquired texture and are distinguished by
/// [`array_index`](Self::array_index). The texture is runtime-owned -- wrap it borrowed (no `AddRef`)
/// and do not release it.
#[derive(Copy, Clone)]
pub struct EyeImage {
    /// The acquired swapchain texture (`ID3D11Texture2D`), as a raw COM pointer. Wrap with
    /// `ID3D11Texture2D::from_raw` borrowed for the blit; the runtime owns it.
    pub texture: *mut std::ffi::c_void,
    /// The array slice for this eye (`0` = left, `1` = right).
    pub(crate) array_index: u32,
    /// The swapchain's DXGI format, so the per-eye blit can build a matching view / conversion.
    pub format: u32,
}

/// The frame in flight, begun. Holds the submit side ([`crate::vr::submit`]) until it is consumed by
/// [`frame_end`], on the game thread or the deferred tail, so the next frame's `begin_frame` cannot
/// overtake this frame's `end_frame`. Carries the per-eye views and the predicted display time;
/// exposes the swapchain acquire/release the per-eye blit needs.
///
/// [`frame_end`]: Self::frame_end
pub struct FrameContext {
    submit: MutexGuard<'static, Option<Submitter>>,
    frame: LocatedFrame,
    image_acquired: bool,
    /// The room panel this frame submits in place of the world layer, once its quad swapchain
    /// image is acquired.
    room: Option<RoomPanel>,
}

/// The room panel's part of a frame: the panel, and where its quad swapchain image is in its
/// acquire, blit, and release.
struct RoomPanel {
    frame: RoomFrame,
    /// Whether the quad swapchain's image is acquired and not yet released.
    image_acquired: bool,
    /// Whether the HUD's texture was copied into the image, so the layer has something to show.
    drawn: bool,
}

impl FrameContext {
    /// Whether the runtime wants the scene rendered this frame. When `false` the caller should skip
    /// rendering and call [`frame_end`](Self::frame_end) to submit an empty frame (the runtime is
    /// idle/occluded).
    pub fn should_render(&self) -> bool {
        self.frame.should_render
    }

    /// The frame's located views.
    pub fn located(&self) -> &LocatedFrame {
        &self.frame
    }

    /// Acquire and wait on the stereo swapchain image (created lazily on first use). Call once per
    /// frame before rendering; the two eyes are array slices of the returned image
    /// ([`eye_image`](Self::eye_image)). No-op if already acquired this frame.
    pub fn acquire(&mut self) -> anyhow::Result<()> {
        if self.image_acquired {
            return Ok(());
        }
        let cfg = VR_CONFIG.lock().clone();
        let _timing = frame_timing::scope(Slot::VrSwapchainWait);
        let submitter = self.submitter()?;
        under_engine_context(|| submitter.acquire_swapchain_image(&cfg))?;
        self.image_acquired = true;
        self.frame.image_ever_acquired = true;
        Ok(())
    }

    /// The swapchain image for `eye` (`0` = left, `1` = right), valid only between [`acquire`] and
    /// [`release`]. `None` until [`acquire`] has run. The per-eye blit copies the game's captured eye
    /// texture into this image's `array_index` slice.
    ///
    /// [`acquire`]: Self::acquire
    /// [`release`]: Self::release
    pub(crate) fn eye_image(&self, eye: usize) -> Option<EyeImage> {
        if !self.image_acquired {
            return None;
        }
        let sc = self.submit.as_ref()?.swapchain.as_ref()?;
        Some(EyeImage {
            texture: sc.acquired_texture()?,
            array_index: eye as u32,
            format: sc.format,
        })
    }

    /// Show the room panel `frame` in place of the world layer: acquire its quad swapchain image
    /// (creating the swapchain at the panel's size when it is new or has changed) and return it.
    /// The HUD copies its texture into it during the draw ([`crate::vr::blit_room`]), and the
    /// submit releases it ([`release_room`](Self::release_room)).
    pub(crate) fn acquire_room(&mut self, frame: RoomFrame) -> anyhow::Result<EyeImage> {
        let size = frame.texture_px;
        let submitter = self.submitter()?;
        under_engine_context(|| submitter.acquire_room_image(size))?;
        let image = {
            let sc = submitter
                .room_swapchain
                .as_ref()
                .context("vr: the room panel's swapchain is gone")?;
            EyeImage {
                texture: sc
                    .acquired_texture()
                    .context("vr: the room panel's swapchain has no image acquired")?,
                array_index: 0,
                format: sc.format,
            }
        };
        self.room = Some(RoomPanel {
            frame,
            image_acquired: true,
            drawn: false,
        });
        Ok(image)
    }

    /// The room panel this frame shows, once [`acquire_room`](Self::acquire_room) has run.
    pub(crate) fn room(&self) -> Option<&RoomFrame> {
        self.room.as_ref().map(|room| &room.frame)
    }

    /// Record whether the HUD's texture reached the room panel's image.
    pub(crate) fn set_room_drawn(&mut self, drawn: bool) {
        if let Some(room) = self.room.as_mut() {
            room.drawn = drawn;
        }
    }

    /// Drop the room panel from the frame once its image is released, so a frame whose HUD copy
    /// did not land falls back to the world layer.
    pub(crate) fn clear_room(&mut self) {
        self.room = None;
    }

    /// Release the room panel's quad swapchain image after the blit. No-op if not acquired.
    pub(crate) fn release_room(&mut self) -> anyhow::Result<()> {
        if !self.room.as_ref().is_some_and(|room| room.image_acquired) {
            return Ok(());
        }
        let submitter = self.submitter()?;
        under_engine_context(|| submitter.release_room_image())?;
        if let Some(room) = self.room.as_mut() {
            room.image_acquired = false;
        }
        Ok(())
    }

    /// Release the swapchain image after the blit. No-op if not acquired.
    pub fn release(&mut self) -> anyhow::Result<()> {
        if !self.image_acquired {
            return Ok(());
        }
        let submitter = self.submitter()?;
        under_engine_context(|| submitter.release_swapchain_image())?;
        self.image_acquired = false;
        Ok(())
    }

    /// End the frame: submit the room panel's quad layer when the frame showed it and its HUD copy
    /// landed, else the world projection layer (or an empty frame when
    /// [`should_render`](Self::should_render) is false or the world image was never acquired), and
    /// consume the context, releasing the submit side.
    pub(crate) fn frame_end(mut self) -> anyhow::Result<()> {
        // Release any still-held image before submitting, so a caller that forgot to release does
        // not deadlock the swapchain.
        if self.image_acquired {
            self.release()?;
        }
        self.release_room()?;
        let kind = frame_layer(
            self.frame.should_render,
            self.room.as_ref().map(|room| room.drawn),
            self.frame.image_ever_acquired,
        );
        let layers = match (&self.room, kind) {
            (Some(room), FrameLayer::Room) => Layers::Room(&room.frame),
            (_, FrameLayer::World) => Layers::World,
            _ => Layers::Empty,
        };
        let submit_world = matches!(layers, Layers::World);
        let _timing = frame_timing::scope(Slot::VrEndFrame);
        let submitter = self
            .submit
            .as_mut()
            .context("vr: the session's submit side is gone")?;
        let ended = under_engine_context(|| end_frame(submitter, &self.frame, layers));
        if submit_world
            && ended.is_ok()
            && let Some(located_at) = self.frame.located_at
        {
            let age = u64::try_from(located_at.elapsed().as_nanos()).unwrap_or(u64::MAX);
            POSE_AGE_NS.fetch_add(age, Ordering::Relaxed);
            POSE_AGES.fetch_add(1, Ordering::Relaxed);
        }
        ended
    }

    fn submitter(&mut self) -> anyhow::Result<&mut Submitter> {
        self.submit
            .as_mut()
            .context("vr: the session's submit side is gone")
    }
}

impl LocatedFrame {
    /// Whether the runtime wants the scene rendered this frame.
    pub fn should_render(&self) -> bool {
        self.should_render
    }

    /// The predicted display time for this frame.
    pub(crate) fn predicted_display_time(&self) -> xr::Time {
        self.predicted_display_time
    }

    /// The per-eye view (pose relative to the recenter baseline, FOV, off-axis projection). `eye` is
    /// `0` (left) or `1` (right).
    pub fn eye_view(&self, eye: usize) -> EyeView {
        self.eyes[eye]
    }
}

/// Whether the last located views had a valid pose, so a tracking loss and its recovery log once
/// each.
static HEAD_TRACKED: AtomicBool = AtomicBool::new(true);

/// Whether the last located views had a valid position and orientation.
#[inline]
pub fn head_tracked() -> bool {
    HEAD_TRACKED.load(Ordering::Relaxed)
}

/// Whether the frame loop is currently in a `wait_frame`/`begin_frame` failure streak, so repeated
/// failures log a transition and a recovery instead of one line per frame. See the rate-limiting
/// comment in [`note_frame_begin_failure`].
static FRAME_BEGIN_FAILING: AtomicBool = AtomicBool::new(false);
/// Frames lost to the current (or, once recovery is logged, the just-ended) frame-begin failure
/// streak. Paired with [`FRAME_BEGIN_FAILING`].
static FRAME_BEGIN_FAIL_COUNT: AtomicU32 = AtomicU32::new(0);

/// A frame's located views and the runtime's verdict on it, captured by [`frame_wait`] and carried
/// by the [`WaitedFrame`] and then the [`FrameContext`].
pub struct LocatedFrame {
    predicted_display_time: xr::Time,
    should_render: bool,
    eyes: [EyeView; 2],
    /// Whether the swapchain image was acquired at some point this frame (so `frame_end` knows
    /// whether a world layer can be submitted).
    image_ever_acquired: bool,
    /// When the views were located, for the pose's age at the submit; `None` when none were.
    located_at: Option<Instant>,
}

impl VrState {
    /// Wait for a frame and locate the per-eye views, re-based into the cockpit frame. Updates the
    /// latest head pose (for [`crate::vr::recenter`](mod@crate::vr::recenter)) from the mid-eye pose.
    fn wait_frame(&mut self, cfg: &VrConfig) -> anyhow::Result<LocatedFrame> {
        flight_pose::unavailable();
        let _timing = frame_timing::scope(Slot::VrBeginFrame);
        let session = self
            .session
            .as_mut()
            .context("vr: no session for frame begin")?;

        // The real compositor pacing wait, isolated from the lock block above and the pose location
        // below: at a frame rate under the compositor's, this should return near-instantly (we are
        // the slow one), so a large value here is genuine reclaimable slack, not our own cost.
        let frame_state = {
            #[cfg(feature = "profiler")]
            puffin::profile_scope!("xrWaitFrame");
            let _timing = frame_timing::scope(Slot::VrWaitFrame);
            let started = Instant::now();
            let frame_state = session.frame_wait.wait().context("vr: wait_frame failed")?;
            pacing::note_wait(
                started.elapsed(),
                frame_state.predicted_display_time.as_nanos(),
                frame_state.predicted_display_period.as_nanos(),
            );
            frame_state
        };

        let (near_clip, far_clip) =
            crate::hooks::camera::main_camera_planes_or(Camera::DEFAULT_FAR_PLANE);

        let mut eyes = [EyeView {
            pose: xr::Posef::IDENTITY,
            raw_pose: xr::Posef::IDENTITY,
            fov: xr::Fovf {
                angle_left: 0.0,
                angle_right: 0.0,
                angle_up: 0.0,
                angle_down: 0.0,
            },
            projection: OffAxisProjection::new(
                Fov {
                    left: 0.0,
                    right: 0.0,
                    up: 0.0,
                    down: 0.0,
                },
                near_clip,
                far_clip,
            ),
        }; 2];

        let mut head_pose = None;
        let mut head_tracked = false;
        let mut located = false;
        let mut flight_head = None;
        let mut body_head = None;
        let origin_readiness = self
            .origin_reference_space
            .prepare(frame_state.predicted_display_time.as_nanos());
        let mut tracking_origin = OriginEvidence::Unavailable(OriginUnavailable::SourceAbsent);
        let mut located_at = None;
        if frame_state.should_render {
            tracking_origin = origin_provenance::begin(origin_readiness);
            let (view_flags, mut views) = session
                .handle
                .locate_views(
                    VIEW_TYPE,
                    frame_state.predicted_display_time,
                    &session.local,
                )
                .context("vr: locate_views failed")?;
            located_at = Some(Instant::now());
            scripted::hold_head(&mut views, self.baseline, Instant::now());
            // Without a valid position the views' positions are undefined, so the head pose stays
            // unpublished: the recenter keeps the last tracked pose, and the STAGE head height keeps
            // the last tracked height, rather than either taking whatever the runtime returns while
            // tracking is lost. Both follow the head again on the first tracked frame.
            let tracked = view_flags.contains(
                xr::ViewStateFlags::POSITION_VALID | xr::ViewStateFlags::ORIENTATION_VALID,
            );
            head_tracked = tracked;
            if HEAD_TRACKED.swap(tracked, Ordering::Relaxed) != tracked {
                if tracked {
                    tracing::info!(target: "vr", "head tracking: the view pose is valid again");
                } else {
                    tracing::warn!(
                        target: "vr",
                        flags = ?view_flags,
                        "head tracking: the view pose is not valid; holding the last head height",
                    );
                }
            }
            if views.len() >= 2 {
                head_pose = tracked.then(|| mid_pose(views[0].pose, views[1].pose));
                // The compositor submission poses. While a freeze diagnostic holds the render still,
                // the image is no longer rendered from where the head is, so the pair latched at
                // freeze time is submitted instead of the live one -- otherwise the runtime keeps
                // reprojecting a static image toward the moving head and the headset view warps even
                // though nothing in the render moved (see `pose_control::submission_poses`).
                let raw_poses =
                    pose_control::submission_poses(cfg.freeze_mode != FreezeMode::Off, || {
                        [views[0].pose, views[1].pose]
                    });
                for ((eye, view), raw_pose) in eyes.iter_mut().zip(views.iter()).zip(raw_poses) {
                    let pose = match self.baseline {
                        Some(b) => b.rebase(view.pose),
                        None => view.pose,
                    };
                    *eye = EyeView {
                        pose,
                        raw_pose,
                        fov: view.fov,
                        projection: OffAxisProjection::new(
                            fov_from_xr(view.fov),
                            near_clip,
                            far_clip,
                        ),
                    };
                }
                flight_head = Some(LocatedHead {
                    eyes: eyes.map(|eye| eye.pose),
                    flags: view_flags,
                    display_time_ns: frame_state.predicted_display_time.as_nanos(),
                });
                body_head = Some(LocatedTracking {
                    head: mid_pose(eyes[0].pose, eyes[1].pose),
                    flags: view_flags,
                    display_time_ns: frame_state.predicted_display_time.as_nanos(),
                    origin: tracking_origin,
                    cockpit_from_local: self.baseline.map_or(xr::Posef::IDENTITY, |baseline| {
                        baseline.rebase(xr::Posef::IDENTITY)
                    }),
                });
                located = true;
            }
        }
        let flight_head = flight_pose::begin_located(flight_head);
        if located {
            log_located_views_once(&eyes);
            visibility_mask::refresh(&session.handle, [eyes[0].fov, eyes[1].fov]);
            substitute_headset_rig(&mut eyes, near_clip, far_clip);
        }

        if let Some(p) = head_pose {
            self.latest_head_pose = Some(p);
        }
        stage::locate_head(
            &session.handle,
            &session.local,
            session.stage.as_ref(),
            frame_state.predicted_display_time,
            head_pose,
        );

        // The controllers are sampled at the same predicted display time and re-based against the
        // same baseline as the eye views, so a hand and the head it is drawn beside agree.
        if let Some(input) = self.input.as_mut() {
            // One slot lock at a time: a guard in a struct literal lives to the statement's end.
            let enabled = *CONTROLLERS_ENABLED.lock();
            let input_config = *INPUT_CONFIG.lock();
            let haptics = *HAPTICS_CONFIG.lock();
            let sampling = SamplingConfig {
                enabled,
                input: input_config,
                haptics: HapticOutput {
                    enabled: haptics.enabled,
                    intensity: haptics.intensity,
                },
            };
            let _timing = frame_timing::scope(Slot::VrInput);
            let sampled = input.update(
                &session.handle,
                &session.local,
                frame_state.predicted_display_time,
                self.baseline,
                &sampling,
                flight_head,
            );
            tracking_origin = if sampled.is_some() {
                tracking_origin.finish()
            } else {
                OriginEvidence::Unavailable(OriginUnavailable::SourceAbsent)
            };
            if let Some(head) = body_head.as_mut() {
                head.origin = tracking_origin;
            }
            live_tracking::publish_tracking(body_head, sampled);
        } else {
            flight_pose::unavailable();
        }

        // After the controllers, so the frame records what the input update published.
        crate::recorder::capture(capture_sample(
            frame_state.predicted_display_time,
            frame_state.should_render,
            head_tracked,
            located.then_some(&eyes),
        ));

        Ok(LocatedFrame {
            predicted_display_time: frame_state.predicted_display_time,
            should_render: frame_state.should_render,
            eyes,
            image_ever_acquired: false,
            located_at,
        })
    }
}

/// Which layer a frame submits.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum FrameLayer {
    /// No layer: the runtime shows black.
    Empty,
    /// The world projection layer over the stereo swapchain.
    World,
    /// The room panel's quad layer, and no world layer.
    Room,
}

/// Choose the frame's layer: a drawn room panel submits the quad layer alone; a panel whose HUD
/// copy did not land falls back to the world layer when its eyes were blitted.
fn frame_layer(
    should_render: bool,
    room_drawn: Option<bool>,
    image_ever_acquired: bool,
) -> FrameLayer {
    match (should_render, room_drawn, image_ever_acquired) {
        (true, Some(true), _) => FrameLayer::Room,
        (true, _, true) => FrameLayer::World,
        _ => FrameLayer::Empty,
    }
}

/// What a frame submits.
enum Layers<'a> {
    /// No layer: the runtime shows black.
    Empty,
    /// The world projection layer over the stereo swapchain.
    World,
    /// The room panel's quad layer, and no world layer.
    Room(&'a RoomFrame),
}

/// End the frame, submitting the layers `layers` names. Borrows the submit side's fields disjointly
/// so a layer can reference its swapchain and the layer space while the frame stream is borrowed
/// mutably.
fn end_frame(session: &mut Submitter, frame: &LocatedFrame, layers: Layers) -> anyhow::Result<()> {
    let blend_mode = session.blend_mode;
    match layers {
        Layers::Empty => {
            return session
                .frame_stream
                .end(frame.predicted_display_time, blend_mode, &[])
                .context("vr: end_frame (empty) failed");
        }
        Layers::Room(room) => return end_frame_room(session, frame, room),
        Layers::World => (),
    }

    let sc = session
        .swapchain
        .as_ref()
        .context("vr: no swapchain for world layer")?;
    let extent = xr::Extent2Di {
        width: sc.width as i32,
        height: sc.height as i32,
    };
    let rect = xr::Rect2Di {
        offset: xr::Offset2Di { x: 0, y: 0 },
        extent,
    };
    // Submit the RAW located eye poses (where the eyes actually are in LOCAL space), not the
    // rebased poses that drive the game camera. The projection layer is composited in LOCAL space,
    // so the compositor treats the submitted pose as the image's viewpoint and reprojects to the
    // real eye; feeding it the rebased pose displaces the image by the recenter baseline (the
    // floating, angled plane after F7). The recenter is already baked into the rendered content
    // via the game camera, so the compositor must see the true eye pose here.
    let views = [
        xr::CompositionLayerProjectionView::new()
            .pose(frame.eyes[0].raw_pose)
            .fov(frame.eyes[0].fov)
            .sub_image(
                xr::SwapchainSubImage::new()
                    .swapchain(&sc.handle)
                    .image_array_index(0)
                    .image_rect(rect),
            ),
        xr::CompositionLayerProjectionView::new()
            .pose(frame.eyes[1].raw_pose)
            .fov(frame.eyes[1].fov)
            .sub_image(
                xr::SwapchainSubImage::new()
                    .swapchain(&sc.handle)
                    .image_array_index(1)
                    .image_rect(rect),
            ),
    ];
    let layer = xr::CompositionLayerProjection::new()
        .space(&session.layer_space)
        .views(&views);
    session
        .frame_stream
        .end(frame.predicted_display_time, blend_mode, &[&layer])
        .context("vr: end_frame failed")
}

/// End the frame with the room panel's quad layer alone, held in the layer space. The runtime
/// composites it from its own head pose each display refresh, and keeps it through a frame the
/// game misses.
fn end_frame_room(
    session: &mut Submitter,
    frame: &LocatedFrame,
    room: &RoomFrame,
) -> anyhow::Result<()> {
    let blend_mode = session.blend_mode;
    let sc = session
        .room_swapchain
        .as_ref()
        .context("vr: no swapchain for the room panel")?;
    let rect = xr::Rect2Di {
        offset: xr::Offset2Di { x: 0, y: 0 },
        extent: xr::Extent2Di {
            width: sc.width as i32,
            height: sc.height as i32,
        },
    };
    let layer = xr::CompositionLayerQuad::new()
        .space(&session.layer_space)
        .eye_visibility(xr::EyeVisibility::BOTH)
        .sub_image(
            xr::SwapchainSubImage::new()
                .swapchain(&sc.handle)
                .image_array_index(0)
                .image_rect(rect),
        )
        .pose(posef(room.center, room.rotation))
        .size(xr::Extent2Df {
            width: room.size_m.x,
            height: room.size_m.y,
        });
    session
        .frame_stream
        .end(frame.predicted_display_time, blend_mode, &[&layer])
        .context("vr: end_frame (room panel) failed")
}

/// The frame loop's record of a frame, for the tracking recorder.
fn capture_sample(
    display_time: xr::Time,
    should_render: bool,
    head_tracked: bool,
    located: Option<&[EyeView; 2]>,
) -> CaptureSample {
    CaptureSample {
        display_time_ns: display_time.as_nanos(),
        should_render,
        head_tracked,
        eyes: located.map(|eyes| eyes.map(|eye| eye_sample(&eye))),
    }
}

fn eye_sample(eye: &EyeView) -> EyeSample {
    EyeSample {
        pose: convert::pose(eye.pose),
        fov: [
            eye.fov.angle_left,
            eye.fov.angle_right,
            eye.fov.angle_up,
            eye.fov.angle_down,
        ],
    }
}

/// Log the runtime's per-eye views the first time a frame locates them: each eye's field of view and
/// its turn from the mid-eye head pose, and the distance between the eyes. The headset's own view
/// geometry is otherwise recorded nowhere, and it is what a headset-like rig in the visual harness
/// approximates.
fn log_located_views_once(eyes: &[EyeView; 2]) {
    if VIEWS_LOGGED.swap(true, Ordering::Relaxed) {
        return;
    }
    let head = mid_pose(eyes[0].raw_pose, eyes[1].raw_pose);
    let head_orientation = quat(head.orientation);
    let ipd_mm =
        1000.0 * (vec3(eyes[1].raw_pose.position) - vec3(eyes[0].raw_pose.position)).length();
    for (eye, view) in eyes.iter().enumerate() {
        let turn = head_orientation.inverse() * quat(view.raw_pose.orientation);
        let (yaw, pitch, roll) = turn.to_euler(glam::EulerRot::YXZ);
        tracing::info!(
            target: "vr",
            eye,
            fov_left_deg = view.fov.angle_left.to_degrees(),
            fov_right_deg = view.fov.angle_right.to_degrees(),
            fov_up_deg = view.fov.angle_up.to_degrees(),
            fov_down_deg = view.fov.angle_down.to_degrees(),
            yaw_deg = yaw.to_degrees(),
            pitch_deg = pitch.to_degrees(),
            roll_deg = roll.to_degrees(),
            ipd_mm,
            "located view: the runtime's field of view and turn from the head for this eye",
        );
    }
}

/// Whether [`log_located_views_once`] has logged, so the views are recorded once per process.
static VIEWS_LOGGED: AtomicBool = AtomicBool::new(false);

/// Substitute the visual harness's headset-like rig for the located views, while a configuration
/// names one: each eye's pose about the located head (the cockpit and the raw poses alike, so the
/// compositor is handed the views the eyes were rendered for), its field of view, and its
/// projection. Everything downstream then sees the rig.
fn substitute_headset_rig(eyes: &mut [EyeView; 2], near_clip: f32, far_clip: f32) {
    let Some(rig) = harness::headset_substitute() else {
        return;
    };
    let head = mid_pose(eyes[0].pose, eyes[1].pose);
    let raw_head = mid_pose(eyes[0].raw_pose, eyes[1].raw_pose);
    let cockpit = rig.substitute(vec3(head.position), quat(head.orientation));
    let raw = rig.substitute(vec3(raw_head.position), quat(raw_head.orientation));
    for ((eye, cockpit), raw) in eyes.iter_mut().zip(cockpit).zip(raw) {
        eye.pose = posef(cockpit.position, cockpit.orientation);
        eye.raw_pose = posef(raw.position, raw.orientation);
        eye.fov = xr::Fovf {
            angle_left: cockpit.fov.left,
            angle_right: cockpit.fov.right,
            angle_up: cockpit.fov.up,
            angle_down: cockpit.fov.down,
        };
        eye.projection = OffAxisProjection::new(cockpit.fov, near_clip, far_clip);
    }
}

/// Convert an `xr::Fovf` (radian half-angles) into a [`Fov`] for the projection builder.
fn fov_from_xr(fov: xr::Fovf) -> Fov {
    Fov {
        left: fov.angle_left,
        right: fov.angle_right,
        up: fov.angle_up,
        down: fov.angle_down,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missed_room_panel_copy_falls_back_to_the_blitted_world_layer() {
        assert_eq!(frame_layer(true, Some(true), false), FrameLayer::Room);
        assert_eq!(frame_layer(true, Some(false), true), FrameLayer::World);
        assert_eq!(frame_layer(true, None, true), FrameLayer::World);
        assert_eq!(frame_layer(true, Some(false), false), FrameLayer::Empty);
        assert_eq!(frame_layer(false, Some(true), true), FrameLayer::Empty);
    }
}
