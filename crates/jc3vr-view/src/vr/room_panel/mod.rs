//! The room-locked panel: full-screen UI with no world behind it (the boot, the legal screen, the
//! loads) presented as an OpenXR quad layer held in the tracking space.
//!
//! The panel the HUD draws into the eye images follows the game's render camera, which the game
//! owns through a load, and it updates only as often as the game renders. Through the stalls of a
//! load that is a face-locked picture at a third of the display's rate. A quad layer in the LOCAL
//! space is composited by the runtime at the display's rate from the latest head pose, and the
//! runtime keeps the last layers it was given through a missed frame, so the panel stays where it
//! is in the room. While it is shown no projection layer is submitted, so the headset sees black
//! behind it.
//!
//! The HUD decides whether it wants the room panel ([`RoomSource`], which it registers, since the
//! view crate cannot name it) and the placement keeps the panel in the room ([`placement`]). Each
//! rendered frame [`begin_frame`] publishes a [`RoomFrame`] for the draw task and the frame submit.
//! The HUD copies its texture into the quad's swapchain at the post-draw
//! ([`blit_room`]), and the submit ends the frame with the quad layer
//! ([`crate::vr::FrameContext`]). The eye images still get the panel, drawn through each eye's
//! located view ([`RoomFrame::eye_view_projection`]), so the recording and the desktop mirror show
//! what the headset shows.

pub mod placement;
mod target;

use std::{sync::OnceLock, time::Instant};

use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use jc3gi::types::math::Matrix4;
use jc3vr_core::render_frame::RenderFrameSlot;
use parking_lot::Mutex;
pub use target::blit_room;
pub(crate) use target::{arm, disarm, take_drawn};
use tracking_format::event::Diagnostic;

pub use crate::vr::room_panel::placement::{Layout, ReplacePolicy};
use crate::{
    recorder::{events, events::EventKind},
    vr::{
        EyeView,
        convert::{quat, vec3},
        head_tracked,
        room_panel::placement::{Event, Head, Placement},
    },
};

/// What the room panel asks of the HUD each rendered frame.
pub struct RoomSource {
    /// The panel to show in the room this frame, or `None` while the world is behind the UI (or
    /// there is no UI texture to show).
    pub request: fn() -> Option<RoomRequest>,
}

/// The panel the HUD wants in the room.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RoomRequest {
    /// The panel's height, metres.
    pub height_m: f32,
    /// The panel's width over its height.
    pub aspect: f32,
    /// The size of the quad layer's swapchain, pixels.
    pub texture_px: (u32, u32),
    /// How far away the panel stands and when it moves.
    pub layout: Layout,
}

/// Hand the room panel its source. Called once at install; a second one is ignored.
pub fn register_source(source: &'static RoomSource) {
    if SOURCE.set(source).is_err() {
        tracing::warn!(
            target: "vr",
            "room panel: a source is already registered; the new one is ignored"
        );
    }
}

/// Whether the room panel's source is registered.
pub fn source_registered() -> bool {
    SOURCE.get().is_some()
}

/// The room panel for one frame: where it stands in the tracking space, and the views to draw it
/// through into the eye images.
#[derive(Copy, Clone, Debug)]
pub struct RoomFrame {
    /// The panel's centre in the tracking space, metres.
    pub center: Vec3,
    /// The panel's orientation in the tracking space; its front faces along `rotation * +Z`.
    pub rotation: Quat,
    /// The panel's width and height, metres.
    pub size_m: Vec2,
    /// The fade's opacity, `0` (dark) to `1` (clear).
    pub opacity: f32,
    /// The quad layer's swapchain size, pixels.
    pub texture_px: (u32, u32),
    eyes: [RoomEye; 2],
}

/// One eye's located view: the eye's pose in the tracking space and the projection it renders
/// through.
#[derive(Copy, Clone, Debug)]
struct RoomEye {
    world: Mat4,
    projection: Mat4,
}

impl RoomFrame {
    /// The panel's corners in the tracking space: top left, top right, bottom left, bottom right,
    /// as the HUD's quad pass takes them.
    pub fn corners(&self) -> [Vec4; 4] {
        let right = self.rotation * Vec3::X;
        let up = self.rotation * Vec3::Y;
        let half = self.size_m * 0.5;
        [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .map(|(x, y)| (self.center + right * (x * half.x) + up * (y * half.y)).extend(1.0))
    }

    /// The view-projection that draws [`corners`](Self::corners) into `eye`'s image as the headset
    /// sees them, in the engine's matrix layout.
    pub fn eye_view_projection(&self, eye: usize) -> Matrix4 {
        let eye = self.eyes[eye.min(1)];
        Matrix4::from(eye.projection * eye.world.inverse())
    }
}

/// The room panel the frame being drawn shows, or `None` when it shows none. On the draw task this
/// is the dispatched frame's.
pub fn frame() -> Option<RoomFrame> {
    FRAME.get().flatten()
}

/// Decide, for the frame being prepared, whether the room panel is shown and where, from the
/// located `views`. Called on the game thread at the top of the render update.
pub(crate) fn begin_frame(views: &[EyeView; 2]) {
    crate::hooks::camera::note_game_state();
    let request = SOURCE
        .get()
        .and_then(|source| (source.request)())
        .filter(|_| head_tracked());
    let mut state = STATE.lock();
    let now = Instant::now();
    let dt = state
        .last_update
        .replace(now)
        .map_or(0.0, |last| now.duration_since(last).as_secs_f32().min(0.25));

    let Some(request) = request else {
        if state.shown {
            tracing::info!(target: "vr", "room panel: the full-screen UI left the room");
            note("left", None);
        }
        state.shown = false;
        state.placement.reset();
        FRAME.set(None);
        return;
    };
    if !state.shown {
        tracing::info!(
            target: "vr",
            width_px = request.texture_px.0,
            height_px = request.texture_px.1,
            distance_m = request.layout.distance_m,
            "room panel: the full-screen UI is held in the room"
        );
        note("shown", None);
    }
    state.shown = true;

    let [left, right] = views;
    let head = Head {
        position: 0.5 * (vec3(left.raw_pose.position) + vec3(right.raw_pose.position)),
        orientation: quat(left.raw_pose.orientation).slerp(quat(right.raw_pose.orientation), 0.5),
    };
    let placed = state.placement.update(head, dt, &request.layout);
    if let Some(event) = placed.event {
        log_event(event, head, &placed);
    }
    FRAME.set(Some(RoomFrame {
        center: placed.center,
        rotation: placed.rotation,
        size_m: Vec2::new(request.height_m * request.aspect, request.height_m),
        opacity: placed.opacity,
        texture_px: request.texture_px,
        eyes: views.map(|view| RoomEye {
            world: Mat4::from_rotation_translation(
                quat(view.raw_pose.orientation),
                vec3(view.raw_pose.position),
            ),
            projection: Mat4::from(view.projection.reverse_z),
        }),
    }));
}

/// Show no room panel for the frame being prepared: no frame renders.
pub(crate) fn clear_frame() {
    FRAME.set(None);
}

fn log_event(event: Event, head: Head, placed: &placement::Placed) {
    let (what, away_deg) = match event {
        Event::First => ("placed", None),
        Event::Replaced { away_deg } => ("moved", Some(away_deg)),
    };
    let yaw_deg = (placed.rotation * Vec3::Z)
        .x
        .atan2((placed.rotation * Vec3::Z).z);
    tracing::info!(
        target: "vr",
        centre = ?placed.center.to_array(),
        facing_yaw_deg = yaw_deg.to_degrees(),
        head = ?head.position.to_array(),
        away_deg,
        "room panel: the panel was {what}"
    );
    note(
        what,
        Some(format!(
            "centre={:?} facing_yaw_deg={:.1} head={:?}",
            placed.center.to_array(),
            yaw_deg.to_degrees(),
            head.position.to_array(),
        )),
    );
}

/// Note a room-panel change in the tracking recording, beside its log line.
fn note(what: &'static str, detail: Option<String>) {
    events::note_with(|| {
        EventKind::Diagnostic(Box::new(Diagnostic {
            source: "room_panel".into(),
            hand: None,
            what: what.into(),
            detail: detail.map(Into::into),
        }))
    });
}

/// The room panel's per-process state.
struct State {
    placement: Placement,
    /// When the panel was last updated, for the step the fade and the look-away time advance by.
    last_update: Option<Instant>,
    /// Whether the panel was shown at the last update, so each change logs once.
    shown: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    placement: Placement::new(),
    last_update: None,
    shown: false,
});

static SOURCE: OnceLock<&'static RoomSource> = OnceLock::new();

/// The frame's room panel, per frame so the draw task reads the frame it draws.
static FRAME: RenderFrameSlot<Option<RoomFrame>> = RenderFrameSlot::new();

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_at(center: Vec3, rotation: Quat) -> RoomFrame {
        RoomFrame {
            center,
            rotation,
            size_m: Vec2::new(4.0, 2.0),
            opacity: 1.0,
            texture_px: (1024, 512),
            eyes: [RoomEye {
                world: Mat4::IDENTITY,
                projection: Mat4::IDENTITY,
            }; 2],
        }
    }

    #[test]
    fn the_corners_span_the_size_about_the_centre() {
        let frame = frame_at(Vec3::new(0.0, 1.0, -5.0), Quat::IDENTITY);
        let [tl, tr, bl, br] = frame.corners();
        assert_eq!(tl.truncate(), Vec3::new(-2.0, 2.0, -5.0));
        assert_eq!(tr.truncate(), Vec3::new(2.0, 2.0, -5.0));
        assert_eq!(bl.truncate(), Vec3::new(-2.0, 0.0, -5.0));
        assert_eq!(br.truncate(), Vec3::new(2.0, 0.0, -5.0));
    }

    #[test]
    fn the_corners_turn_with_the_rotation() {
        let frame = frame_at(
            Vec3::ZERO,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        );
        let [tl, tr, ..] = frame.corners();
        assert!((tl.truncate() - Vec3::new(0.0, 1.0, 2.0)).length() < 1e-5);
        assert!((tr.truncate() - Vec3::new(0.0, 1.0, -2.0)).length() < 1e-5);
    }
}
