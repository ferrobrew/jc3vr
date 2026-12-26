//! The reload's model parts: each hand's gun's action part where its travel has it, and the round
//! (a magazine, a cartridge, a pod, or a rocket) carried in the hand that took it from the pouch.
//! The input tick publishes what to draw ([`publish`]), each part with the weapon it belongs to.
//! The late update of the held gun's parts ([`jc3vr_body::controllers::hands::parts`]) asks for each
//! separate part's matrix ([`adjust`]) on the render thread, and the gun's own skeleton takes the
//! pump or the bolt bone from [`bone_part`] and a revolver's crane and cylinder from
//! [`cylinder_part`] ([`crate::controllers::weapons::reload::bones`]).
//!
//! A magazine in the hand is an instance of the gun's spare magazine model
//! ([`crate::controllers::weapons::pouch_models::hand_tick`]), placed each frame at the matrix
//! [`held_round_matrix`] gives, so the gun keeps its own magazine part until that magazine leaves
//! it. A round with no such model (the UPU-210's cartridge, a launcher's rocket or pod, or a
//! magazine whose gun has no spare magazine model) is the gun's own round part, moved into the
//! hand at the same matrix.
//!
//! The game moves a separate slide itself: its barrel recoil component pushes the part back along
//! its own Z axis by a share of its travel ([`BarrelRecoilWeaponComponent::m_RecoilMaxLength`])
//! after each shot, and with [`BarrelRecoilWeaponComponent::m_MaxRecoilOnEmptyAmmo`] all the way
//! while the magazine is empty. The reload adds the difference between the share it wants and the
//! share the game holds the slide at with an empty magazine, so the game's own kick after a shot
//! still shows.

use std::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};

use glam::{Mat3, Mat4, Quat, Vec3};
use jc3gi::equipment::weapon::{
    BarrelRecoilWeaponComponent, ModelAttachementWeaponComponent, WeaponBase, WeaponComponentType,
    WeaponData,
};
use jc3vr_body::controllers::hands::late;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};
use parking_lot::Mutex;

use crate::controllers::weapons::{in_hand::away_from_palm, reload::chamber::ActionKind};

/// Gun `gun`'s action part where the reload has it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct ActionPart {
    /// The weapon the gun belongs to.
    pub weapon: GamePtr<WeaponBase>,
    /// The gun's index in the weapon, which a separate part names as its own.
    pub gun: u32,
    /// The gun, whose skeleton carries a pump or a bolt bone.
    pub(crate) native_gun: Option<GamePtr<WeaponData>>,
    pub kind: ActionKind,
    /// How far back the part is, as a share of its travel, `0..=1`.
    pub share: f32,
    /// How far a bolt is turned up, as a share of its lift, `0..=1`.
    pub lift: f32,
    /// The part's travel in the gun's model frame, metres.
    pub travel_m: f32,
    /// A bolt's turn up at full lift, radians, signed so that it turns the handle's side toward
    /// the gun's top about the model's +Z.
    pub(crate) lift_rad: f32,
    /// The weapon's magazine is empty, which holds a slide back on its own.
    pub(crate) magazine_empty: bool,
}

/// A revolver's cylinder where the reload has it, for the crane and cylinder bones of its gun's
/// skeleton.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct CylinderPart {
    /// The weapon the gun belongs to.
    pub weapon: GamePtr<WeaponBase>,
    /// The gun, whose skeleton carries the crane and the cylinder.
    pub(crate) native_gun: GamePtr<WeaponData>,
    /// The crane's turn about the model's +Z, radians.
    pub(crate) crane_rad: f32,
    /// The crane's slide along the model's X, metres.
    pub(crate) crane_shift_m: f32,
    /// The cylinder's spin about its own axis, radians.
    pub(crate) spin_rad: f32,
}

/// A round part carried in a hand.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct HeldPart {
    /// The weapon the held round is for.
    pub weapon: GamePtr<WeaponBase>,
    pub hand: Hand,
    /// How far ahead of the grip the top of the held round is, in the world's metres.
    pub(crate) top_world_m: f32,
    /// How far out of the palm the held round's centre line is, in the world's metres.
    pub(crate) palm_gap_world_m: f32,
    /// The top of the round's model, centred across it, in the model's own frame and metres.
    pub(crate) part_top: Vec3,
    /// The direction the round travels into the gun, in the model's own frame, unit length.
    pub part_axis: Vec3,
    /// What draws the round.
    pub drawn: HeldDraw,
    /// The captured round in its gun hand's wrist frame, in world metres: its top, and the gun's
    /// orientation, which the part keeps while it slides along the well.
    pub captured: Option<(Hand, Pose)>,
}

/// What draws a round in the hand.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum HeldDraw {
    /// An instance of the gun's spare magazine model, which the gun's part leaves alone.
    Instance,
    /// The gun's own round part, moved into the hand.
    Part,
}

/// A gun's magazine part drawn sliding out of the well with the hand that pulls it. The part's
/// slide is the hand's travel along the well's axis since it grabbed, read from the drawn hands at
/// render time so the magazine keeps up with the hand between input ticks.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct PulledPart {
    /// The weapon the gun belongs to.
    pub weapon: GamePtr<WeaponBase>,
    /// The gun's index in the weapon, which a separate part names as its own.
    pub gun: u32,
    /// The hand that holds the gun, whose wrist frame the grab and the axis are in.
    pub holder: Hand,
    /// The hand that pulls.
    pub puller: Hand,
    /// Where the pulling hand grabbed, in the holder's wrist frame, in the world's metres.
    pub grab: Vec3,
    /// The direction the magazine comes out of the well, in the holder's wrist frame, unit length.
    pub axis: Vec3,
    /// The farthest the part slides, in the world's metres.
    pub reach_world_m: f32,
}

/// What the input tick publishes for the render thread.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(super) struct Published {
    /// The weapons the parts may belong to, for the check before the lock.
    pub weapons: [Option<GamePtr<WeaponBase>>; 2],
    /// Each hand's gun's action part, by [`Hand::index`].
    pub actions: [Option<ActionPart>; 2],
    pub held: Option<HeldPart>,
    /// The inserted magazine's part sliding out with the hand that pulls it.
    pub pulled: Option<PulledPart>,
    /// Each hand's revolver's cylinder, by [`Hand::index`].
    pub(crate) cylinders: [Option<CylinderPart>; 2],
}

pub(super) fn publish(published: Published) {
    *RENDER.lock() = Some(published);
    for (stored, weapon) in PUBLISHED_WEAPONS.iter().zip(published.weapons) {
        stored.store(
            weapon.map_or(ptr::null_mut(), GamePtr::as_ptr),
            Ordering::Relaxed,
        );
    }
}

pub(super) fn clear() {
    *RENDER.lock() = None;
    for stored in &PUBLISHED_WEAPONS {
        stored.store(ptr::null_mut(), Ordering::Relaxed);
    }
}

/// The action part of the gun `gun` of `weapon`, for its skeleton. Every character's guns ask, on
/// the simulation's workers, so any weapon but the published ones is turned away before the lock.
pub(super) fn bone_part(
    weapon: GamePtr<WeaponBase>,
    gun: GamePtr<WeaponData>,
) -> Option<ActionPart> {
    if !published(weapon) {
        return None;
    }
    (*RENDER.lock())?
        .actions
        .into_iter()
        .flatten()
        .find(|a| a.weapon == weapon && a.native_gun == Some(gun))
}

/// The cylinder of the gun `gun` of `weapon`, for its skeleton, turned away before the lock as
/// [`bone_part`] is.
pub(super) fn cylinder_part(
    weapon: GamePtr<WeaponBase>,
    gun: GamePtr<WeaponData>,
) -> Option<CylinderPart> {
    if !published(weapon) {
        return None;
    }
    (*RENDER.lock())?
        .cylinders
        .into_iter()
        .flatten()
        .find(|c| c.weapon == weapon && c.native_gun == gun)
}

/// The matrix to push for `part` of the weapon at `weapon` in place of `matrix` (the engine's
/// interpolated matrix with its hand's correction), at the render interpolation fraction `dtf`.
/// `None` leaves the part as it is.
pub(crate) fn adjust(
    part: &ModelAttachementWeaponComponent,
    weapon: GamePtr<WeaponBase>,
    matrix: Mat4,
    dtf: f32,
) -> Option<Mat4> {
    if !published(weapon) {
        return None;
    }
    let published = (*RENDER.lock())?;
    if part.m_Type == WeaponComponentType::E_WEAPON_COMPONENT_BARREL_RECOIL {
        let action = published
            .actions
            .into_iter()
            .flatten()
            .find(|a| a.weapon == weapon && a.gun == part.m_WeaponDataIndex)?;
        if !matches!(action.kind, ActionKind::Slide | ActionKind::Bolt) {
            return None;
        }
        // SAFETY: a barrel recoil part is a barrel recoil component, which extends the
        // model-attachment component the pointer was handed as.
        let recoil = unsafe {
            &*(part as *const ModelAttachementWeaponComponent).cast::<BarrelRecoilWeaponComponent>()
        };
        let game_share = if recoil.m_MaxRecoilOnEmptyAmmo && action.magazine_empty {
            1.0
        } else {
            0.0
        };
        return slide_matrix(matrix, action.share, game_share, recoil.m_RecoilMaxLength);
    }
    if !is_round_part(part.m_NameHash) {
        return None;
    }
    if let Some(pulled) = published
        .pulled
        .filter(|p| p.weapon == weapon && p.gun == part.m_WeaponDataIndex)
    {
        return pulled_matrix(pulled, matrix, dtf);
    }
    let held = published
        .held
        .filter(|h| h.weapon == weapon && h.drawn == HeldDraw::Part)?;
    round_matrix(held, dtf)
}

/// The world matrix of the round in the hand for the weapon at `weapon`, drawn by an instance of
/// its magazine model, at the render interpolation fraction `dtf`, or `None` while there is none
/// or the hand is not drawn.
pub(super) fn held_round_matrix(weapon: GamePtr<WeaponBase>, dtf: f32) -> Option<Mat4> {
    if !published(weapon) {
        return None;
    }
    let held = (*RENDER.lock())?
        .held
        .filter(|h| h.weapon == weapon && h.drawn == HeldDraw::Instance)?;
    round_matrix(held, dtf)
}

/// Where `held` is drawn at `dtf`: on the drawn hand's grip, or once the well caught it, along
/// the well in the drawn gun hand's wrist frame.
fn round_matrix(held: HeldPart, dtf: f32) -> Option<Mat4> {
    let drawn = late::drawn_hands(dtf);
    if let Some((hand, local)) = held.captured {
        let wrist = drawn[hand.index()]?.wrist;
        let top = wrist.position + wrist.orientation * local.position;
        let rotation = (wrist.orientation * local.orientation).normalize();
        return Some(Mat4::from_rotation_translation(
            rotation,
            top - rotation * held.part_top,
        ));
    }
    let grip = drawn[held.hand.index()]?.grip;
    Some(held_matrix(grip, held))
}

/// `matrix` with the pulled magazine slid out of the well to where the pulling hand has drawn it
/// at `dtf`: the hand's travel from its grab along the well's axis, from nothing up to the pull's
/// reach.
fn pulled_matrix(pulled: PulledPart, matrix: Mat4, dtf: f32) -> Option<Mat4> {
    let drawn = late::drawn_hands(dtf);
    let wrist = drawn[pulled.holder.index()]?.wrist;
    let grip = drawn[pulled.puller.index()]?.grip.position;
    slid_matrix(pulled, wrist, grip, matrix)
}

/// `matrix` slid along the axis of `pulled` (in `wrist`'s frame) by the travel of `grip` from the
/// grab, clamped to the reach. `None` when the magazine is where it sits.
fn slid_matrix(pulled: PulledPart, wrist: Pose, grip: Vec3, matrix: Mat4) -> Option<Mat4> {
    let axis = wrist.orientation * pulled.axis;
    let grab = wrist.position + wrist.orientation * pulled.grab;
    let travel = (grip - grab).dot(axis).clamp(0.0, pulled.reach_world_m);
    if !travel.is_finite() || travel == 0.0 {
        return None;
    }
    let mut moved = matrix;
    moved.w_axis += (axis * travel).extend(0.0);
    Some(moved)
}

/// `matrix` moved along its own Z axis by the difference between the slide's wanted share and the
/// share the game holds it at, of `travel`.
pub(super) fn slide_matrix(matrix: Mat4, share: f32, game_share: f32, travel: f32) -> Option<Mat4> {
    let extra = (share - game_share) * travel;
    let axis = matrix.z_axis.truncate().try_normalize()?;
    if !extra.is_finite() || extra == 0.0 {
        return None;
    }
    let mut moved = matrix;
    moved.w_axis += (axis * extra).extend(0.0);
    Some(moved)
}

/// Whether a model part named `name_hash` is the round a reload by hand carries: a gun's magazine,
/// the UPU-210's full cartridge, the Hydra's pod, or a launcher's rocket or the mortar's shell.
pub(super) fn is_round_part(name_hash: u32) -> bool {
    matches!(
        name_hash,
        ModelAttachementWeaponComponent::MAGAZINE_NAME_HASH
            | ModelAttachementWeaponComponent::ROCKET_POD_NAME_HASH
            | ModelAttachementWeaponComponent::CARTRIDGE_FULL_NAME_HASH
            | ModelAttachementWeaponComponent::RPG_NAME_HASH
    )
}

/// The round carried by a hand whose grip is `grip` (world): held as a magazine is for loading,
/// its insertion axis up the finger tube (the way the closed hand points), its front (the gun
/// model's -Z, square to the axis) out of the palm with its back against it, its centre line
/// `palm_gap_world_m` out of the palm and its top `top_world_m` ahead of the grip.
pub(super) fn held_matrix(grip: Pose, held: HeldPart) -> Mat4 {
    let axis = held.part_axis.try_normalize().unwrap_or(Vec3::Y);
    // A part that goes in along the model's Z (a rocket) has no front square to it; its top faces
    // out of the palm instead.
    let square = |v: Vec3| (v - axis * axis.dot(v)).try_normalize();
    let front = square(Vec3::NEG_Z)
        .or_else(|| square(Vec3::Y))
        .unwrap_or(Vec3::X);
    let away = away_from_palm(held.hand);
    let part = Mat3::from_cols(front, axis, front.cross(axis));
    let in_grip = Mat3::from_cols(away, Vec3::NEG_Z, away.cross(Vec3::NEG_Z));
    let local = Quat::from_mat3(&(in_grip * part.transpose())).normalize();
    let rotation = (grip.orientation * local).normalize();
    let top = grip.position
        + grip.orientation * (away * held.palm_gap_world_m + Vec3::NEG_Z * held.top_world_m);
    Mat4::from_rotation_translation(rotation, top - rotation * held.part_top)
}

/// A bone's model-space joint (`position`, `orientation`) moved by `part`: back along the model's
/// +Z by its share of the travel, and turned about the model's Z through the bone by a bolt's
/// lift.
pub(super) fn bone_joint(position: Vec3, orientation: Quat, part: ActionPart) -> (Vec3, Quat) {
    let back = Vec3::Z * (part.share.clamp(0.0, 1.0) * part.travel_m);
    let turn = Quat::from_rotation_z(part.lift.clamp(0.0, 1.0) * part.lift_rad);
    (position + back, (turn * orientation).normalize())
}

/// Whether `weapon` is one [`RENDER`] may hold parts of, checked without the lock.
fn published(weapon: GamePtr<WeaponBase>) -> bool {
    PUBLISHED_WEAPONS
        .iter()
        .any(|w| w.load(Ordering::Relaxed) == weapon.as_ptr())
}

static RENDER: Mutex<Option<Published>> = Mutex::new(None);
/// The weapons [`RENDER`] holds parts of, or null, for the checks before the lock.
static PUBLISHED_WEAPONS: [AtomicPtr<WeaponBase>; 2] =
    [const { AtomicPtr::new(ptr::null_mut()) }; 2];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ptr_at;

    #[test]
    fn a_slide_moves_by_the_share_the_game_does_not_already_hold() {
        let matrix = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
        let moved = slide_matrix(matrix, 1.0, 0.0, 0.075).unwrap();
        assert!((moved.w_axis.truncate() - Vec3::new(1.0, 2.0, 3.075)).length() < 1e-6);
        assert!(slide_matrix(matrix, 1.0, 1.0, 0.075).is_none());
        let moved = slide_matrix(matrix, 0.5, 1.0, 0.075).unwrap();
        assert!((moved.w_axis.z - (3.0 - 0.0375)).abs() < 1e-6);
    }

    #[test]
    fn a_bone_moves_back_by_its_share_and_turns_by_its_lift() {
        let part = ActionPart {
            weapon: ptr_at(1),
            gun: 0,
            native_gun: None,
            kind: ActionKind::Bolt,
            share: 0.5,
            lift: 1.0,
            travel_m: 0.08,
            lift_rad: std::f32::consts::FRAC_PI_2,
            magazine_empty: false,
        };
        let (position, orientation) = bone_joint(Vec3::new(0.0, 0.1, -0.2), Quat::IDENTITY, part);
        assert!((position - Vec3::new(0.0, 0.1, -0.16)).length() < 1e-6);
        assert!((orientation * Vec3::X - Vec3::Y).length() < 1e-5);
        let left = ActionPart {
            lift_rad: -std::f32::consts::FRAC_PI_2,
            share: 0.0,
            ..part
        };
        let (position, orientation) = bone_joint(Vec3::ZERO, Quat::IDENTITY, left);
        assert_eq!(position, Vec3::ZERO);
        assert!((orientation * Vec3::NEG_X - Vec3::Y).length() < 1e-5);
    }

    #[test]
    fn a_held_magazine_points_the_way_the_hand_does_with_its_top_ahead() {
        for hand in Hand::BOTH {
            let held = HeldPart {
                weapon: ptr_at(1),
                hand,
                top_world_m: 0.07,
                palm_gap_world_m: 0.03,
                part_top: Vec3::Y * 0.05,
                part_axis: Vec3::Y,
                drawn: HeldDraw::Part,
                captured: None,
            };
            let m = held_matrix(Pose::default(), held);
            let up = m.transform_vector3(Vec3::Y);
            assert!((up - Vec3::NEG_Z).length() < 1e-6);
            let away = away_from_palm(hand);
            // The magazine's front, the gun's -Z, faces out of the palm, its back against it.
            assert!((m.transform_vector3(Vec3::NEG_Z) - away).length() < 1e-6);
            let top = m.transform_point3(Vec3::Y * 0.05);
            assert!((top - (away * 0.03 + Vec3::new(0.0, 0.0, -0.07))).length() < 1e-6);
        }
    }

    #[test]
    fn a_magazine_model_off_its_origin_puts_its_own_top_ahead_of_the_grip() {
        // A pistol's spare magazine model is drawn in the gun's frame, its top in the grip, away
        // from the model's origin.
        let top = Vec3::new(0.0, 0.056, -0.025);
        let held = HeldPart {
            weapon: ptr_at(1),
            hand: Hand::Left,
            top_world_m: 0.07,
            palm_gap_world_m: 0.03,
            part_top: top,
            part_axis: Vec3::Y,
            drawn: HeldDraw::Instance,
            captured: None,
        };
        let grip = Pose {
            position: Vec3::new(0.3, 1.2, -0.4),
            orientation: Quat::from_rotation_y(-0.8),
        };
        let m = held_matrix(grip, held);
        let away = away_from_palm(Hand::Left);
        let expected = grip.position + grip.orientation * (away * 0.03 + Vec3::NEG_Z * 0.07);
        assert!((m.transform_point3(top) - expected).length() < 1e-5);
    }

    #[test]
    fn a_held_rocket_points_its_feed_end_out_of_the_hand() {
        // A rocket goes into the tube along the model's +Z, its rear end first.
        let held = HeldPart {
            weapon: ptr_at(1),
            hand: Hand::Right,
            top_world_m: 0.07,
            palm_gap_world_m: 0.0,
            part_top: Vec3::Z * 0.35,
            part_axis: Vec3::Z,
            drawn: HeldDraw::Part,
            captured: None,
        };
        let grip = Pose {
            position: Vec3::ONE,
            orientation: Quat::from_rotation_y(0.6),
        };
        let m = held_matrix(grip, held);
        let pointing = grip.orientation * Vec3::NEG_Z;
        assert!((m.transform_vector3(Vec3::Z) - pointing).length() < 1e-5);
        let top = m.transform_point3(Vec3::Z * 0.35);
        assert!((top - (Vec3::ONE + pointing * 0.07)).length() < 1e-5);
    }

    #[test]
    fn a_held_shell_lies_in_the_fingers_crimp_first() {
        // The stand-in shell casing goes in along its own +Z; its top is its crimp end.
        let top = Vec3::Z * 0.035;
        for hand in Hand::BOTH {
            let held = HeldPart {
                weapon: ptr_at(1),
                hand,
                top_world_m: 0.07,
                palm_gap_world_m: 0.009,
                part_top: top,
                part_axis: Vec3::Z,
                drawn: HeldDraw::Instance,
                captured: None,
            };
            let grip = Pose {
                position: Vec3::new(-0.2, 1.1, -0.3),
                orientation: Quat::from_rotation_x(0.4),
            };
            let m = held_matrix(grip, held);
            let pointing = grip.orientation * Vec3::NEG_Z;
            assert!((m.transform_vector3(Vec3::Z) - pointing).length() < 1e-5);
            // The crimp is ahead of the grip, and the casing's side lies against the palm: its
            // axis is its radius out of it.
            let away = grip.orientation * away_from_palm(hand);
            let expected = grip.position + away * 0.009 + pointing * 0.07;
            assert!((m.transform_point3(top) - expected).length() < 1e-5);
            // The head, a shell's length behind the crimp, stays within the closed hand.
            let head = m.transform_point3(Vec3::Z * -0.037);
            assert!((head - grip.position).dot(pointing) > -0.01);
        }
    }

    #[test]
    fn every_round_part_the_reload_shows_is_one_it_draws_in_the_hand() {
        for hash in [
            ModelAttachementWeaponComponent::MAGAZINE_NAME_HASH,
            ModelAttachementWeaponComponent::CARTRIDGE_FULL_NAME_HASH,
            ModelAttachementWeaponComponent::ROCKET_POD_NAME_HASH,
            ModelAttachementWeaponComponent::RPG_NAME_HASH,
        ] {
            assert!(is_round_part(hash));
        }
        assert!(!is_round_part(
            ModelAttachementWeaponComponent::CARTRIDGE_EMPTY_NAME_HASH
        ));
    }

    fn pulled() -> PulledPart {
        PulledPart {
            weapon: ptr_at(1),
            gun: 0,
            holder: Hand::Right,
            puller: Hand::Left,
            grab: Vec3::new(0.0, -0.1, 0.0),
            axis: Vec3::NEG_Y,
            reach_world_m: 0.08,
        }
    }

    #[test]
    fn a_pulled_magazine_slides_along_the_well_with_the_hands_travel() {
        let wrist = Pose {
            position: Vec3::new(1.0, 1.5, -0.5),
            orientation: Quat::from_rotation_y(0.7),
        };
        let matrix = Mat4::from_translation(Vec3::new(1.0, 1.4, -0.5));
        let axis = wrist.orientation * Vec3::NEG_Y;
        let grab = wrist.position + wrist.orientation * pulled().grab;
        // A rock toward the muzzle as the hand comes down moves the magazine by the part of the
        // travel along the axis alone.
        let across = wrist.orientation * Vec3::NEG_Z;
        let grip = grab + axis * 0.05 + across * 0.04;
        let moved = slid_matrix(pulled(), wrist, grip, matrix).unwrap();
        assert!(
            (moved.w_axis.truncate() - (matrix.w_axis.truncate() + axis * 0.05)).length() < 1e-5
        );
    }

    #[test]
    fn a_pulled_magazine_stays_in_the_well_until_the_hand_comes_out_and_stops_at_the_reach() {
        let wrist = Pose::IDENTITY;
        let matrix = Mat4::IDENTITY;
        let grab = pulled().grab;
        assert!(slid_matrix(pulled(), wrist, grab, matrix).is_none());
        assert!(slid_matrix(pulled(), wrist, grab + Vec3::Y * 0.05, matrix).is_none());
        let far = slid_matrix(pulled(), wrist, grab + Vec3::NEG_Y * 0.5, matrix).unwrap();
        assert!((far.w_axis.truncate() - Vec3::NEG_Y * 0.08).length() < 1e-6);
    }
}
