//! The weight's tuning, by weapon class: the `heft` section of the handling tuning
//! ([`crate::controllers::weapons::handling_tuning::HANDLING`]).

use jc3vr_body::{controllers::held::guns::HeftClass, tuning::Millis};
use serde::Deserialize;

/// How heavy guns feel: held in one hand, a long gun sags, trails the hand, sways, kicks harder,
/// and scatters wider, by weapon class.
///
/// All of it is scaled by the weapon's class; braced on the foregrip, a gun keeps a lighter weight
/// of its own ([`BracedHeft`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heft {
    /// How far the hand must be from the head for the gun to start sagging more with reach.
    pub(crate) reach_near_m: f32,
    /// How far the hand must be from the head for the extra sag with reach to be full.
    pub(crate) reach_far_m: f32,
    /// How fast a one-handed gun sways, hertz.
    ///
    /// The two axes run at incommensurate multiples of it.
    pub(crate) sway_hz: f32,
    /// How fast the side-to-side sway runs compared with the up-and-down sway.
    pub(crate) sway_yaw_ratio: f32,
    /// How far out of step the side-to-side sway is with the up-and-down sway, radians.
    pub(crate) sway_yaw_phase: f32,
    /// How much of the sway is side to side rather than up and down.
    pub(crate) sway_yaw_share: f32,
    /// How much of the sway shows with the hand close in. All of it shows at full reach.
    pub(crate) sway_near_share: f32,
    /// The furthest a one-handed gun may trail or sag away from the controller.
    pub(crate) max_angle_deg: f32,
    /// How long the weight keeps acting on a gun without an update.
    ///
    /// A published weapon stays in effect this long without a new input tick.
    pub(crate) target_ms: Millis,
    /// After a pause in updates longer than this, the gun snaps back to the hand rather than swinging.
    ///
    /// A gap longer than this between reads puts the spring at rest on its target.
    pub(crate) max_gap_ms: Millis,
    /// How pistols, revolvers, and SMGs weigh in one hand.
    pub sidearm: HeftTuning,
    /// How assault rifles, shotguns, and sniper rifles weigh in one hand.
    pub rifle: HeftTuning,
    /// How rocket and grenade launchers, miniguns, and the other heavy and special weapons weigh in
    /// one hand.
    pub heavy: HeftTuning,
    /// How heavy a gun braced in both hands feels.
    pub braced: BracedHeft,
}

impl Heft {
    /// The one-handed tuning of a gun of `class`.
    pub fn tuning(&self, class: HeftClass) -> HeftTuning {
        match class {
            HeftClass::Sidearm | HeftClass::Smg => self.sidearm,
            HeftClass::Rifle => self.rifle,
            HeftClass::Heavy => self.heavy,
        }
    }
}

/// How heavy a gun braced in both hands feels: it lags a quick swing a little and sags a little.
///
/// The gun follows where the hands turn it on a critically damped spring, so it lags a quick swing
/// a little and settles on the aim without overshooting. The hands are carried with the gun, so they stay on
/// it. Pistols and revolvers carry none.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BracedHeft {
    /// How heavy a braced gun feels: one is the classes' tuning, zero carries no weight, and two
    /// lags twice as long and sags twice as far.
    pub strength: f32,
    /// The furthest a braced gun may lag or sag from where the hands point it, so the drawn hands
    /// never stray far from the controllers.
    pub(crate) max_angle_deg: f32,
    /// How SMGs weigh when braced, the lightest.
    pub smg: BracedTuning,
    /// How assault rifles, shotguns, and sniper rifles weigh when braced.
    pub rifle: BracedTuning,
    /// How launchers, miniguns, and the other heavy and special weapons weigh when braced, the
    /// heaviest.
    pub heavy: BracedTuning,
}

impl BracedHeft {
    /// The braced tuning of a gun of `class`, before its strength.
    pub fn tuning(&self, class: HeftClass) -> BracedTuning {
        match class {
            HeftClass::Sidearm => BracedTuning::NONE,
            HeftClass::Smg => self.smg,
            HeftClass::Rifle => self.rifle,
            HeftClass::Heavy => self.heavy,
        }
    }
}

/// How one class of gun weighs when braced in both hands.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BracedTuning {
    /// How far the barrel droops.
    pub sag_deg: f32,
    /// How tightly the gun follows the hands, per second squared. Higher lags less; zero follows
    /// rigidly.
    ///
    /// The stiffness of the critically damped spring the gun follows the hands on: a swing at a
    /// steady speed trails by about twice the speed over the stiffness's square root.
    pub stiffness: f32,
}

impl BracedTuning {
    /// No weight at all: the braced gun follows the hands as they are.
    pub const NONE: Self = Self {
        sag_deg: 0.0,
        stiffness: 0.0,
    };

    /// This tuning at `strength`: the sag scaled by it, and the stiffness by its inverse square,
    /// so that the lag scales with it. Zero or less carries no weight.
    pub(crate) fn at_strength(self, strength: f32) -> Self {
        if !(strength.is_finite() && strength > 0.0) {
            return Self::NONE;
        }
        Self {
            sag_deg: self.sag_deg * strength,
            stiffness: self.stiffness / (strength * strength),
        }
    }
}

/// How one class of gun weighs in one hand.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeftTuning {
    /// How far the barrel droops with the hand close to the body.
    pub sag_deg: f32,
    /// How much further the barrel droops with the arm extended.
    pub(crate) reach_sag_deg: f32,
    /// How tightly the gun follows the hand's turns, per second squared. Higher lags less; zero
    /// follows rigidly.
    ///
    /// The stiffness of the spring the weapon follows the hand's rotation on.
    pub(crate) lag_stiffness: f32,
    /// How much the trailing gun settles without wobbling: one settles cleanly, and below one it
    /// overshoots.
    ///
    /// The spring's damping ratio: one is critically damped.
    pub(crate) lag_damping_ratio: f32,
    /// How far the gun sways.
    pub sway_deg: f32,
    /// How much harder the gun kicks in one hand, as a multiplier.
    pub kick_scale: f32,
    /// How much wider the gun's shots scatter in one hand, as a multiplier.
    pub(crate) spread_scale: f32,
}

impl HeftTuning {
    /// No weight at all: the weapon follows the hand as it is.
    pub const NONE: Self = Self {
        sag_deg: 0.0,
        reach_sag_deg: 0.0,
        lag_stiffness: 0.0,
        lag_damping_ratio: 1.0,
        sway_deg: 0.0,
        kick_scale: 1.0,
        spread_scale: 1.0,
    };
}
