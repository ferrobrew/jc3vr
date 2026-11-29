//! The weapon handling's hold tuning, read from the shipped `data/weapons/hold.toml` ([`HOLD`]): the
//! hold's slides, reaches, and windows, the takes from characters and racks, the grip targets'
//! marks, the gun's regions, the dual-wield split's waits, and the guns' bodies; and from
//! `data/weapons/holsters.toml` ([`HOLSTERS`]), the sockets' attraction, the body's grab volumes,
//! the pouches' models, and the pouch returns.

use glam::Vec3;
use jc3vr_body::tuning::Millis;
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range, vec3},
    tuning::Tuning,
};
use serde::Deserialize;

use crate::controllers::weapons::{
    docks::attract::AttractionTuning, pouch_models::ModelPlacement, pouch_return::PressTuning,
    volumes::VolumesTuning,
};

jc3vr_core::tuning_file! {
    /// The hold tuning file.
    pub static HOLD: HoldFileTuning = "weapons/hold.toml";
}

jc3vr_core::tuning_file! {
    /// The holsters' tuning file.
    pub static HOLSTERS: HolstersTuning = "weapons/holsters.toml";
}

/// Where the holsters and pouches sit on the body, how a released gun is drawn into a holster, and
/// how an item is put back in its pouch.
///
/// The root covers where the body's sockets and pouches sit, how a gun or an item is drawn to
/// them, and how a pouch's item is returned.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolstersTuning {
    /// How the holsters on the back and the hips take a gun the hand lets go of.
    pub docks: DocksTuning,
    /// Where the holsters' and pouches' reach sits on the body, following Rico's skeleton. Offsets
    /// are +X right, +Y up, and +Z back, given for the right side and mirrored for the left; angles
    /// are radians.
    pub volumes: VolumesTuning,
    /// Where the items drawn on the pouches sit: +X right, +Y up the spine, and +Z back, given for
    /// the right side and mirrored for the left, the turn about X, then Y, then Z.
    pub pouch_models: PouchModelsTuning,
    /// How pressing an item onto its chest pouch puts it back.
    pub(crate) pouch_return: PouchReturnTuning,
}

impl Tuning for HolstersTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.docks.validate()?;
        self.volumes.validate()?;
        self.pouch_models.validate()?;
        self.pouch_return.validate()
    }
}

/// How a gun is held: picking it up, taking it from racks and characters, where the hands touch it,
/// and dual-wielded pistols.
///
/// The hold tuning file's root, by subsystem. Lengths marked player-scale are measured at the
/// player's own size rather than Rico's.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldFileTuning {
    /// How guns are picked up, handed between hands, and put away.
    pub hold: HoldTuning,
    /// The grab spots placed on a held gun and the marks that show them.
    pub begin: BeginTuning,
    /// Where a hand touching a gun holds it, and the shape of a gun's parts.
    pub regions: RegionsTuning,
    /// How long the split of a dual-wielded pistol pair waits on the game.
    pub dual_wield: DualWieldTuning,
    /// When a gun's own physics body counts as held.
    pub(crate) gun_bodies: GunBodiesTuning,
}

impl Tuning for HoldFileTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.hold.validate()?;
        self.begin.validate()?;
        self.regions.validate()?;
        self.dual_wield.validate()?;
        self.gun_bodies
            .pinned_lately_ms
            .validate("gun_bodies.pinned_lately_ms", 5_000)
    }
}

/// How guns are picked up, handed between hands, and put away.
///
/// The hold's slides, reaches, and windows (see [`crate::controllers::weapons::hold`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldTuning {
    /// How long a gun takes to slide into the hand when drawn or picked up, or into a holster when
    /// put away, seconds.
    pub snap_s: f32,
    /// How near the held gun's pistol grip the free hand must come to take the gun over, metres at
    /// the player's scale.
    ///
    /// A touch on another gun region keeps that region's action.
    pub(crate) handle_radius_m: f32,
    /// The farthest a free hand may be from a gun's grip or handguard to take it, metres at the
    /// player's scale.
    ///
    /// The volume around the touched region otherwise reaches as far as the hand does,
    /// which would take a gun from any distance the palm ray meets it; beyond this reach the grab
    /// is refused, and within it the gun slides into the hand over [`HoldTuning::snap_s`].
    pub(crate) handover_max_m: f32,
    /// How near a gun on a rack or in a locker a hand must come to take it, metres at the player's
    /// scale.
    ///
    /// The reach is measured from the nearest point of the gun's grip-to-grip segment. Acquisition
    /// and completion use the same boundary.
    pub(crate) take_radius_m: f32,
    /// How near a gun in a character's hands a hand must come to take it, metres at the player's
    /// scale. Wider than a rack's, since the character moves while the hand closes.
    ///
    /// The reach is measured from the nearest point of the gun's grip-to-grip segment, and a hand
    /// within it takes the gun rather than the character holding it. Acquisition and completion use
    /// the same boundary.
    pub(crate) steal_radius_m: f32,
    /// How long the hand must stay near a holster after letting a gun go beside it for the gun to
    /// still go in, rather than fall.
    ///
    /// See
    /// [`crate::controllers::weapons::hold::dock::ReleaseIntent`]).
    pub(crate) release_intent_s: f32,
    /// How long a grab that picks up a weapon lets the game's pick-up button through. Long enough to
    /// reach the game, short enough that a later button press does not ride along.
    ///
    /// A [`crate::controllers::weapons::hold::button_pickup::grant`] lets the use-item input
    /// through: long enough for the injected click to reach the weapon handling a tick or two
    /// later, short enough that a button press after it does not ride along.
    pub(crate) use_item_grant_ms: Millis,
    /// How long a hand's aim target is used without an update.
    ///
    /// The target is read by the native armed-weapon update.
    pub(crate) target_max_age_ms: Millis,
    /// How guns are taken from characters' hands and holsters.
    pub steal: StealTuning,
    /// How a gun pushed out of a holster by a swap is thrown clear.
    pub swap: SwapTuning,
    /// How guns are taken from weapon racks.
    pub rack: RackTuning,
}

impl HoldTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("hold.snap_s", self.snap_s, 2.0)?;
        positive("hold.handle_radius_m", self.handle_radius_m, 1.0)?;
        positive("hold.handover_max_m", self.handover_max_m, 2.0)?;
        positive("hold.take_radius_m", self.take_radius_m, 2.0)?;
        positive("hold.steal_radius_m", self.steal_radius_m, 2.0)?;
        positive("hold.release_intent_s", self.release_intent_s, 5.0)?;
        self.use_item_grant_ms
            .validate("hold.use_item_grant_ms", 5_000)?;
        self.target_max_age_ms
            .validate("hold.target_max_age_ms", 5_000)?;
        self.steal.validate()?;
        self.swap.validate()?;
        self.rack.validate()
    }
}

/// How guns are taken from characters' hands and holsters.
///
/// See [`crate::controllers::weapons::hold::steal`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StealTuning {
    /// How near the player a character must be for their gun to be taken by hand. The grapple's
    /// snatch reaches further.
    pub(crate) notice_range_m: f32,
    /// How long a character stays a target after they were last seen in range.
    pub(crate) seen_for_ms: Millis,
    /// How hard taking a gun staggers the character it was taken from, as a multiple of what makes
    /// them stumble.
    ///
    /// See [`crate::controllers::weapons::hold::world::stagger_impulse`].
    pub(crate) over_stumble: f32,
    /// The most that stagger may be, as a share of what knocks the character down.
    pub(crate) under_ragdoll: f32,
}

impl StealTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("hold.steal.notice_range_m", self.notice_range_m, 100.0)?;
        self.seen_for_ms
            .validate("hold.steal.seen_for_ms", 10_000)?;
        range("hold.steal.over_stumble", self.over_stumble, 1.0, 10.0)?;
        range("hold.steal.under_ragdoll", self.under_ragdoll, 0.0, 1.0)
    }
}

/// How a gun pushed out of a holster by a swap is thrown clear.
///
/// A weapon is ejected from a socket a swap fills (see
/// [`crate::controllers::weapons::hold::swap`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwapTuning {
    /// How fast a pushed-out gun leaves its holster: enough to clear the body, slow enough to land at
    /// the player's feet.
    pub(crate) eject_mps: f32,
    /// How much a pushed-out gun goes up for each part it goes out. Higher throws it in a steeper arc.
    pub(crate) eject_lift: f32,
}

impl SwapTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("hold.swap.eject_mps", self.eject_mps, 20.0)?;
        nonnegative("hold.swap.eject_lift", self.eject_lift, 10.0)
    }
}

/// How guns are taken from weapon racks.
///
/// See [`crate::controllers::weapons::hold::rack`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RackTuning {
    /// How long a rack's gun stays hidden after one was taken from it, before it shows again.
    pub(crate) restock_after_ms: Millis,
    /// How long the game is waited on to hand over a rack's gun.
    ///
    /// The wait is for the rack's copy.
    pub copy_wait_ms: Millis,
    /// How long a rack's gun stays hidden when the taken gun never arrived or was never picked up.
    pub(crate) uncollected_ms: Millis,
    /// How racks that hold a pair of pistols are handled.
    pub paired: PairedRackTuning,
}

impl RackTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.restock_after_ms
            .validate("hold.rack.restock_after_ms", 10_000)?;
        self.copy_wait_ms
            .validate("hold.rack.copy_wait_ms", 30_000)?;
        self.uncollected_ms
            .validate("hold.rack.uncollected_ms", 60_000)?;
        self.paired.validate()
    }
}

/// How racks that hold a pair of pistols are handled.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairedRackTuning {
    /// How long a pistol rack is remembered after it was last seen.
    pub(crate) source_grace_ms: Millis,
    /// How long the game is waited on to hand over one pistol of the pair.
    pub copy_wait_ms: Millis,
    /// How far apart the two pistols on a rack are drawn: a little more than a pistol's thickness.
    ///
    /// Only racks with a limited stock draw the second pistol.
    pub(crate) stack_m: f32,
}

impl PairedRackTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.source_grace_ms
            .validate("hold.rack.paired.source_grace_ms", 30_000)?;
        self.copy_wait_ms
            .validate("hold.rack.paired.copy_wait_ms", 30_000)?;
        nonnegative("hold.rack.paired.stack_m", self.stack_m, 0.5)
    }
}

/// The grab spots placed on a held gun and the marks that show them.
///
/// The begin tick places these grip targets.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeginTuning {
    /// How far past the hand a grab spot on the held gun reaches, so the hand starts just inside it.
    pub(crate) gun_volume_margin_m: f32,
    /// How deep inside a grab spot on the held gun the hand starts, as a share of its radius. A grab
    /// spot the hand is further inside wins over the gun's.
    pub(crate) gun_volume_depth: f32,
    /// How large the marks that show grab spots are drawn.
    pub(crate) marks: MarksTuning,
}

impl BeginTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("begin.gun_volume_margin_m", self.gun_volume_margin_m, 0.5)?;
        range("begin.gun_volume_depth", self.gun_volume_depth, 0.01, 1.0)?;
        self.marks.validate()
    }
}

/// How large the marks that show grab spots are drawn.
///
/// A target reached within a radius is marked by the reach's diameter, kept within
/// [`MarksTuning::min_m`] and [`MarksTuning::max_m`], so the mark shows the spot without covering
/// what is around it.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MarksTuning {
    /// The smallest a mark is drawn.
    pub(crate) min_m: f32,
    /// The largest a mark is drawn.
    pub max_m: f32,
    /// The size of the mark where a held C4 charge would stick.
    pub(crate) charge_m: f32,
    /// The size of the mark on a foregrip the other hand is bracing.
    pub(crate) foregrip_m: f32,
}

impl MarksTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("begin.marks.min_m", self.min_m, 1.0)?;
        range("begin.marks.max_m", self.max_m, self.min_m, 1.0)?;
        positive("begin.marks.charge_m", self.charge_m, 1.0)?;
        positive("begin.marks.foregrip_m", self.foregrip_m, 1.0)
    }
}

/// How the holsters on the back and the hips take a gun the hand lets go of.
///
/// See [`crate::controllers::weapons::docks`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocksTuning {
    /// How long the holsters' last known places are used after updates stop.
    ///
    /// The sockets' attachment offers stay current this long after the input observations stop, for
    /// the mirror and the pouch models.
    pub(crate) attachments_max_age_ms: Millis,
    /// The farthest a holstered gun's grip may sit from the bone its holster rides.
    pub(crate) max_grip_offset_m: f32,
    /// How near, how fast, and where a let-go gun is drawn into a holster.
    pub attraction: AttractionTuning,
}

impl DocksTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.attachments_max_age_ms
            .validate("docks.attachments_max_age_ms", 5_000)?;
        positive("docks.max_grip_offset_m", self.max_grip_offset_m, 5.0)?;
        let a = &self.attraction;
        positive("docks.attraction.shoulder_m", a.shoulder_m, 2.0)?;
        positive("docks.attraction.hip_m", a.hip_m, 2.0)?;
        nonnegative("docks.attraction.back_front_m", a.back_front_m, 1.0)?;
        nonnegative("docks.attraction.back_floor_m", a.back_floor_m, 2.0)?;
        nonnegative("docks.attraction.hip_front_m", a.hip_front_m, 1.0)?;
        positive(
            "docks.attraction.back_max_speed_mps",
            a.back_max_speed_mps,
            50.0,
        )?;
        positive(
            "docks.attraction.hip_max_speed_mps",
            a.hip_max_speed_mps,
            50.0,
        )?;
        nonnegative("docks.attraction.speed_window_s", a.speed_window_s, 1.0)?;
        positive("docks.attraction.travel_mps", a.travel_mps, 50.0)?;
        positive("docks.attraction.max_travel_s", a.max_travel_s, 5.0)?;
        nonnegative("docks.attraction.exit_margin_m", a.exit_margin_m, 0.5)
    }
}

/// Where a hand touching a gun holds it, and the shape of a gun's parts.
///
/// See [`crate::controllers::weapons::regions`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionsTuning {
    /// How far outside the gun's outline a hand still touches the gun.
    pub reach_m: f32,
    /// How far from the pistol grip a hand still holds the grip.
    pub(crate) grip_radius_m: f32,
    /// How long a bracing hand takes to slide onto the grip.
    pub(crate) grip_slide_ms: Millis,
    /// The parts of a gun a hand can hold, measured from the grip: -Z along the barrel and +Y up.
    pub shape: GunShapeTuning,
}

impl RegionsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("regions.reach_m", self.reach_m, 1.0)?;
        positive("regions.grip_radius_m", self.grip_radius_m, 1.0)?;
        self.grip_slide_ms
            .validate("regions.grip_slide_ms", 5_000)?;
        self.shape.validate()
    }
}

/// The parts of a gun a hand can hold, measured from the grip: -Z along the barrel and +Y up.
///
/// The regions are in the gun's frame, from the grip's attach point (see
/// [`crate::controllers::weapons::regions::shape::classify`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GunShapeTuning {
    /// Where the bottom of the pistol grip is: down and a little back.
    pub(crate) grip_bottom_m: Vec3,
    /// How far along the barrel either side of the grip the grip hand covers.
    pub(crate) grip_reach_m: f32,
    /// How near the gun's action (the bolt or slide handle) a hand must be to touch it.
    pub(crate) action_radius_m: f32,
    /// How far a magazine hangs from the gun.
    pub(crate) magazine_length_m: f32,
    /// How thick a magazine is.
    pub(crate) magazine_radius_m: f32,
    /// How far past the foregrip the handguard reaches.
    pub(crate) past_foregrip_m: f32,
    /// How much of the way to the muzzle the handguard covers on a gun without a foregrip, from zero
    /// to one.
    pub(crate) handguard_share: f32,
    /// How thick a barrel is for the fingers wrapping it.
    pub(crate) barrel_diameter_m: f32,
    /// How thick a stock is for the fingers wrapping it.
    pub(crate) stock_diameter_m: f32,
}

impl GunShapeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        vec3("regions.shape.grip_bottom_m", self.grip_bottom_m, 1.0)?;
        nonnegative("regions.shape.grip_reach_m", self.grip_reach_m, 1.0)?;
        positive("regions.shape.action_radius_m", self.action_radius_m, 1.0)?;
        nonnegative(
            "regions.shape.magazine_length_m",
            self.magazine_length_m,
            1.0,
        )?;
        positive(
            "regions.shape.magazine_radius_m",
            self.magazine_radius_m,
            1.0,
        )?;
        nonnegative("regions.shape.past_foregrip_m", self.past_foregrip_m, 2.0)?;
        range(
            "regions.shape.handguard_share",
            self.handguard_share,
            0.0,
            1.0,
        )?;
        positive(
            "regions.shape.barrel_diameter_m",
            self.barrel_diameter_m,
            0.5,
        )?;
        positive("regions.shape.stock_diameter_m", self.stock_diameter_m, 0.5)
    }
}

/// How long the split of a dual-wielded pistol pair waits on the game.
///
/// The dual-wield split's waits (see [`crate::controllers::weapons::dual_wield::single::grant`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DualWieldTuning {
    /// How long the second pistol of a pair is waited for once asked for. As long as a respawn's own
    /// wait.
    pub(crate) twin_wait_s: f32,
    /// How long a pistol from a rack with unlimited stock is expected after the game picks it up.
    pub(crate) rack_copy_cover_s: f32,
    /// How long the pistols are waited for to come back after a reset.
    pub(crate) respawn_cover_s: f32,
}

impl DualWieldTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("dual_wield.twin_wait_s", self.twin_wait_s, 120.0)?;
        positive(
            "dual_wield.rack_copy_cover_s",
            self.rack_copy_cover_s,
            120.0,
        )?;
        positive("dual_wield.respawn_cover_s", self.respawn_cover_s, 120.0)
    }
}

/// When a gun's own physics body counts as held.
///
/// See [`crate::controllers::weapons::gun_bodies`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GunBodiesTuning {
    /// How recently the hand must have gripped a gun for it to count as in the hand.
    ///
    /// The grip is the rigid grip's pin.
    pub(crate) pinned_lately_ms: Millis,
}

/// Where the items drawn on the pouches sit.
///
/// See [`crate::controllers::weapons::pouch_models`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PouchModelsTuning {
    /// Where the grenade, the magazine, and the detonator sit on their pouches: at the centre, square
    /// to the body.
    pub model: ModelPlacement,
    /// Where the C4 charge sits on its pouch: at the centre, turned to lie flat on the chest.
    ///
    /// It is pitched down a quarter turn, so that the charge, whose in-hand model lies face up, lies
    /// flat on the chest with its face forward rather than standing out of it.
    pub charge: ModelPlacement,
}

impl PouchModelsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        for (path, placement) in [
            ("pouch_models.model", &self.model),
            ("pouch_models.charge", &self.charge),
        ] {
            vec3(&format!("{path}.offset_m"), placement.offset_m, 1.0)?;
            vec3(
                &format!("{path}.rotation_deg"),
                placement.rotation_deg,
                360.0,
            )?;
        }
        Ok(())
    }
}

/// How pressing an item onto its chest pouch puts it back.
///
/// See [`crate::controllers::weapons::pouch_return`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PouchReturnTuning {
    /// How a grenade is put back in the grenade pouch. The reach rises above the pouch, since a hand
    /// bringing a grenade back stops high.
    ///
    /// A grenade let go at shoulder height, above the pouch, falls rather than returning to it.
    pub grenade: PressTuning,
    /// How a C4 charge is put back in the C4 pouch: near its surface, without a deep push into the
    /// chest.
    ///
    /// The larger leave margin keeps a draw or a hand resting in the return volume from returning
    /// immediately.
    pub c4: PressTuning,
}

impl PouchReturnTuning {
    fn validate(&self) -> Result<(), Invalid> {
        for (path, press) in [
            ("pouch_return.grenade", &self.grenade),
            ("pouch_return.c4", &self.c4),
        ] {
            nonnegative(&format!("{path}.leave_margin_m"), press.leave_margin_m, 0.5)?;
            nonnegative(&format!("{path}.depth_m"), press.depth_m, 0.5)?;
            nonnegative(
                &format!("{path}.return_margin_m"),
                press.return_margin_m,
                0.5,
            )?;
            nonnegative(&format!("{path}.rise_m"), press.rise_m, 0.5)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(HOLD.get().validate(), Ok(()));
        assert_eq!(HOLSTERS.get().validate(), Ok(()));
    }
}
