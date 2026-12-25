//! Extra views of the world: cameras besides the eyes, whose images a client puts on something in the
//! scene.
//!
//! This is the registry between the clients in the layers above and the render crate, which names
//! neither. A client registers once ([`register`]) with two functions:
//!
//! - [`request`](ViewClient::request) runs on the game thread before the engine's render update and
//!   answers what the client wants drawn this frame, or nothing ([`collect_requests`]);
//! - [`refine`](ViewClient::refine) runs on the draw thread just before the view is drawn, and brings
//!   the request up to date, so a view can follow something posed late in the frame.
//!
//! The render crate reads the dispatched frame's requests ([`requests`]), draws a few of the views each
//! frame, and publishes their images ([`publish_image`]). A consumer looks the image up by the client's
//! id ([`image`]); it carries the camera it was drawn with, since it may be frames old by then.
//!
//! A view shows models at the level of detail chosen for the eyes, which a zoomed view shows larger than
//! the eyes do. [`detail_zoom`] tells the hooks that choose the levels how much finer a model in such a
//! view's field has to be.

use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

pub use body_rig::math::Pose;
use glam::{Mat4, Vec3};
use jc3vr_core::render_frame::RenderFrameSlot;
use parking_lot::{Mutex, RwLock};
use windows::Win32::Graphics::Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D};

/// What names a client's view between the client, the render crate, and whoever shows the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ViewId(&'static str);

impl ViewId {
    /// An id, which no other client may use.
    pub const fn new(id: &'static str) -> Self {
        Self(id)
    }
}

/// A source of an extra view.
#[derive(Clone, Copy)]
pub struct ViewClient {
    pub id: ViewId,
    /// The client's name in the log.
    pub name: &'static str,
    /// What to draw for the frame being prepared, or `None` for nothing. Game thread.
    pub request: fn() -> Option<ViewRequest>,
    /// The request brought up to the frame being drawn, or `None` when the view is no longer wanted.
    /// Draw thread, just before the view is drawn.
    pub refine: fn(ViewRequest) -> Option<ViewRequest>,
}

impl ViewClient {
    /// `request` as the client wants it drawn now, if it still does and it can be.
    pub fn refined(&self, request: ViewRequest) -> Option<ViewRequest> {
        (self.refine)(request).filter(valid)
    }
}

/// What a client wants drawn.
#[derive(Clone, Copy, Debug)]
pub struct ViewRequest {
    /// The camera in the world, looking along its negative Z with Y up.
    pub pose: Pose,
    /// The vertical field of view the client shows, radians.
    pub fov_y: f32,
    /// The image's size, pixels. Its aspect ratio is the view's.
    pub size: [u32; 2],
    /// The near plane, metres, or `None` for the scene's.
    pub near: Option<f32>,
    pub exclude: Exclude,
    /// How much larger than life the client shows the view, for choosing its models' level of detail
    /// ([`detail_zoom`]).
    pub zoom: f32,
    /// How much wider than [`fov_y`](Self::fov_y) to draw, as a fraction of the field's half-width,
    /// to cover the camera's motion between the draw and the frame that shows it.
    pub margin: f32,
    /// Draw the view at most once every this many frames.
    pub rate: u32,
    /// Which view is drawn first when several are due: the highest.
    pub priority: i32,
    pub quality: ViewQuality,
    pub exposure: ViewExposure,
    /// How the engine picks the world it draws for this view rather than for the eyes, or `None` to leave
    /// it to them: the terrain, the vegetation, the roads, the lights, the particles, and the area the
    /// sun's shadows cover. A view that looks where the eyes do not needs it, and the eyes then lack what
    /// they see outside its field.
    pub world: Option<WorldPick>,
}

/// What a view's picture is exposed by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewExposure {
    /// The eyes' picture: a view of what is before them looks as it does to them.
    #[default]
    Eyes,
    /// The view's own: it looks somewhere brighter or darker than where the eyes are.
    Own,
}

/// How the engine picks its world for a view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldPick {
    /// How far behind the view's camera the picked field starts, metres. What the camera stands on, such
    /// as the vehicle around the player, is behind it, and is only updated and drawn while it is picked.
    pub behind_m: f32,
    /// The closed space the eyes are in, or `None` when they see out. Inside one they draw only the models
    /// that reach into it, and none of the world outside.
    pub enclosure: Option<Enclosure>,
}

/// A closed space: a box placed in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enclosure {
    pub pose: Pose,
    /// The box's lowest and highest corners in the space `pose` places.
    pub min: Vec3,
    pub max: Vec3,
    /// Whether the client draws the walls itself, so that the eyes leave out the models around them too and
    /// see only the player's own.
    pub own_walls: bool,
}

impl Enclosure {
    /// Whether `point`, in the world, is in the space.
    pub fn holds(&self, point: Vec3) -> bool {
        let at = self.pose.orientation.inverse() * (point - self.pose.position);
        at.cmpge(self.min).all() && at.cmple(self.max).all()
    }
}

/// The models a view leaves out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Exclude {
    /// The player's own body and what the player carries.
    pub player: bool,
    /// Any other model, by the address of its render info.
    pub model: Option<fn(info: usize) -> bool>,
}

/// The parts of the scene a view draws beyond the opaque world, its lights, and the sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewQuality {
    /// The marks and road markings projected onto surfaces.
    pub decals: bool,
    pub water: bool,
    /// Glass, particles, clouds, and the rest of what blends over the scene.
    pub transparents: bool,
    /// The ambient occlusion and the soft edges of the foliage.
    pub effects: bool,
}

impl ViewQuality {
    pub const FULL: Self = Self {
        decals: true,
        water: true,
        transparents: true,
        effects: true,
    };
}

/// The camera an image was drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewCamera {
    pub pose: Pose,
    /// The reverse-Z projection.
    pub projection: Mat4,
}

impl ViewCamera {
    /// The map from an offset from the camera's position, along the world's axes, to clip space.
    pub fn offset_view_projection(&self) -> Mat4 {
        self.projection * Mat4::from_quat(self.pose.orientation.inverse())
    }
}

/// A view's finished image, encoded for display as the eyes' final images are.
#[derive(Clone, Debug)]
pub struct ViewImage {
    pub texture: ID3D11Texture2D,
    pub shader_view: ID3D11ShaderResourceView,
    pub camera: ViewCamera,
    pub size: [u32; 2],
    /// What the scene's light was multiplied by for it.
    pub exposure: f32,
    /// The engine's index of the frame it was drawn on.
    pub frame: u32,
}

/// How many clients can register.
pub const MAX_CLIENTS: usize = 8;

/// The requests of one frame, by the client's place in registration order.
pub type Requests = [Option<ViewRequest>; MAX_CLIENTS];

/// Register a client. At startup, before the hooks install; a client past [`MAX_CLIENTS`] or with
/// another's id is refused with an error log.
pub fn register(client: ViewClient) {
    let taken = clients().any(|(_, registered)| registered.id == client.id);
    if taken || !CLIENTS.iter().any(|slot| slot.set(client).is_ok()) {
        tracing::error!(
            client = client.name,
            taken,
            "views: the client is not registered"
        );
    }
}

/// The registered clients, with the place each one's request takes in [`Requests`].
pub fn clients() -> impl Iterator<Item = (usize, &'static ViewClient)> {
    CLIENTS.iter().map_while(OnceLock::get).enumerate()
}

/// Ask every client what it wants drawn in the frame being prepared. Game thread, once per frame,
/// before the engine's render update.
pub fn collect_requests() {
    let mut requests: Requests = [None; MAX_CLIENTS];
    for (index, client) in clients() {
        requests[index] = (client.request)().filter(valid);
    }
    publish_detail(&requests);
    if requests.iter().any(Option::is_some) {
        REQUESTS.set(requests);
        REQUESTED.store(true, Ordering::Release);
    } else if REQUESTED.swap(false, Ordering::AcqRel) {
        REQUESTS.set(requests);
    }
}

/// The requests of the frame this thread draws, or `None` when there are none, which costs one load
/// while no client wants anything.
#[inline]
pub fn requests() -> Option<Requests> {
    if !REQUESTED.load(Ordering::Acquire) {
        return None;
    }
    REQUESTS
        .get()
        .filter(|requests| requests.iter().any(Option::is_some))
}

/// How much closer than it is a model at `centre`, reaching `radius` from it, should be taken to be when
/// its level of detail is chosen: the largest zoom among the views of the frame being prepared whose
/// field it may be in, or one. Any thread, during the engine's render update; costs one load while no
/// view is zoomed.
#[inline]
pub fn detail_zoom(centre: Vec3, radius: f32) -> f32 {
    if !ZOOMED.load(Ordering::Acquire) {
        return 1.0;
    }
    DETAIL
        .read()
        .iter()
        .flatten()
        .filter(|cone| cone.may_hold(centre, radius))
        .map(|cone| cone.zoom)
        .fold(1.0, f32::max)
}

/// Whether any view of the frame being prepared is zoomed.
#[inline]
pub fn detail_zoomed() -> bool {
    ZOOMED.load(Ordering::Acquire)
}

/// A zoomed view's field, as a round cone about its corners.
#[derive(Clone, Copy, Debug)]
struct DetailCone {
    apex: Vec3,
    forward: Vec3,
    /// The half-width at unit distance.
    tangent: f32,
    zoom: f32,
}

impl DetailCone {
    fn of(request: &ViewRequest) -> Option<Self> {
        let up = (request.fov_y * 0.5).tan() * (1.0 + request.margin);
        let right = up * request.size[0] as f32 / request.size[1] as f32;
        (request.zoom > 1.0 && request.zoom.is_finite()).then(|| Self {
            apex: request.pose.position,
            forward: request.pose.orientation * Vec3::NEG_Z,
            tangent: up.hypot(right),
            zoom: request.zoom,
        })
    }

    fn may_hold(&self, centre: Vec3, radius: f32) -> bool {
        let to = centre - self.apex;
        let along = to.dot(self.forward);
        let aside = (to - self.forward * along).length();
        // The side's distance is measured across the cone, a little less than along it.
        along > -radius && aside <= along.max(0.0) * self.tangent + radius * (1.0 + self.tangent)
    }
}

fn publish_detail(requests: &Requests) {
    let cones = requests.map(|request| request.as_ref().and_then(DetailCone::of));
    let zoomed = cones.iter().any(Option::is_some);
    if zoomed {
        *DETAIL.write() = cones;
    }
    ZOOMED.store(zoomed, Ordering::Release);
}

/// Publish `id`'s image, replacing its last. Draw thread.
pub fn publish_image(id: ViewId, image: ViewImage) {
    let mut images = IMAGES.lock();
    match images.iter_mut().find(|(held, _)| *held == id) {
        Some((_, held)) => *held = image,
        None => images.push((id, image)),
    }
}

/// `id`'s latest image.
pub fn image(id: ViewId) -> Option<ViewImage> {
    IMAGES
        .lock()
        .iter()
        .find(|(held, _)| *held == id)
        .map(|(_, image)| image.clone())
}

/// The latest image of any view, the most recently drawn first.
pub fn newest_image() -> Option<ViewImage> {
    IMAGES
        .lock()
        .iter()
        .map(|(_, image)| image)
        .max_by_key(|image| image.frame)
        .cloned()
}

/// Drop every image, so none outlives an eject.
pub fn release_images() {
    IMAGES.lock().clear();
}

/// Whether a request can be drawn at all.
fn valid(request: &ViewRequest) -> bool {
    request.pose.position.is_finite()
        && request.pose.orientation.is_finite()
        && request.fov_y > 0.0
        && request.fov_y < std::f32::consts::PI
        && request.margin >= 0.0
        && request.margin.is_finite()
        && request
            .near
            .is_none_or(|near| near > 0.0 && near.is_finite())
        && request.size.iter().all(|&side| side > 0)
}

static CLIENTS: [OnceLock<ViewClient>; MAX_CLIENTS] = [const { OnceLock::new() }; MAX_CLIENTS];

/// Whether the latest prepared frame has a request, so a frame without one is told apart by a load.
static REQUESTED: AtomicBool = AtomicBool::new(false);
static REQUESTS: RenderFrameSlot<Requests> = RenderFrameSlot::new();
/// The zoomed views' fields for the frame being prepared, and whether there are any.
static DETAIL: RwLock<[Option<DetailCone>; MAX_CLIENTS]> = RwLock::new([None; MAX_CLIENTS]);
static ZOOMED: AtomicBool = AtomicBool::new(false);
static IMAGES: Mutex<Vec<(ViewId, ViewImage)>> = Mutex::new(Vec::new());

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec3, Vec4};

    use super::*;

    fn request() -> ViewRequest {
        ViewRequest {
            pose: Pose::IDENTITY,
            fov_y: 0.1,
            size: [64, 32],
            near: None,
            exclude: Exclude::default(),
            zoom: 1.0,
            margin: 0.0,
            rate: 1,
            priority: 0,
            quality: ViewQuality::FULL,
            exposure: ViewExposure::Eyes,
            world: None,
        }
    }

    #[test]
    fn a_closed_space_holds_what_is_in_it_however_it_is_turned() {
        let space = Enclosure {
            pose: Pose {
                position: Vec3::new(100.0, 10.0, -50.0),
                orientation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            },
            min: Vec3::new(-1.0, 0.0, -3.0),
            max: Vec3::new(1.0, 2.0, 3.0),
            own_walls: false,
        };
        // Its long side lies along X in the world.
        assert!(space.holds(Vec3::new(102.5, 11.0, -50.0)));
        assert!(!space.holds(Vec3::new(100.0, 11.0, -47.5)));
        assert!(!space.holds(Vec3::new(100.0, 12.5, -50.0)));
    }

    #[test]
    fn requests_that_cannot_be_drawn_are_dropped() {
        assert!(valid(&request()));
        let refused = [
            ViewRequest {
                fov_y: 0.0,
                ..request()
            },
            ViewRequest {
                size: [64, 0],
                ..request()
            },
            ViewRequest {
                near: Some(0.0),
                ..request()
            },
            ViewRequest {
                margin: f32::NAN,
                ..request()
            },
            ViewRequest {
                pose: Pose {
                    position: Vec3::NAN,
                    ..Pose::IDENTITY
                },
                ..request()
            },
        ];
        for request in refused {
            assert!(!valid(&request), "{request:?}");
        }
    }

    /// The one test of the registry's statics: a request reaches the reader, and stopping clears it.
    #[test]
    fn a_request_is_read_until_its_client_stops() {
        static WANTED: AtomicBool = AtomicBool::new(false);
        let id = ViewId::new("test");
        let client = ViewClient {
            id,
            name: "test",
            request: || WANTED.load(Ordering::Relaxed).then(request),
            refine: Some,
        };
        register(client);
        register(client);
        assert_eq!(clients().count(), 1, "an id registers once");

        collect_requests();
        assert!(requests().is_none());
        WANTED.store(true, Ordering::Relaxed);
        collect_requests();
        assert_eq!(requests().unwrap()[0].unwrap().size, [64, 32]);
        WANTED.store(false, Ordering::Relaxed);
        collect_requests();
        assert!(requests().is_none());
    }

    #[test]
    fn only_a_zoomed_views_field_asks_for_detail() {
        let zoomed = ViewRequest {
            zoom: 4.0,
            size: [64, 64],
            ..request()
        };
        assert!(DetailCone::of(&request()).is_none());
        let cone = DetailCone::of(&zoomed).unwrap();
        assert!(cone.may_hold(Vec3::new(0.0, 0.0, -100.0), 1.0));
        // Half the field is 0.05 to a side at unit distance.
        assert!(cone.may_hold(Vec3::new(4.9, 4.9, -100.0), 0.0));
        assert!(!cone.may_hold(Vec3::new(9.0, 0.0, -100.0), 1.0));
        assert!(cone.may_hold(Vec3::new(9.0, 0.0, -100.0), 3.0));
        assert!(!cone.may_hold(Vec3::new(0.0, 0.0, 100.0), 1.0));
        assert!(cone.may_hold(Vec3::new(0.0, 0.0, 0.5), 1.0));
    }

    /// The camera looks along its negative Z: a point ahead lands at the centre of the image.
    #[test]
    fn a_point_ahead_projects_to_the_centre() {
        let camera = ViewCamera {
            pose: Pose {
                position: Vec3::new(5.0, 6.0, 7.0),
                orientation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            },
            projection: Mat4::perspective_infinite_reverse_rh(0.1, 1.0, 0.1),
        };
        let ahead = camera.pose.orientation * Vec3::NEG_Z * 10.0;
        let clip = camera.offset_view_projection() * Vec4::from((ahead, 1.0));
        assert!(clip.w > 0.0);
        assert!((clip.x / clip.w).abs() < 1e-5 && (clip.y / clip.w).abs() < 1e-5);
    }
}
