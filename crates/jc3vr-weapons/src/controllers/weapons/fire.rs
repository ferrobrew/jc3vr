//! The per-shot seam: a detour on [`WeaponBase::Fire_ProjectileBase`], the base of every weapon
//! class's shot except the thrown grenades, which runs once per shot on the thread that updates the
//! weapon.
//!
//! For a shot of the local player's weapon from a gun held in a hand, under the controller scheme:
//!
//! - before the shot, it notes the gun's hand and the weapon's per-tick recoil
//!   ([`WeaponBase::m_RecoilPitch`] and [`WeaponBase::m_RecoilYaw`]), and marks the shot on the
//!   thread ([`jc3vr_body::controllers::haptics::shot`]) so that the fire rumble spawned inside it goes
//!   to that hand ([`jc3vr_body::controllers::haptics::rumble`]);
//! - after the shot, the change in the recoil is the shot's kick, which kicks the hand's recoil
//!   offset ([`crate::controllers::weapons::recoil`]), by the class's one-handed kick scale for a
//!   long gun in one hand ([`crate::controllers::weapons::heft`]), and the reload learns the shot's
//!   hand and the rounds left ([`crate::controllers::weapons::reload`]). A gun whose body the hands
//!   hold is kicked by an impulse on that body instead of the offset
//!   ([`jc3vr_body::controllers::held::guns::queue_shot`]). A weapon without a fire rumble of
//!   its own still pulses the hand with the kick alone.
//!
//! A shot of the mounted gun the hands aim ([`jc3vr_body::controllers::facts::mounted`]) rides no hand:
//! after it, the detour calls the mounted-shot contribution
//! ([`crate::contributions::WeaponsContributions::mounted_shot`]), which kicks the handles.

use detours_macro::detour;
use glam::Mat4;
use jc3gi::equipment::weapon::{WeaponBase, WeaponData, WeaponState};
use jc3vr_body::controllers::{
    aim::gun,
    facts::mounted,
    hands::late,
    haptics::{rumble, shot, shot::Shot},
    scheme,
};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;
use jc3vr_view::recorder::{events, events::EventKind, format::hand_to_file};
use re_utilities::hook_library::HookLibrary;
use tracking_format::event::{Diagnostic, Label};

use crate::{
    contributions,
    controllers::weapons::{config::WeaponSettings, dual_wield, heft, hold::armed, recoil, reload},
};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&FIRE_PROJECTILE_BASE_BINDER)
}

#[detour(address = jc3gi::equipment::weapon::WeaponBase::Fire_ProjectileBase_ADDRESS)]
fn fire_projectile_base(weapon: *mut WeaponBase, gun_data: *mut WeaponData) {
    let original = || FIRE_PROJECTILE_BASE.get().unwrap().call(weapon, gun_data);
    let config = WeaponSettings::read();
    let acting = config.enabled && scheme::is_controllers();
    // The mounted gun the hands aim rides no hand; its kick goes to the handles.
    if acting && GamePtr::new(weapon).is_some_and(mounted::is_mounted_weapon) {
        original();
        if let Some(contributions) = contributions::get() {
            (contributions.mounted_shot)();
        }
        return;
    }
    let Some(w) = unsafe { weapon.as_ref() }.filter(|w| acting && w.m_IsUserLocalPlayer) else {
        original();
        // The shot advanced the next gun; a single pistol's stays its first.
        if let Some(w) = unsafe { weapon.as_mut() } {
            dual_wield::single::pin(w);
        }
        return;
    };
    let native = GamePtr::from_ref(w);
    let hand = unsafe { gun_hand(w, gun_data) };
    let muzzle = if events::collecting() {
        hand.and_then(|hand| unsafe { gun_data.as_ref() }.map(|gun| MuzzleNote::read(hand, gun)))
    } else {
        None
    };
    let shot = Shot {
        weapon: native,
        hand,
        pitch: w.m_RecoilPitch,
        yaw: w.m_RecoilYaw,
        rumbled: false,
    };
    let outer = shot::begin(shot);
    original();
    let shot = shot::end(outer).unwrap_or(shot);
    if let Some(w) = unsafe { weapon.as_mut() } {
        dual_wield::single::pin(w);
    }

    let (Some(hand), Some(w)) = (shot.hand, unsafe { weapon.as_ref() }) else {
        return;
    };
    let (pitch, yaw) = shot.kick(w);
    if let Some(muzzle) = muzzle {
        muzzle.emit(native);
    }
    // A gun whose body the hands hold takes the shot's kick as an impulse on that body; the step
    // drops the shot for a gun without one, whose hands the recoil offset below moves instead.
    jc3vr_body::controllers::held::guns::queue_shot(hand, native);
    recoil::kick(
        hand,
        pitch,
        yaw,
        &config.weapons.recoil,
        heft::one_hand_kick(hand),
    );
    reload::on_shot(native, hand, w.m_MagazineAmmo);
    if !shot.rumbled {
        rumble::kick(hand, pitch.hypot(yaw));
    }
}

/// The hand the firing gun rides, when the weapon is wielded in the hands or is the second weapon.
///
/// # Safety
///
/// `weapon` must be live, and `gun_data` null or one of its guns.
pub(super) unsafe fn gun_hand(weapon: &WeaponBase, gun_data: *const WeaponData) -> Option<Hand> {
    if !matches!(
        weapon.m_State,
        WeaponState::E_WS_WIELDING | WeaponState::E_WS_DUAL_WIELDING
    ) && !armed::is(GamePtr::from_ref(weapon))
    {
        return None;
    }
    let gun = unsafe { gun_data.as_ref() }.or_else(|| {
        unsafe { gun::guns(weapon) }
            .nth(weapon.m_NextWeaponToFire as usize)
            .flatten()
    })?;
    let bone = *gun
        .m_lBoneAttachementPerWeaponState
        .get(weapon.m_State as usize)?;
    late::attach_hand(bone)
}

/// Note where the shot's muzzle effect spawned in the simulation beside where the drawn gun's
/// muzzle was last placed, for a recorded take. Read before the shot, because the shot advances the
/// gun's fire-point cursor.
#[derive(Debug, Copy, Clone)]
struct MuzzleNote {
    hand: Hand,
    simulated: Mat4,
    drawn: Option<Mat4>,
}

impl MuzzleNote {
    fn read(hand: Hand, gun: &WeaponData) -> Self {
        let fire_point = unsafe { gun::fire_point(gun) };
        let simulated = Mat4::from(gun.m_WorldMatrixT1) * fire_point;
        let drawn =
            late::rendered_guns()[hand.index()].map(|rendered| rendered.matrix * fire_point);
        Self {
            hand,
            simulated,
            drawn,
        }
    }

    fn emit(self, weapon: GamePtr<WeaponBase>) {
        events::note_with(|| {
            let weapon = weapon.address();
            let detail = match self.drawn {
                Some(drawn) => format!(
                    "weapon={weapon:#x} sim_fire={} drawn_fire={}",
                    describe_transform(self.simulated),
                    describe_transform(drawn),
                ),
                None => format!(
                    "weapon={weapon:#x} sim_fire={} drawn_fire=none",
                    describe_transform(self.simulated),
                ),
            };
            EventKind::Diagnostic(Box::new(Diagnostic {
                source: Label::Borrowed("weapons"),
                hand: Some(hand_to_file(self.hand)),
                what: Label::Borrowed("muzzle effect spawned"),
                detail: Some(Label::Owned(detail)),
            }))
        });
    }
}

/// A placement as its translation and rotation quaternion, for a diagnostic note.
fn describe_transform(matrix: Mat4) -> String {
    let (_, rotation, translation) = matrix.to_scale_rotation_translation();
    format!(
        "pos={:.4},{:.4},{:.4} rot={:.4},{:.4},{:.4},{:.4}",
        translation.x, translation.y, translation.z, rotation.x, rotation.y, rotation.z, rotation.w,
    )
}
