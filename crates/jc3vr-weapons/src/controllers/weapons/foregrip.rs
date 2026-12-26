//! The two-handed weapon's foregrip: the off-hand grabs it, and the line between the hands then
//! sets the weapon's direction.
//!
//! A two-handed weapon rides its holding hand and aims by that hand alone. The foregrip acts on the
//! long gun held in one hand while the other is free, the wielded weapon or one armed in a hand
//! ([`crate::controllers::weapons::engine::lone_gun`]): a brace takes the other hand, so there is
//! one hold at most, keyed by its holding hand and its weapon. The foregrip is a grab volume for
//! the other hand around the weapon's own grip point for that hand (`WeaponBase::GetGripPosition`),
//! or, for a weapon without one, a point along the barrel. While the off-hand holds it:
//!
//! - the holding hand's poses turn about its grip so that the foregrip lies on the line from the
//!   holding hand to the off-hand, up to a limit, and less as the hands close in;
//! - the off-hand's poses move so that its grip lands on the foregrip, its fist turned onto the
//!   bore where it holds the handguard or the barrel, and the gun comes part of the way to meet
//!   it, so the drawn hands each stray from their controllers by part of the distance
//!   ([`seat`]);
//! - [`two_hand_grip`] reports the engaged grip, for the recoil spring to stiffen under and the
//!   one-handed weight to give way to.
//!
//! Both poses are made in [`apply`], which the held guns' support and weight targets run in the
//! body's hand composition ([`crate::controllers::weapons::gun_bodies::apply`]), so the IK targets,
//! the render-time late update, the gun's sight line, and the overlay all see the same two-handed
//! pose. The engine's own off-hand grip IK stays suppressed
//! ([`jc3vr_body::controllers::hands::secondary`]): the mod places the off-hand itself, on the
//! `MAIN` pass with the rest of the arm, so the late update corrects it like any other
//! controller-driven hand.
//!
//! Only an engaged hold braces the gun. A hold blending out after a release still poses the hands
//! until its weight reaches zero, but it is not a brace: a reader asking whether the gun is braced
//! checks [`Hold::engaged`].
//!
//! The weapon's geometry in the holding wrist's frame (the grip point and the barrel axis) is
//! measured on the input tick from the gun's last placement and the wrist target it was placed from
//! ([`GripGeometry`]), and frozen for the length of a hold, but for the foregrip's point, which
//! follows a hand sliding along the handguard or the barrel, and the pump.
//!
//! A pump-action's pump slides along the barrel under the off-hand
//! ([`crate::controllers::weapons::reload::travel`]): the reload publishes how far back the pump
//! is ([`set_pump_slide`]), and the foregrip moves back with it, so the drawn off-hand rides the
//! pump.
//!
//! The grip ends when the off-hand lets go of its grip; when the off-hand moves further than the
//! release distance from the foregrip; when the physical brace breaks; or when the weapon leaves
//! the hands. Engaging and releasing blend over the tuned time ([`ForegripTuning::blend_s`]).

mod seat;

use body_rig::math::smooth::smoothstep_between;
use glam::{Quat, Vec3};
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::hands::CockpitHand;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};
use parking_lot::Mutex;
use serde::Deserialize;

use crate::controllers::weapons::{foregrip::seat::seat, regions::GunRegion};

/// How the other hand takes and holds a gun's foregrip.
///
/// The foregrip's reach, blend, and limits: the `foregrip` section of the handling tuning
/// ([`crate::controllers::weapons::handling_tuning::HANDLING`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForegripTuning {
    /// How near the foregrip the other hand must close to take it.
    pub radius_m: f32,
    /// The farthest the other hand's palm may be from where it takes hold of the gun and still take
    /// it, no farther than the release distance, so a hand cannot take the gun and let go of it
    /// again at once.
    ///
    /// The gun comes part of the way to the palm and the palm the rest
    /// ([`gun_share`](Self::gun_share)), so this bounds how far the drawn hands stray from the
    /// controllers.
    pub(crate) reach_m: f32,
    /// How far the other hand may move from the foregrip before it lets go.
    pub(crate) release_distance_m: f32,
    /// How long the gun takes to swing onto the line between the hands when the foregrip is taken,
    /// and back when it is let go.
    pub blend_s: f32,
    /// Where the foregrip is taken to be, along the barrel from the holding wrist, on a gun with no
    /// foregrip of its own.
    pub(crate) fallback_distance_m: f32,
    /// How far apart the hands must be for the gun to aim along the line between them. Closer, the
    /// gun follows the holding hand alone.
    ///
    /// Closer, the line between them is too short to aim along; the two-handed pose fades out over the next `min_span_m` as the hands close in, so the weapon
    /// does not jump between the two.
    pub(crate) min_span_m: f32,
    /// The furthest the other hand may turn the gun away from where the holding hand points it.
    ///
    /// Past it the weapon stops turning, the off-hand falls away from
    /// the foregrip, and the hold lets go once that passes the release distance, so an off-hand
    /// that crosses behind the holding hand cannot spin the weapon round.
    pub(crate) max_turn_deg: f32,
    /// How much of the way from the other hand to its place on the gun the gun comes, from zero
    /// (only the hand moves) to one (only the gun moves).
    ///
    /// The rest is the other hand's, so the drawn hands each stray from the controllers by part of
    /// the distance rather than one hand by all of it. The gun's share moves the holding hand with
    /// it, since the gun rides that hand.
    pub(crate) gun_share: f32,
    /// How far off the bore the other hand's fist may point and still be laid along it, degrees.
    /// Zero leaves the hand turned as the controller is.
    ///
    /// A hand closed on the handguard or the barrel is turned about its grip by the shortest
    /// swing that lays its fist along the bore, forward or back, whichever is nearer the
    /// controller, keeping the controller's roll about it. Past this angle the fist keeps the
    /// controller's turn, so a deliberate odd hold stays odd.
    pub(crate) align_deg: f32,
    /// How many degrees short of that limit the fist starts to let go of the bore, so a hand turning
    /// through the limit does not jump.
    ///
    /// The limit is [`align_deg`](Self::align_deg).
    pub(crate) align_fade_deg: f32,
    /// How far out of the palm the bore of a handguard or barrel sits, metres at the player's
    /// scale: about half the handguard's depth, so the palm rests on it rather than the bore
    /// passing through the hand.
    pub(crate) palm_gap_m: f32,
}

/// The weapon's geometry in the holding hand's wrist frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GripGeometry {
    /// Where the off-hand's grip lands.
    pub foregrip: Vec3,
    /// The barrel's direction, a unit vector: the direction of the gun's sight line.
    pub barrel: Vec3,
    /// The sight line's origin.
    pub sight: Vec3,
    /// The first gun's muzzle: its current fire point.
    pub muzzle: Vec3,
    /// Whether the foregrip is the weapon's own grip point rather than the fallback along the
    /// barrel.
    pub native: bool,
    /// The first gun's own frame: its pose on the wrist, with the position in the wrist frame's
    /// units.
    pub gun: Pose,
}

/// A two-handed hold, engaged or blending out.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Hold {
    /// The hand the weapon rides.
    pub holder: Hand,
    /// The held weapon, which ends the hold when it changes.
    pub weapon: GamePtr<WeaponBase>,
    pub geometry: GripGeometry,
    /// The part of the gun the off-hand holds; the foregrip's point is where it closes on it.
    pub region: GunRegion,
    /// Whether the off-hand holds the foregrip; false while the hold blends out, when the hold no
    /// longer braces the gun.
    pub engaged: bool,
    /// The share of the two-handed pose, `0..=1`.
    pub weight: f32,
}

/// Why a hold ended.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Release {
    /// The off-hand let go of its grip: the foregrip is held only while the grip is, as a real
    /// foregrip is held.
    GripLetGo,
    /// The off-hand moved away from the foregrip.
    MovedAway,
    /// The physical brace broke: the tracked off-hand left the gun its body holds, though the
    /// two-handed pose still reached it.
    LeftTheGun,
    /// The weapon left the hands, or another weapon was drawn.
    WeaponGone,
    /// A hand lost tracking, or the controllers went inert.
    HandsGone,
}

impl Release {
    pub const fn label(self) -> &'static str {
        match self {
            Release::GripLetGo => "grip let go",
            Release::MovedAway => "moved away",
            Release::LeftTheGun => "left the gun",
            Release::WeaponGone => "weapon gone",
            Release::HandsGone => "hands gone",
        }
    }
}

/// The foregrip's state: the debug UI's readout, and the hold the weapon handling's readers check
/// for a brace (the engaged hold only).
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct ForegripStatus {
    pub hold: Option<Hold>,
    /// The last release, and how many holds have ended.
    pub last_release: Option<Release>,
    pub grabs: u64,
    pub releases: u64,
    /// The turn the last two-handed pose asked of the weapon, before the limit and the blend.
    pub turn: Option<Turn>,
}

/// The turn of one two-handed pose.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct Turn {
    /// The angle between where the holding hand points the foregrip and the line to the off-hand,
    /// degrees.
    pub wanted_deg: f32,
    /// Whether the limit ([`ForegripTuning::max_turn_deg`]) held the weapon back.
    pub limited: bool,
    /// The share of the pose the span between the hands lets through, `0..=1`.
    pub span_fade: f32,
}

/// An engaged two-hand grip, for the recoil spring and the one-handed weight.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TwoHandGrip {
    pub holder: Hand,
    /// The share of the two-handed pose, `0..=1`: one once the grip has fully engaged.
    pub weight: f32,
    /// The part of the gun the off-hand holds.
    pub region: GunRegion,
}

/// The engaged two-hand grip, or `None` while the weapon is held in one hand.
pub(crate) fn two_hand_grip() -> Option<TwoHandGrip> {
    engaged_hold().map(|h| TwoHandGrip {
        holder: h.holder,
        weight: h.weight,
        region: h.region,
    })
}

/// The engaged hold, or `None` while the weapon is held in one hand or a released hold blends
/// out. A fading hold is not a brace.
pub(crate) fn engaged_hold() -> Option<Hold> {
    STATE.lock().hold.filter(|h| h.engaged)
}

pub fn status() -> ForegripStatus {
    *STATE.lock()
}

/// Put the hands into the two-handed pose of the current hold, if any. `hands` are the
/// cockpit-frame hands indexed by [`Hand::index`].
pub fn apply(hands: &mut [Option<CockpitHand>; 2], config: &ForegripTuning) {
    let Some(hold) = posed_hold() else {
        return;
    };
    let (Some(holder), Some(off)) = (
        hands[hold.holder.index()],
        hands[hold.holder.other().index()],
    ) else {
        return;
    };
    let pose = hold_pose(&hold, holder, off, config);
    STATE.lock().turn = pose.map(|p| p.turn);
    if let Some(pose) = pose {
        hands[hold.holder.index()] = Some(pose.holder);
        hands[hold.holder.other().index()] = Some(pose.off);
    }
}

/// The current hold's placement geometry, including the pump's current travel.
pub(crate) fn posed_hold() -> Option<Hold> {
    let mut hold = STATE.lock().hold?;
    if let Some((weapon, back_m)) = *PUMP_SLIDE.lock()
        && weapon == hold.weapon
    {
        hold.geometry.foregrip = slid_foregrip(&hold.geometry, back_m);
    }
    Some(hold)
}

/// How far back along the barrel the pump of the weapon at `weapon` is, cockpit metres, or `None`
/// for no pump out. Published by the reload's input tick.
pub(crate) fn set_pump_slide(slide: Option<(GamePtr<WeaponBase>, f32)>) {
    *PUMP_SLIDE.lock() = slide.filter(|(_, m)| m.is_finite());
}

/// Whether the reload has the pump of the weapon at `weapon` out, so the pump sets where the
/// off-hand is along the barrel.
pub(crate) fn pumping(weapon: GamePtr<WeaponBase>) -> bool {
    PUMP_SLIDE.lock().is_some_and(|(w, _)| w == weapon)
}

/// The foregrip moved `back_m` back along the barrel, with the pump.
pub(crate) fn slid_foregrip(geometry: &GripGeometry, back_m: f32) -> Vec3 {
    geometry.foregrip - geometry.barrel * back_m
}

/// The hands in the pose of `hold`: the two-handed pose for an off-hand that steers the gun, and
/// for one that does not (on the stock), the off-hand seated on its point on the gun with the
/// holding hand as it is.
pub(crate) fn hold_pose(
    hold: &Hold,
    holder: CockpitHand,
    off: CockpitHand,
    config: &ForegripTuning,
) -> Option<TwoHandPose> {
    if hold.region.steers()
        && let Some(pose) = two_hand(holder, off, hold, config)
    {
        return Some(pose);
    }
    let seated = seat(holder, off, hold, config);
    Some(TwoHandPose {
        holder: seated.holder,
        off: seated.off,
        turn: Turn::default(),
    })
}

/// How far the off-hand's grip sits from the gun's held point once seated at the hold's full
/// weight, in the gun's own axes and the cockpit's metres: the palm's gap out of the palm where
/// the hand wraps the bore, with the hands as the pose seats them. Zero without a pose.
pub(crate) fn grip_shift_in_gun(
    hold: &Hold,
    holder: CockpitHand,
    off: CockpitHand,
    config: &ForegripTuning,
) -> Vec3 {
    let full = Hold {
        weight: 1.0,
        ..*hold
    };
    hold_pose(&full, holder, off, config).map_or(Vec3::ZERO, |pose| {
        let gun = pose.holder.wrist.orientation * hold.geometry.gun.orientation;
        gun.inverse() * (pose.off.grip.position - foregrip_point(&pose.holder, &full.geometry))
    })
}

/// The foregrip's point in the frame `holder` is given in.
pub(crate) fn foregrip_point(holder: &CockpitHand, geometry: &GripGeometry) -> Vec3 {
    holder
        .wrist
        .compose(Pose {
            position: geometry.foregrip,
            orientation: Quat::IDENTITY,
        })
        .position
}

/// The hands in a two-handed pose.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TwoHandPose {
    pub holder: CockpitHand,
    pub off: CockpitHand,
    pub turn: Turn,
}

/// The two-handed pose of `hold`: the holding hand turned about its grip so that the foregrip
/// lies on the line from its grip to the off-hand's, and the off-hand seated on the foregrip with
/// the gun come part of the way to it ([`seat`]).
///
/// The weapon turns by the rotation that carries the direction from the holding grip to the
/// foregrip onto that line, the shorter way round, so the weapon sits between the hands as the
/// weapon's own geometry has it (a foregrip below or beside the barrel leaves the barrel off the
/// line by as much) and keeps the roll the holding hand gives it. The turn stops at
/// `config.max_turn_deg`, and it fades out as the hands close in from twice `config.min_span_m` to
/// `config.min_span_m`. `None` when nothing of the pose is left or the geometry is degenerate,
/// leaving the hands as they are.
pub(crate) fn two_hand(
    holder: CockpitHand,
    off: CockpitHand,
    hold: &Hold,
    config: &ForegripTuning,
) -> Option<TwoHandPose> {
    let (turned, turn) = turn_holder(holder, off, hold, config)?;
    let seated = seat(turned, off, hold, config);
    Some(TwoHandPose {
        holder: seated.holder,
        off: seated.off,
        turn,
    })
}

/// The holding hand turned about its grip toward the line to the off-hand, with the turn it was
/// asked and how far it went.
fn turn_holder(
    holder: CockpitHand,
    off: CockpitHand,
    hold: &Hold,
    config: &ForegripTuning,
) -> Option<(CockpitHand, Turn)> {
    let pivot = holder.grip.position;
    let to_off = off.grip.position - pivot;
    let line = to_off.try_normalize()?;
    let pivot_in_wrist = holder.wrist.inverse().compose(holder.grip).position;
    let toward_foregrip =
        (holder.wrist.orientation * (hold.geometry.foregrip - pivot_in_wrist)).try_normalize()?;
    let span_fade = span_fade(to_off.length(), config.min_span_m);
    let contact_weight = hold.weight.clamp(0.0, 1.0);
    let steering_weight = contact_weight * span_fade;
    let full = Quat::from_rotation_arc(toward_foregrip, line);
    let (axis, wanted) = full.to_axis_angle();
    let max = config.max_turn_deg.to_radians().max(0.0);
    let turn_info = Turn {
        wanted_deg: wanted.to_degrees(),
        limited: wanted > max,
        span_fade,
    };
    if contact_weight <= 0.0 || !axis.is_finite() {
        return None;
    }
    let turn = Quat::from_axis_angle(axis, wanted.min(max) * steering_weight);
    let rotate = |p: Pose| Pose {
        position: pivot + turn * (p.position - pivot),
        orientation: (turn * p.orientation).normalize(),
    };
    let turned = CockpitHand {
        wrist: rotate(holder.wrist),
        grip: rotate(holder.grip),
        aim: rotate(holder.aim),
    };
    Some((turned, turn_info))
}

/// The share of the two-handed pose a span of `span` metres between the grips lets through: none
/// below `min_span`, all of it from twice `min_span`, and a smooth ramp between.
pub fn span_fade(span: f32, min_span: f32) -> f32 {
    smoothstep_between(min_span, 2.0 * min_span, span)
}

/// What the input tick knows about the hands and the weapon for the foregrip.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Inputs {
    /// Whether the foregrip may act: the active hands exist, which they do only under the
    /// controller scheme with a head pose and a controller frame.
    pub active: bool,
    /// The raw cockpit-frame hands, before any two-handed pose.
    pub hands: [Option<CockpitHand>; 2],
    /// The two-handed weapon in the hands and its measured geometry.
    pub weapon: Option<TwoHandedWeapon>,
    /// Whether the off-hand pressed its grip in the foregrip volume this tick.
    pub(crate) grab_pressed: bool,
    /// Whether the off-hand's grip is held, which keeps a hold.
    pub grip_held: bool,
    /// Where an engaged hold's off-hand has slid to along the gun, in the holding wrist's frame,
    /// and the region it is in there: a hold on a region the hand slides along follows it.
    pub slide: Option<(Vec3, GunRegion)>,
    /// Whether the physical brace of the off-hand broke since the last tick
    /// ([`jc3vr_body::controllers::held::guns::take_support_break`]).
    pub support_broke: bool,
}

/// A two-handed weapon in the hands.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct TwoHandedWeapon {
    pub holder: Hand,
    /// The native weapon object.
    pub native: GamePtr<WeaponBase>,
    /// `None` until the geometry has been measured. Its foregrip is where a grab this tick closes
    /// on the gun.
    pub geometry: Option<GripGeometry>,
    /// The part of the gun a grab this tick closes on.
    pub region: GunRegion,
}

/// What a tick did to the hold.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Transition {
    Grabbed,
    Released(Release),
}

/// Advance the hold by one input tick of `dt` seconds.
pub fn step(
    hold: Option<Hold>,
    inputs: &Inputs,
    dt: f32,
    config: &ForegripTuning,
) -> (Option<Hold>, Option<Transition>) {
    let rate = if config.blend_s > 0.0 {
        dt.max(0.0) / config.blend_s
    } else {
        1.0
    };
    let hold = hold.map(|h| slid(h, inputs.slide));
    let release = match (hold.filter(|h| h.engaged), inputs.weapon) {
        (Some(_), _) if !inputs.active => Some(Release::HandsGone),
        (Some(h), Some(w)) if w.native != h.weapon || w.holder != h.holder => {
            Some(Release::WeaponGone)
        }
        (Some(_), None) => Some(Release::WeaponGone),
        (Some(h), Some(_)) => match (
            inputs.hands[h.holder.index()],
            inputs.hands[h.holder.other().index()],
        ) {
            _ if !inputs.grip_held => Some(Release::GripLetGo),
            _ if inputs.support_broke => Some(Release::LeftTheGun),
            (Some(holder), Some(off)) => moved_away(h, holder, off, config),
            _ => Some(Release::HandsGone),
        },
        (None, _) => None,
    };
    if let Some(release) = release {
        let hold = hold.map(|h| Hold {
            engaged: false,
            ..h
        });
        return (fade(hold, rate), Some(Transition::Released(release)));
    }

    if let Some(h) = hold.filter(|h| h.engaged) {
        let weight = (h.weight + rate).min(1.0);
        return (Some(Hold { weight, ..h }), None);
    }
    let grab = inputs
        .weapon
        .filter(|_| inputs.active && inputs.grab_pressed)
        .and_then(|w| w.geometry.map(|g| (w, g)));
    if let Some((weapon, geometry)) = grab {
        let weight = hold
            .filter(|h| h.weapon == weapon.native && h.holder == weapon.holder)
            .map_or(0.0, |h| h.weight);
        let hold = Hold {
            holder: weapon.holder,
            weapon: weapon.native,
            geometry,
            region: weapon.region,
            engaged: true,
            weight: (weight + rate).min(1.0),
        };
        return (Some(hold), Some(Transition::Grabbed));
    }
    (fade(hold, rate), None)
}

/// Whether the off-hand has moved further than the release distance from the foregrip.
fn moved_away(
    hold: Hold,
    holder: CockpitHand,
    off: CockpitHand,
    config: &ForegripTuning,
) -> Option<Release> {
    (palm_from_place(hold, holder, off, config) > config.release_distance_m)
        .then_some(Release::MovedAway)
}

/// How far the off-hand's grip is from the foregrip's point on the gun, cockpit metres, measured
/// with the holding hand in its full turn and the gun not yet come to the hand: the distance the
/// hand and the gun split between them.
fn palm_from_place(
    hold: Hold,
    holder: CockpitHand,
    off: CockpitHand,
    config: &ForegripTuning,
) -> f32 {
    let holder = if hold.region.steers() {
        let full = Hold {
            weight: 1.0,
            ..hold
        };
        turn_holder(holder, off, &full, config).map_or(holder, |(turned, _)| turned)
    } else {
        holder
    };
    foregrip_point(&holder, &hold.geometry).distance(off.grip.position)
}

/// An engaged hold on a region the hand slides along, moved to where the hand has slid to while it
/// stays on such a region.
fn slid(hold: Hold, slide: Option<(Vec3, GunRegion)>) -> Hold {
    match slide {
        Some((point, region))
            if hold.engaged && hold.region.slides() && region.slides() && point.is_finite() =>
        {
            Hold {
                geometry: GripGeometry {
                    foregrip: point,
                    ..hold.geometry
                },
                region,
                ..hold
            }
        }
        _ => hold,
    }
}

/// A released hold blending out, dropped once its weight reaches zero.
fn fade(hold: Option<Hold>, rate: f32) -> Option<Hold> {
    hold.map(|h| Hold {
        weight: (h.weight - rate).max(0.0),
        ..h
    })
    .filter(|h| h.weight > 0.0)
}

/// Advance the shared hold by one input tick, and record what happened.
pub(super) fn tick(inputs: &Inputs, dt: f32, config: &ForegripTuning) -> Option<Transition> {
    let mut state = STATE.lock();
    let before = state.hold;
    let (hold, transition) = step(state.hold, inputs, dt, config);
    state.hold = hold;
    match transition {
        Some(Transition::Grabbed) => {
            state.grabs += 1;
            if let Some(h) = hold {
                tracing::debug!(
                    target: "controllers",
                    holder = ?h.holder,
                    foregrip = ?h.geometry.foregrip,
                    barrel = ?h.geometry.barrel,
                    native = h.geometry.native,
                    "foregrip grabbed"
                );
            }
        }
        Some(Transition::Released(release)) => {
            state.releases += 1;
            state.last_release = Some(release);
            if let Some(held) = before {
                note_release(&held, release, inputs, config);
            }
        }
        None => {}
    }
    transition
}

/// Log a release with how far the off-hand's palm was from its place on the gun, so a hold that
/// ends with `left the gun` or `moved away` shows what the hand and the gun had between them.
fn note_release(held: &Hold, release: Release, inputs: &Inputs, config: &ForegripTuning) {
    let off = held.holder.other();
    let from_place_m = inputs.hands[held.holder.index()]
        .zip(inputs.hands[off.index()])
        .map(|(holder, hand)| palm_from_place(*held, holder, hand, config));
    tracing::info!(
        target: "controllers",
        hand = off.label(),
        region = held.region.label(),
        reason = release.label(),
        from_place_m,
        release_distance_m = config.release_distance_m,
        weight = held.weight,
        "foregrip: the {} hand's hold on the gun ended",
        off.label()
    );
}

/// Drop any hold at once, for when the controllers stop acting.
pub(super) fn clear() {
    let mut state = STATE.lock();
    state.hold = None;
    state.turn = None;
    drop(state);
    *PUMP_SLIDE.lock() = None;
}

/// The pump's slide back along the barrel, by weapon; a leaf slot.
static PUMP_SLIDE: Mutex<Option<(GamePtr<WeaponBase>, f32)>> = Mutex::new(None);

static STATE: Mutex<ForegripStatus> = Mutex::new(ForegripStatus {
    hold: None,
    last_release: None,
    grabs: 0,
    releases: 0,
    turn: None,
});

#[cfg(test)]
mod tests;
