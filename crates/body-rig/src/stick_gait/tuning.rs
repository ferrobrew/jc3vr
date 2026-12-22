//! The stick gait's tuning: the bands' edges, the legs' turn, the twist's split, and the
//! side-stepper's stride. Angles are degrees, times seconds, distances metres, speeds metres per
//! second.

/// How the legs follow the stick's travel.
///
/// The stick gait's tuning.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GaitTuning {
    /// Travel within this of the facing keeps the forward clip, with the legs turned to the travel.
    pub forward_deg: f32,
    /// Travel past this from the facing is backward: the legs face away from it and step back.
    ///
    /// Between this and `forward_deg` the legs turn back toward the facing as the travel swings
    /// round, so the travel against the legs runs from forward at one edge to backward at the
    /// other, with no jump at either.
    pub back_deg: f32,
    /// Up to this speed the legs turn as at a walk.
    pub walk_to_mps: f32,
    /// From this speed the legs turn as at a run: toward the travel, as far as `run_reach_deg`.
    pub run_from_mps: f32,
    /// The furthest the legs turn from the facing at a run: square to it, which faces a sideways
    /// run.
    ///
    /// The chest turns from the legs toward the player's torso as far as `torso_limit_deg`, and the
    /// head makes up the rest. What this leaves past that limit is how far the drawn chest, and the
    /// guns on its back, stand round from the player's own. A travel further round than this slides
    /// by the difference until the backward cap hands the feet to the stepper.
    pub run_reach_deg: f32,
    /// At a run, a travel past the reach within this of straight back keeps the legs on the side
    /// they turned to, rather than following the travel's side across the back.
    pub run_back_hold_deg: f32,
    /// The furthest the chest turns from the legs.
    pub torso_limit_deg: f32,
    /// The furthest the head comfortably turns from the chest.
    pub neck_limit_deg: f32,
    /// Below this speed the body counts as standing: the legs turn back to the facing and the
    /// stepper stops stepping.
    pub stand_mps: f32,
    /// How quickly the legs follow their turn. Lower is snappier.
    ///
    /// The smoothing time of a critically damped spring.
    pub leg_follow_s: f32,
    /// The fastest the legs turn, in degrees per second.
    pub leg_slew_deg_s: f32,
    /// The stepper takes the feet once the travel is this far from the legs' forward.
    pub engage_deg: f32,
    /// The stepper gives the feet back to the clip once the travel is within this of the legs'
    /// forward.
    pub release_deg: f32,
    /// The stepper takes the feet only below this speed; above it the clip keeps them, turned.
    ///
    /// Keep it above `run_from_mps`, so that by the time the clip takes the feet back the legs
    /// face as at a run: between the two the legs swing from the walk's turn to the run's, and a
    /// clip played over them meanwhile would slide. Keep it well above the backward cap's speed
    /// (`backward_cap.speed_mps`) too, so that the stepper already has the feet while the legs
    /// swing round to step backward.
    pub stepper_max_mps: f32,
    /// The side-stepper's stride.
    pub stepper: StepperTuning,
}

impl GaitTuning {
    pub const fn new() -> Self {
        Self {
            forward_deg: 45.0,
            back_deg: 135.0,
            walk_to_mps: 1.6,
            run_from_mps: 2.4,
            run_reach_deg: 90.0,
            run_back_hold_deg: 20.0,
            torso_limit_deg: 70.0,
            neck_limit_deg: 70.0,
            stand_mps: 0.2,
            leg_follow_s: 0.15,
            leg_slew_deg_s: 360.0,
            engage_deg: 15.0,
            release_deg: 8.0,
            stepper_max_mps: 3.5,
            stepper: StepperTuning::new(),
        }
    }
}

impl Default for GaitTuning {
    fn default() -> Self {
        Self::new()
    }
}

/// How the side-stepper strides.
///
/// The side-stepper's tuning.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct StepperTuning {
    /// The ankles' spread across the legs at rest.
    pub stance_width_m: f32,
    /// The closest the ankles come across the legs.
    ///
    /// A sideways stride widens the stance so that the trailing foot lands this far from the
    /// leading one, and a landing is held this far out regardless.
    pub min_gap_m: f32,
    /// The stride's rate at a standstill, cycles (two steps) per second.
    ///
    /// With `cycle_per_mps`, what a person takes: about two steps a second at a walk and three at a
    /// backward jog. The legs' reach shortens a stride it cannot make, and the steps come quicker.
    pub cycle_base_hz: f32,
    /// How much the stride's rate rises with speed, cycles per second per metre per second.
    pub cycle_per_mps: f32,
    /// The fastest stride, cycles per second.
    pub cycle_max_hz: f32,
    /// The share of each cycle a foot spends in the air at a walk.
    pub swing_share: f32,
    /// The share of each cycle a foot spends in the air at a jog: at a half, one foot lifts as the
    /// other lands, and above it both are in the air for a moment.
    pub jog_swing_share: f32,
    /// While a walk steps no quicker than this, in cycles per second, the feet spend a walk's share
    /// of the cycle in the air.
    pub jog_from_hz: f32,
    /// Where a walk would have to step this quickly or quicker, in cycles per second, the feet spend
    /// a jog's share of the cycle in the air.
    pub jog_full_hz: f32,
    /// How far below their full height the hips come at a stride's ends, which sets how far a foot
    /// may stand from its hip: deeper allows a longer stride and slower steps.
    ///
    /// Full height is the hip joint straight over the ankle on a straight leg.
    pub stride_crouch_m: f32,
    /// The share of the leg's straight length the stepper's feet are kept within, so the knee keeps
    /// a little bend.
    pub reach_share: f32,
    /// How long the hips take to come down for the stride as the stepper takes the feet, and to
    /// rise again as it gives them back, seconds.
    pub crouch_ease_s: f32,
    /// The furthest the pelvis comes down for the stepper's feet, however far one was left behind.
    pub max_drop_m: f32,
    /// Sideways, the share of a cycle by which the trailing foot follows the leading one: below a
    /// half, the trailing foot closes up soon after the leading one lands, a step-together.
    /// Forward and backward the feet alternate evenly.
    pub side_lag: f32,
    /// How far across the legs the travel must point, as a share of it, before the foot on its
    /// side leads; straighter forward or back the lead stays as it was.
    pub lead_across: f32,
    /// A foot that could not lift at the start of its turn (the other was still in the air) lifts
    /// as soon as it can, and lands by the turn's end, but takes at least this share of a swing.
    pub late_swing_min_share: f32,
    /// The quickest a step goes however far the body has left the other foot behind, seconds.
    pub swing_min_s: f32,
    /// How high a full step lifts the ankle.
    pub lift_m: f32,
    /// A step this long or longer lifts the ankle the full `lift_m`; a shorter one lifts it less.
    pub lift_full_step_m: f32,
    /// The ankle's height over the ground when the foot stands.
    pub ankle_height_m: f32,
    /// A foot the stepper takes this far or more above standing height is in the air, and
    /// finishes a swing rather than standing where it is.
    pub airborne_m: f32,
    /// A planted foot further than this from where it belongs steps at once, whatever the phase.
    pub leash_m: f32,
    /// Once the body stands, a foot further than this from where it belongs steps back under it.
    pub settle_m: f32,
    /// How long a step takes once the body stands still.
    pub settle_step_s: f32,
    /// How long a step handing a foot back to the clip takes, whatever the speed: the swing
    /// chases the clip's ankle, which a shorter swing would overtake at a sprint.
    pub handback_step_s: f32,
    /// From this speed the stepper hands the feet back one close behind the other, as a run's feet
    /// go, rather than one whole step apart.
    pub handback_together_mps: f32,
    /// At speed, the longest the second foot waits after the first before it is handed back too,
    /// seconds. Each foot goes as its clip foot lifts, so that its swing runs into the clip's, and
    /// no later than this.
    pub handback_stagger_s: f32,
    /// How far each knee points out from the legs' forward.
    pub knee_out_deg: f32,
    /// How far ahead of the hip the knee hint sits.
    pub knee_hint_m: f32,
}

impl StepperTuning {
    pub const fn new() -> Self {
        Self {
            stance_width_m: 0.28,
            min_gap_m: 0.14,
            cycle_base_hz: 0.46,
            cycle_per_mps: 0.42,
            cycle_max_hz: 2.4,
            swing_share: 0.38,
            jog_swing_share: 0.5,
            jog_from_hz: 1.05,
            jog_full_hz: 1.8,
            stride_crouch_m: 0.115,
            reach_share: 0.99,
            crouch_ease_s: 0.2,
            max_drop_m: 0.2,
            side_lag: 0.4,
            lead_across: 0.2,
            late_swing_min_share: 0.3,
            swing_min_s: 0.15,
            lift_m: 0.1,
            lift_full_step_m: 0.3,
            ankle_height_m: 0.09,
            airborne_m: 0.05,
            leash_m: 0.5,
            settle_m: 0.08,
            settle_step_s: 0.3,
            handback_step_s: 0.22,
            handback_together_mps: 2.0,
            handback_stagger_s: 0.08,
            knee_out_deg: 12.0,
            knee_hint_m: 0.5,
        }
    }
}

impl Default for StepperTuning {
    fn default() -> Self {
        Self::new()
    }
}
