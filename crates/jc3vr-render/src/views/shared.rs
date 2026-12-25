//! The world of a frame, picked for the camera of every view the frame draws.
//!
//! The engine picks the terrain, the vegetation, the roads, the far lights, the water boxes, the particles, and
//! the marks once a frame, with one camera: the eyes', or that of the view that has the world
//! ([`jc3vr_view::world_view`]). It asks two questions of that camera, whether one box is in its field
//! ([`Camera::IsBoxVisible`](jc3gi::camera::camera::Camera::IsBoxVisible)) and which boxes of a cull world
//! are ([`BFBCProcess`](jc3gi::graphics_engine::bfbc::BFBCProcess)). While a frame draws a view whose
//! camera looks elsewhere, the detours on both ([`crate::hooks::graphics_engine::scene::shared_cull`]) also
//! say yes to what that camera sees ([`sees`], [`cull`]), so one pick holds the world of them all.
//!
//! The models are left out of it. Each view finds its own ([`crate::views::own`]), and the eyes' lists of them
//! hold only what the eyes see.
//!
//! What only the other cameras see is in the eyes' lists too. It stays there: the blocks of the ground and the
//! plants do not tell where they are, and the GPU drops the ones out of the eyes' field.
//!
//! The other cameras' frusta travel with the parameters of a cull ([`mark`]), in the places of occluders the
//! engine does not use, since a cull can run later and on other threads than the call that asked for it.

use std::{
    mem::{MaybeUninit, offset_of},
    sync::atomic::{AtomicBool, Ordering},
};

use glam::Vec3;
use jc3gi::{
    camera::camera_manager::CameraManager,
    graphics_engine::bfbc::{
        BFBC_BATCH_BOXES, BFBC_CULLED, BFBCCalculateCameraFrustum, BFBCFrustumCullParameters,
        BFBCOccluderFrustum,
    },
};
use jc3vr_view::{views::Enclosure, vr::cull_projection_standard, world_view::WorldView};
use parking_lot::RwLock;

use crate::{
    tuning::RENDER,
    views::{
        MAX_DRAWN,
        cone::{PlacedBox, ViewCone},
        frame::Lens,
    },
};

/// Pick the world of the frame being prepared for `lenses` too, the fields of the views, less the ones that look at
/// nothing more than the camera it is picked with: `world`, or the eyes'. A view from inside `enclosure` sees
/// nothing of the world. Returns whether the world is picked for each. Game thread, every frame, before the
/// engine's render update.
pub(super) fn set(
    lenses: [Option<Lens>; MAX_DRAWN],
    world: Option<&WorldView>,
    enclosure: Option<&Enclosure>,
) -> [bool; MAX_DRAWN] {
    if lenses.iter().all(Option::is_none) && !any() {
        return [false; MAX_DRAWN];
    }
    let picked = match world {
        Some(world) => Some(ViewCone::through(world.world(), world.projection().into())),
        None => eyes(),
    };
    let reach = RENDER.get().views.shared_reach_m;
    let others =
        elsewhere(lenses, picked.as_ref(), enclosure, reach).map(|lens| lens.map(Other::new));
    let picked = others.map(|other| other.is_some());
    let count = picked.iter().filter(|&&picked| picked).count();
    *OTHERS.write() = others;
    if ANY.swap(count > 0, Ordering::AcqRel) != (count > 0) {
        tracing::info!(target: "views", cameras = count, "views: the world is picked for other cameras too");
    }
    picked
}

/// The ones of `lenses` that see some of the world that the field `picked` does not hold, from `reach` metres
/// out.
fn elsewhere(
    lenses: [Option<Lens>; MAX_DRAWN],
    picked: Option<&ViewCone>,
    enclosure: Option<&Enclosure>,
    reach: f32,
) -> [Option<Lens>; MAX_DRAWN] {
    lenses.map(|lens| {
        lens.filter(|lens| {
            let hidden = enclosure.is_some_and(|space| space.holds(lens.pose.position));
            let within = picked.is_some_and(|picked| {
                let near = lens.corners(reach);
                near.iter()
                    .all(|&at| picked.holds(at) && picked.holds_way(at - lens.pose.position))
            });
            !hidden && !within
        })
    })
}

/// Whether the world is picked for more than one camera. Costs one load.
#[inline]
pub(crate) fn any() -> bool {
    ANY.load(Ordering::Acquire)
}

/// Whether one of the other cameras sees any of the box from `min` to `max`. Any thread; costs one load
/// while there are none.
#[inline]
pub(crate) fn sees(min: Vec3, max: Vec3) -> bool {
    any() && {
        let bounds = PlacedBox::of_model(min, max, 0.0);
        OTHERS
            .read()
            .iter()
            .flatten()
            .any(|other| other.cone.touches(&bounds))
    }
}

/// Give a cull with `parameters` the other cameras' frusta along with its own, or none if there are none.
///
/// # Safety
///
/// `parameters` points at live parameters, which other threads at most read or mark meanwhile.
pub(crate) unsafe fn mark(parameters: *mut BFBCFrustumCullParameters) {
    // SAFETY: per this function's contract. Two threads that mark the same parameters write the same.
    unsafe {
        if !any() {
            unmark(parameters);
            return;
        }
        // The occluders of the camera's own cull come first.
        if (*parameters).m_FrustumCount as usize > FIRST_SLOT {
            return;
        }
        let others = *OTHERS.read();
        let mut count = 0;
        for (slot, other) in others.iter().flatten().enumerate() {
            (*parameters).m_OccluderFrustums[FIRST_SLOT + slot] = other.frustum;
            count += 1;
        }
        (*parameters).m_FrustumConditions[SUM_AT] =
            sum(&raw const (*parameters).m_OccluderFrustums[0]);
        (*parameters).m_FrustumConditions[MARK_AT] = MARK + count;
    }
}

/// Take the other cameras' frusta off `parameters` again.
///
/// # Safety
///
/// As for [`mark`].
pub(crate) unsafe fn unmark(parameters: *mut BFBCFrustumCullParameters) {
    // SAFETY: per this function's contract.
    unsafe {
        if marked(parameters) > 0 {
            (*parameters).m_FrustumConditions[MARK_AT] = 0;
        }
    }
}

/// Run `test`, the engine's frustum test of a batch of `count` boxes with the parameters and the boxes' words
/// it is given, so that a box passes when the camera of `parameters` or one of those they are marked with sees
/// it.
///
/// # Safety
///
/// `parameters` points at live parameters and `flags` at the words of `count` boxes, which nothing else uses
/// meanwhile, and `test` runs the engine's test on the boxes those are of.
pub(crate) unsafe fn cull(
    parameters: *const BFBCFrustumCullParameters,
    count: i32,
    flags: *mut u32,
    test: impl Fn(*const BFBCFrustumCullParameters, *mut u32),
) {
    // SAFETY: per this function's contract.
    let others = unsafe { marked(parameters) };
    let count = usize::try_from(count).unwrap_or(0);
    if others == 0 || !(1..=BFBC_BATCH_BOXES as usize).contains(&count) {
        test(parameters, flags);
        return;
    }
    // SAFETY: per this function's contract.
    let words = |at: *mut u32| unsafe { std::slice::from_raw_parts_mut(at, count) };
    let mut before = [0; BFBC_BATCH_BOXES as usize];
    before[..count].copy_from_slice(words(flags));
    test(parameters, flags);

    let mut alone = MaybeUninit::<BFBCFrustumCullParameters>::uninit();
    let alone = alone.as_mut_ptr();
    // SAFETY: `alone` is a live local, of which the test reads what is written here alone.
    unsafe {
        (&raw mut (*alone).m_FrustumCount).write(1);
        (&raw mut (*alone).m_FrustumConditions[0])
            .write(BFBCFrustumCullParameters::CONDITION_OUTSIDE);
    }
    let mut seen = [0; BFBC_BATCH_BOXES as usize];
    for slot in FIRST_SLOT..FIRST_SLOT + others {
        // Only what the cameras so far have culled is tested, and not what was culled before them.
        let mut left = false;
        for ((seen, &before), &now) in seen.iter_mut().zip(&before).zip(words(flags).iter()) {
            let again = now & BFBC_CULLED != 0 && before & BFBC_CULLED == 0;
            *seen = if again { before } else { BFBC_CULLED };
            left |= again;
        }
        if !left {
            return;
        }
        // SAFETY: as above; the slot holds the frustum the mark says it does.
        unsafe {
            (&raw mut (*alone).m_OccluderFrustums[0])
                .write((&raw const (*parameters).m_OccluderFrustums[slot]).read());
        }
        test(alone, seen.as_mut_ptr());
        for (now, &seen) in words(flags).iter_mut().zip(&seen) {
            if seen & BFBC_CULLED == 0 {
                *now &= !BFBC_CULLED;
            }
        }
    }
}

/// How many other cameras `parameters` are marked with. Costs one load for ones that are not.
///
/// # Safety
///
/// `parameters` points at live parameters.
unsafe fn marked(parameters: *const BFBCFrustumCullParameters) -> usize {
    // SAFETY: per this function's contract. The engine may have left the places it does not use unset, and any
    // bits are a value of them.
    unsafe {
        let count = (&raw const (*parameters).m_FrustumConditions[MARK_AT])
            .read_volatile()
            .wrapping_sub(MARK);
        if !(1..=MAX_DRAWN as i32).contains(&count) {
            return 0;
        }
        // Parameters on a stack can stand where marked ones stood before. Those had another camera.
        let own = sum(&raw const (*parameters).m_OccluderFrustums[0]);
        if (*parameters).m_FrustumConditions[SUM_AT] == own {
            count as usize
        } else {
            0
        }
    }
}

/// A sum that tells `frustum` from another.
///
/// # Safety
///
/// `frustum` points at a live frustum.
unsafe fn sum(frustum: *const BFBCOccluderFrustum) -> i32 {
    // SAFETY: per this function's contract.
    let planes = unsafe { (*frustum).m_Planes };
    planes.iter().fold(0_u32, |sum, value| {
        sum.rotate_left(5).wrapping_add(value.to_bits())
    }) as i32
}

/// A camera the world is picked for beside the engine's own.
#[derive(Clone, Copy)]
struct Other {
    cone: ViewCone,
    /// Its field as the engine's culls take one.
    frustum: BFBCOccluderFrustum,
}

impl Other {
    fn new(lens: Lens) -> Self {
        let camera = lens.world_view();
        let (view, projection) = (camera.view(), camera.projection());
        let mut frustum = MaybeUninit::<BFBCOccluderFrustum>::zeroed();
        // SAFETY: a pure function of the two matrices that writes the frustum, for which zeroes are a value.
        let frustum = unsafe {
            BFBCCalculateCameraFrustum(
                view.data.as_ptr(),
                projection.data.as_ptr(),
                frustum.as_mut_ptr(),
            );
            frustum.assume_init()
        };
        Self {
            cone: ViewCone::new(lens.pose.position, lens.pose.orientation, lens.tan),
            frustum,
        }
    }
}

/// The field the engine picks the eyes' world with, as far as it is known before the frame's camera is set: the
/// eyes', or the camera's own while no VR frame is rendering.
fn eyes() -> Option<ViewCone> {
    // SAFETY: the camera is live on the game thread between two updates.
    let camera = unsafe { CameraManager::get()?.m_ActiveCamera.as_ref()? };
    let projection = cull_projection_standard().unwrap_or(camera.m_ProjectionF);
    Some(ViewCone::through(
        camera.m_TransformF.into(),
        projection.into(),
    ))
}

static OTHERS: RwLock<[Option<Other>; MAX_DRAWN]> = RwLock::new([None; MAX_DRAWN]);
static ANY: AtomicBool = AtomicBool::new(false);

/// How many frustums the parameters of a cull hold, and how many conditions.
const FRUSTUMS: usize = (offset_of!(BFBCFrustumCullParameters, m_FrustumCount)
    - offset_of!(BFBCFrustumCullParameters, m_OccluderFrustums))
    / size_of::<BFBCOccluderFrustum>();
const CONDITIONS: usize =
    offset_of!(BFBCFrustumCullParameters, m_OccluderFrustums) / size_of::<i32>();

/// The place of the first of the other cameras' frustums, which are the last.
const FIRST_SLOT: usize = FRUSTUMS - MAX_DRAWN;
/// The place of [`BFBCFrustumCullParameters::m_FrustumConditions`] that says how many there are, and the one
/// that holds the sum of the frustum they stand beside.
const MARK_AT: usize = CONDITIONS - 1;
const SUM_AT: usize = CONDITIONS - 2;
/// What the mark counts from, which no condition of the engine's is near.
const MARK: i32 = 0x4a56_5200;

#[cfg(test)]
mod tests {
    use glam::Quat;
    use jc3vr_view::views::Pose;

    use super::*;

    /// Parameters whose frustums are told apart by the first number of each.
    fn parameters(own: f32, others: &[f32]) -> Box<BFBCFrustumCullParameters> {
        // SAFETY: the parameters are plain data that zeroes are a value of.
        let mut parameters: Box<BFBCFrustumCullParameters> =
            Box::new(unsafe { MaybeUninit::zeroed().assume_init() });
        parameters.m_FrustumCount = 1;
        parameters.m_OccluderFrustums[0].m_Planes[0] = own;
        for (slot, &other) in others.iter().enumerate() {
            parameters.m_OccluderFrustums[FIRST_SLOT + slot].m_Planes[0] = other;
        }
        // SAFETY: a live local.
        parameters.m_FrustumConditions[SUM_AT] =
            unsafe { sum(&raw const parameters.m_OccluderFrustums[0]) };
        parameters.m_FrustumConditions[MARK_AT] = MARK + others.len() as i32;
        parameters
    }

    /// The words of six boxes after a cull in which a camera sees the box of its own number, and the seventh's
    /// was culled before.
    fn culled(parameters: &BFBCFrustumCullParameters) -> Vec<u32> {
        let mut flags = vec![0, 0, 0, 0x10, 0, 0, BFBC_CULLED];
        let count = flags.len() as i32;
        let test = |parameters: *const BFBCFrustumCullParameters, flags: *mut u32| {
            // SAFETY: both are the live locals `cull` hands on.
            let (camera, flags) = unsafe {
                (
                    (&raw const (*parameters).m_OccluderFrustums[0].m_Planes[0]).read(),
                    std::slice::from_raw_parts_mut(flags, count as usize),
                )
            };
            for (index, word) in flags.iter_mut().enumerate() {
                if *word & BFBC_CULLED == 0 && index as f32 != camera {
                    *word |= BFBC_CULLED;
                }
            }
        };
        // SAFETY: live locals.
        unsafe { cull(parameters, count, flags.as_mut_ptr(), test) };
        flags
    }

    /// The world is picked for the views that see some of it that the camera it is picked with does not: not for
    /// one inside that field, nor for one in the closed space with the eyes.
    #[test]
    fn a_view_that_looks_elsewhere_has_the_world_picked_for_it() {
        let lens = |position: Vec3, yaw: f32, tan: f32| Lens {
            pose: Pose {
                position,
                orientation: Quat::from_rotation_y(yaw),
            },
            tan: [tan; 2],
            near: 0.1,
            far: 10_000.0,
        };
        let outside = Vec3::Y * 3.0;
        let world = lens(outside, 0.0, 1.0).world_view();
        let world = ViewCone::through(world.world(), world.projection().into());
        let cabin = Enclosure {
            pose: Pose::IDENTITY,
            min: Vec3::splat(-1.0),
            max: Vec3::splat(1.0),
            own_walls: true,
        };
        let behind = std::f32::consts::PI;
        let ahead = lens(outside, 0.0, 0.2);
        let aside = lens(outside, 0.7, 0.2);
        let rear = lens(outside, behind, 0.2);
        let scope = lens(Vec3::ZERO, behind, 0.2);
        let of = |lenses, picked, enclosure| {
            elsewhere(lenses, picked, enclosure, 5.0).map(|lens| lens.is_some())
        };
        assert_eq!(
            of(
                [Some(ahead), Some(rear), Some(scope)],
                Some(&world),
                Some(&cabin)
            ),
            [false, true, false]
        );
        assert_eq!(
            of([Some(aside), None, Some(scope)], Some(&world), None),
            [true, false, true]
        );
        assert_eq!(
            of([Some(ahead), None, None], None, None),
            [true, false, false]
        );
    }

    #[test]
    fn a_box_any_camera_sees_passes() {
        assert_eq!(
            culled(&parameters(1.0, &[3.0, 5.0])),
            [1, 0, 1, 0x10, 1, 0, 1]
        );
        assert_eq!(culled(&parameters(1.0, &[6.0])), [1, 0, 1, 0x11, 1, 1, 1]);
    }

    #[test]
    fn a_cull_without_a_mark_is_the_engines_own() {
        let mut parameters = parameters(1.0, &[3.0]);
        // SAFETY: a live local.
        unsafe { unmark(&raw mut *parameters) };
        assert_eq!(culled(&parameters), [1, 0, 1, 0x11, 1, 1, 1]);
    }

    /// Parameters that stand where marked ones stood have another camera, and the mark is not theirs.
    #[test]
    fn a_mark_belongs_to_one_camera() {
        let mut parameters = parameters(1.0, &[3.0]);
        parameters.m_OccluderFrustums[0].m_Planes[0] = 2.0;
        assert_eq!(culled(&parameters), [1, 1, 0, 0x11, 1, 1, 1]);
    }
}
