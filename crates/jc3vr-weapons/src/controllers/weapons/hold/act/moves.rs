//! The moves carried out on the local player's character: a draw off a socket, a dock's check and
//! its end, a let-go's drop, and the gun's sounds and poses they need.

use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::Character,
    equipment::weapon::{WeaponBase, WeaponState},
};
use jc3vr_body::{
    controllers::{
        aim::gun,
        hands::grip,
        physics::{
            local_player::LocalPlayer,
            release,
            release::{Load, ReleaseMotion},
        },
    },
    hooks::animation::active_state_type_id,
};
use jc3vr_core::game_tick::GameTick;
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::{
    loadout::{ObjectAddress, Socket, grab, live},
    weapons::{
        docks,
        dual_wield::single,
        engine::grip_points,
        hold,
        hold::{
            act::{STATE, Seat, dockable},
            armed,
            dock::{HolsterGate, draw_blocked},
            equip,
            equip::{DockRefusal, Thrown},
            release_diagnostics::{ReleaseRecord, ReleaseRoute, SampleStage},
        },
        inventory,
        inventory::{reconcile, sockets, traversal},
        sounds,
        sounds::GunSound,
    },
};

/// The motion the gun of `weapon` leaves `hand` with, from the body's one release at the gun's
/// position, counting the hand's motion from when its grip watch took this weapon. Taken before a
/// disarm, which moves the gun's attach pose and its native motion.
///
/// # Safety
///
/// `weapon` must be a live weapon, on the game thread before the world update.
unsafe fn release_motion(
    hand: Hand,
    weapon: &WeaponBase,
    diagnostic: &ReleaseRecord,
) -> ReleaseMotion {
    let Some(gun) = (unsafe { gun::guns(weapon) }).next().flatten() else {
        return ReleaseMotion::REST;
    };
    let point_world = Mat4::from(gun.m_WorldMatrixT1).w_axis.truncate();
    let since_s = {
        let watch = STATE.lock().watches[hand.index()];
        (watch.weapon == diagnostic.weapon)
            .then_some(watch.since_s)
            .flatten()
            .unwrap_or(f64::INFINITY)
    };
    release::at_with(
        hand,
        Load::Gun,
        point_world,
        since_s,
        diagnostic.controller.as_ref(),
    )
}

/// Draw the weapon on `socket` into `hand` through the loadout table, which the reconcile carries
/// out at once. Returns where it sat.
pub(super) fn draw_off(
    game: &GameTick<'_>,
    hand: Hand,
    socket: Socket,
) -> Result<Seat, DockRefusal> {
    let mut local_player = LocalPlayer::get(game).ok_or(DockRefusal::NoCharacter)?;
    let owner = local_player.character_mut();
    let gate = DrawGate {
        // SAFETY: the game thread, on the live local player.
        wield_skipped: unsafe { traversal::wield_skipped(owner) },
        animation_allows: unsafe { owner.m_Inventory.GetAnimationAllowsDrawing() },
    };
    if !gate.allows() {
        return Err(DockRefusal::AnimationForbids);
    }
    let snapshot = live::snapshot_now().ok_or(DockRefusal::NoTable)?;
    let weapon = unsafe { docks::socket_weapons(owner, &snapshot) }
        .into_iter()
        .find(|(s, _)| *s == socket)
        .map(|(_, weapon)| weapon)
        .ok_or(DockRefusal::NothingThere)?;
    let object = weapon as *const WeaponBase as usize;
    if draw_blocked(false, STATE.lock().docked_this_tick.contains(&object)) {
        return Err(DockRefusal::NotDone);
    }
    let offset = unsafe { equip::pose_on_bone(owner, weapon, sockets::bone(socket)) };
    // SAFETY: a slot or the carry set keeps the weapon alive.
    let held = unsafe { inventory::held_of(object) }.ok_or(DockRefusal::Unsupported)?;
    if !live::arrive(hand, held) {
        return Err(DockRefusal::NotDone);
    }
    unsafe { reconcile::apply(owner) };
    Ok(Seat {
        weapon: object,
        socket,
        offset,
    })
}

/// What decides whether a draw off a socket may start.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct DrawGate {
    /// Whether the game's weapon updates skip the wielded weapon here
    /// ([`traversal::wield_skipped`]): a car's seat, or the boost wingsuit.
    wield_skipped: bool,
    /// [`Inventory::GetAnimationAllowsDrawing`](jc3gi::character::inventory::Inventory::GetAnimationAllowsDrawing).
    animation_allows: bool,
}

impl DrawGate {
    /// Where the game wields the drawn weapon, its animation must allow a draw. Where its updates
    /// skip the wielded weapon, the reconcile arms the weapon in the hand instead and the game never
    /// wields it, so the seat's animation, which forbids the game's own draw, has no say.
    fn allows(self) -> bool {
        self.wield_skipped || self.animation_allows
    }
}

/// Where the gun of `weapon` would sit on `socket`'s bone with its grip at `toward` (world) and the
/// orientation it has now, in the skeleton's model space: the end of an attracted gun's travel
/// when no draw has measured where it sits there.
///
/// # Safety
///
/// `weapon` must be a weapon a slot or the carry set keeps alive.
pub(super) unsafe fn provisional_offset(
    game: &GameTick<'_>,
    weapon: usize,
    socket: Socket,
    toward: Vec3,
) -> Option<Pose> {
    let mut local_player = LocalPlayer::get(game)?;
    let owner = local_player.character_mut();
    // SAFETY: forwarded from the caller.
    let weapon = unsafe { (weapon as *const WeaponBase).as_ref() }?;
    let bone = sockets::bone(socket);
    let on_bone = unsafe { equip::pose_on_bone(owner, weapon, bone) }?;
    let bone_pose = unsafe { grip::bone_model_pose(owner, bone) }?;
    let ([grip_world, _], _) = unsafe { grip_points(weapon) }?;
    let character = Mat4::from(owner.m_WorldMatrixT1);
    let moved = shift_on_bone(on_bone, bone_pose, character, toward - grip_world)?;
    Some(moved)
}

/// `on_bone`, a pose on a bone posed at `bone` in the model space of a character whose
/// model-to-world transform is `character`, moved by `world` in the world.
fn shift_on_bone(on_bone: Pose, bone: Pose, character: Mat4, world: Vec3) -> Option<Pose> {
    if character.determinant().abs() <= f32::EPSILON {
        return None;
    }
    let model = character.inverse().transform_vector3(world);
    let local = bone.orientation.inverse() * model;
    let position = on_bone.position + local;
    position.is_finite().then_some(Pose {
        position,
        ..on_bone
    })
}

/// Check that `hand` can start a dock of its weapon on `socket`: the socket takes it, and it is a
/// weapon that docks. Returns the weapon. The animation's say on holstering is asked when the dock
/// ends ([`holster_gate`]), so a dock it holds back slides onto the socket and waits there.
pub(super) fn start_dock(
    game: &GameTick<'_>,
    hand: Hand,
    socket: Socket,
) -> Result<usize, DockRefusal> {
    LocalPlayer::get(game).ok_or(DockRefusal::NoCharacter)?;
    let snapshot = live::snapshot_now().ok_or(DockRefusal::NoTable)?;
    if !grab::fits(&snapshot, hand, socket) {
        return Err(DockRefusal::DoesNotFit);
    }
    let object = live::in_hand(hand).ok_or(DockRefusal::NothingHeld)?;
    // SAFETY: the table holds the weapon in a hand, and a slot or the carry set keeps it alive.
    if !unsafe { dockable(object) } {
        return Err(DockRefusal::Unsupported);
    }
    Ok(object)
}

/// Whether the character's animation lets a dock of the weapon at `weapon` end now: it holds the
/// dock back while the game wields the weapon and
/// [`Inventory::GetAnimationAllowsHolstering`](jc3gi::character::inventory::Inventory::GetAnimationAllowsHolstering)
/// is false, as it is while Rico starts or stops a run. Without a local player nothing holds it
/// back, and the dock's own checks refuse it.
pub(super) fn holster_gate(game: &GameTick<'_>, weapon: usize) -> HolsterGate {
    let Some(local_player) = LocalPlayer::get(game) else {
        return HolsterGate::Open { rule_state: None };
    };
    let owner = local_player.character();
    // SAFETY: the game thread before the world update, on the live local player.
    let rule_state = unsafe { active_state_type_id(owner) };
    if is_wielded(owner, weapon) && !unsafe { owner.m_Inventory.GetAnimationAllowsHolstering() } {
        HolsterGate::Closed { rule_state }
    } else {
        HolsterGate::Open { rule_state }
    }
}

/// Where the gun of `weapon` waits on `socket` for the animation to allow holstering, when no draw
/// off that socket measured where it sits there: its grip where the socket's marker puts a
/// weapon's grip ([`docks::socket_world_pose`]), at the orientation it has now.
///
/// # Safety
///
/// As [`provisional_offset`].
pub(super) unsafe fn waiting_offset(
    game: &GameTick<'_>,
    weapon: usize,
    socket: Socket,
) -> Option<Pose> {
    let toward = docks::socket_world_pose(socket)?.w_axis.truncate();
    // SAFETY: forwarded from the caller.
    unsafe { provisional_offset(game, weapon, socket, toward) }
}

/// The table takes `hand`'s dock of `weapon` on `socket`, the game unequips it when it wields it,
/// and the reconcile does the rest: the other hand's weapon becomes the wielded one when that hand
/// is the primary now, and a weapon armed in `hand` is disarmed.
pub(super) fn finish_dock(
    game: &GameTick<'_>,
    hand: Hand,
    socket: Socket,
    weapon: usize,
) -> Result<(), DockRefusal> {
    let refused = |refusal: DockRefusal| {
        hold::refused(refusal);
        Err(refusal)
    };
    let Some(mut local_player) = LocalPlayer::get(game) else {
        return refused(DockRefusal::NoCharacter);
    };
    let owner = local_player.character_mut();
    let Some(object) = ObjectAddress::from_address(weapon) else {
        return refused(DockRefusal::NothingHeld);
    };
    if live::in_hand(hand) != Some(weapon) {
        return refused(DockRefusal::NothingHeld);
    }
    if is_wielded(owner, weapon) && !unsafe { owner.m_Inventory.GetAnimationAllowsHolstering() } {
        return refused(DockRefusal::AnimationForbids);
    }
    if !live::dock(hand, object, socket) {
        return refused(DockRefusal::DoesNotFit);
    }
    // Unequipped here rather than by the reconcile, which waits for the animation to allow it: a
    // weapon the game still wields on a socket of the table's would be landed in a hand again.
    if is_wielded(owner, weapon)
        && let Err(refusal) = unsafe { equip::holster(owner, weapon) }
    {
        tracing::debug!(target: "controllers", %refusal, "hold: the docked weapon was not unequipped");
    }
    unsafe { reconcile::apply(owner) };
    let mut state = STATE.lock();
    state.status.docks += 1;
    state.docked_this_tick.push(weapon);
    state.draw_rearm.docked();
    state.intents[hand.index()] = None;
    drop(state);
    // SAFETY: the socket's slot or the carry set keeps the docked weapon alive.
    unsafe { gun_sound(weapon, GunSound::Holster) };
    tracing::info!(
        target: "controllers",
        hand = hand.label(),
        socket = socket.label(),
        "hold: docked the weapon from the {} hand on the {}",
        hand.label(),
        socket.label()
    );
    Ok(())
}

/// Play `sound` at the first gun of the weapon at `weapon`: the draw's and the holster's sounds,
/// which the game's draw and holster clips play and the hands' draws and docks, playing no clip,
/// otherwise lack.
///
/// # Safety
///
/// `weapon` must be a weapon a slot or the carry set keeps alive, on the game thread before the
/// world update.
pub(super) unsafe fn gun_sound(weapon: usize, sound: GunSound) {
    // SAFETY: forwarded from the caller.
    let Some(base) = (unsafe { (weapon as *const WeaponBase).as_ref() }) else {
        return;
    };
    let usage = unsafe { sounds::play(base, 0, sound) };
    tracing::debug!(
        target: "controllers",
        ?sound,
        played = usage.is_some(),
        "hold: played the gun's sound"
    );
}

/// Drop the weapon `hand` holds: the wielded weapon through its slot, a weapon armed in the hand
/// once it is disarmed. Then the table takes the let-go.
pub(super) fn drop_from(
    game: &GameTick<'_>,
    hand: Hand,
    max_speed_mps: f32,
    diagnostic: &mut ReleaseRecord,
) -> Result<Thrown, DockRefusal> {
    let mut local_player = LocalPlayer::get(game).ok_or(DockRefusal::NoCharacter)?;
    let owner = local_player.character_mut();
    let object = live::in_hand(hand).ok_or(DockRefusal::NothingHeld)?;
    diagnostic.weapon = Some(object);
    let thrown = if is_wielded(owner, object) {
        diagnostic.route = ReleaseRoute::Wielded;
        let weapon = unsafe { gun::held_weapon(owner) }.ok_or(DockRefusal::NotDone)?;
        let motion = unsafe { release_motion(hand, weapon, diagnostic) };
        unsafe { equip::drop_held(owner, max_speed_mps, motion) }?
    } else if armed::in_hand(hand) == Some(object) {
        diagnostic.route = ReleaseRoute::ArmedInHand;
        let mut handle =
            unsafe { armed::weapon_handle(owner, hand) }.ok_or(DockRefusal::NotDone)?;
        let motion = unsafe { release_motion(hand, handle.as_ref(), diagnostic) };
        diagnostic.stages.before_disarm = true;
        unsafe { armed::disarm(owner, hand, Some(handle), true) };
        diagnostic.stages.disarm_returned = true;
        // SAFETY: the slot or carry set retains the source until release finishes, and the game
        // stage runs before the world update.
        let weapon = unsafe { handle.as_mut() };
        if weapon.m_State != WeaponState::E_WS_HOLSTERED {
            return Err(DockRefusal::NotHolstered);
        }
        let mut thrown = unsafe { equip::drop_carried(owner, weapon, max_speed_mps, motion) };
        thrown.diagnostic.sample_stage = SampleStage::AfterDisarm;
        thrown
    } else {
        let weapon =
            unsafe { (object as *mut WeaponBase).as_mut() }.ok_or(DockRefusal::NothingHeld)?;
        if weapon.m_State != WeaponState::E_WS_HOLSTERED
            || unsafe { inventory::held_of(object) }.is_none()
        {
            return Err(DockRefusal::NotDone);
        }
        if unsafe { single::is_pair(weapon) } {
            return Err(DockRefusal::Unsupported);
        }
        let motion = unsafe { release_motion(hand, weapon, diagnostic) };
        unsafe { equip::drop_carried(owner, weapon, max_speed_mps, motion) }
    };
    diagnostic.stages.slot_clear_returned = thrown.diagnostic.slot_clear_returned;
    diagnostic.drop = Some(thrown.diagnostic);
    if let Some(address) = ObjectAddress::from_address(object) {
        live::depart(hand, address, live::Whereabouts::Away);
    }
    unsafe { reconcile::apply(owner) };
    diagnostic.stages.reconcile_returned = true;
    Ok(thrown)
}

/// Whether `owner` wields the weapon at `object`.
fn is_wielded(owner: &Character, object: usize) -> bool {
    // SAFETY: the caller holds the live local player on the game thread before the world update.
    unsafe { gun::held_weapon(owner) }.is_some_and(|w| w as *const WeaponBase as usize == object)
}

#[cfg(test)]
mod attract_tests {
    use glam::Quat;

    use super::*;

    #[test]
    fn a_pose_on_a_bone_moves_by_a_world_shift() {
        let character = Mat4::from_rotation_translation(
            Quat::from_rotation_y(0.9),
            Vec3::new(100.0, 5.0, -40.0),
        );
        let bone = Pose {
            position: Vec3::new(0.1, 1.3, 0.12),
            orientation: Quat::from_rotation_z(0.4) * Quat::from_rotation_x(-0.3),
        };
        let on_bone = Pose {
            position: Vec3::new(0.05, -0.2, 0.1),
            orientation: Quat::from_rotation_y(0.2),
        };
        let world_of = |pose: Pose| {
            character.transform_point3(bone.position + bone.orientation * pose.position)
        };
        let shift = Vec3::new(0.2, -0.1, 0.3);
        let moved = shift_on_bone(on_bone, bone, character, shift).unwrap();
        assert!(world_of(moved).distance(world_of(on_bone) + shift) < 1e-5);
        assert_eq!(moved.orientation, on_bone.orientation);
        assert_eq!(shift_on_bone(on_bone, bone, Mat4::ZERO, shift), None);
        assert_eq!(shift_on_bone(on_bone, bone, character, Vec3::NAN), None);
    }
}

#[cfg(test)]
mod draw_gate_tests {
    use test_case::test_case;

    use super::*;

    #[test_case(false, true, true; "on foot the animation allows it")]
    #[test_case(false, false, false; "on foot the animation forbids it")]
    #[test_case(true, false, true; "a car's seat arms the gun whatever its animation says")]
    #[test_case(true, true, true; "a seat whose animation allows it")]
    fn a_draw_starts_where_the_game_would_wield_it_or_never_wields(
        wield_skipped: bool,
        animation_allows: bool,
        allowed: bool,
    ) {
        let gate = DrawGate {
            wield_skipped,
            animation_allows,
        };
        assert_eq!(gate.allows(), allowed);
    }
}
