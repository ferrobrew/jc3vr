//! Who poses the torso: the hand-over table between the procedural body and the game's animation,
//! and the spring that blends the torso from one to the other. Pure.
//!
//! The game's animation keeps the lower body. A standing stunt position is the on-foot animation
//! (the vehicle's interaction node carries the character without changing the root); the
//! helicopter hang keeps the animation's hips. The torso (the spine, the neck, the head, and the
//! clavicles) is posed on the animation's hips where the table gives it to the player, the arms are
//! the controllers' in every case, through the hand IK, and the head is the headset's, through the
//! head override.
//!
//! [`classify`] reads the character's state and names the case, first match winning:
//!
//! | Case | Torso |
//! | --- | --- |
//! | not in the headset, not in gameplay (menus, cutscenes) | animation |
//! | in a scripted sequence | animation |
//! | dead | animation, at once |
//! | ragdoll | animation, at once |
//! | getting up from a ragdoll | animation |
//! | seated and riding in a vehicle | procedural on the seat's hips |
//! | standing in a vehicle's stunt area (a roof, a deck, a wing) | procedural on the clip's hips (its animation is the on-foot one) |
//! | hanging in a helicopter's stunt position | procedural on the animation's hips |
//! | in or on a vehicle otherwise (entering, leaving, a mounted gun, a stunt traversal) | animation |
//! | attached to a wall at the end of a grapple, a hang | procedural on the attach's hips |
//! | reeling in on the grapple line near the ground, or winding up for it on the ground | procedural |
//! | the grapple line's lock (read by [`classify_locked`]) | procedural on the line's hips |
//! | grapple traversal, hanging, stunt traversal, grapple struggle | animation, after a flight's hold |
//! | the grapple's ledge climb | animation |
//! | swimming | procedural on the swim's hips |
//! | the wingsuit and the skydive (the arms follow the player's) | animation |
//! | the parachute | procedural on the harness's hips |
//! | a fall past the jump's grace | procedural |
//! | a hit reaction (a stumble or a knock-back), for a hold after its act | animation |
//! | climbing with the hands | procedural |
//! | a jump, within the grace | procedural |
//! | an authored one-off (a locomotion one-off, a hard landing, a context action, a full-body pickup, cover) | animation |
//! | on foot without the movement task running | animation, after a flight's hold |
//! | on foot on the ground | procedural |
//!
//! [`TorsoBlend`] eases the torso's weight toward its case's with a critically damped spring,
//! quicker toward the animation than back, and at once where the case says so. A fall is
//! procedural however it began, so a landing never meets the clip's torso, which bends forward and
//! hunches round the head under a view held upright. A reel that pulls Rico along near the ground
//! keeps the torso procedural too, so the neck cranes up to the tracked, level view instead of the
//! clip's low, forward-pitched head carrying the view into the collar; the clip keeps the legs.
//! The grapple line's lock plays the same reel clip, folding Rico's head down toward his hips
//! under a view held over the root, so its torso is procedural as well, on the hips the firm
//! ragdoll swings. A flight keeps the torso for a while through the cases that are not a fall: a
//! grapple traversal, or a takeoff not yet classified, that follows a jump, the parachute, or the
//! lock leaves it procedural for the tuning's `blend.flight_hold_s` of the simulation's time,
//! which each jump, spell under the parachute, or tick of the lock renews. The canopy closed and
//! opened again around a grapple's reel then never hands the torso to the animation and back
//! within a second, and the release's few ticks of the reel's traversal before the fall keep it.

use body_rig::math::smooth::critically_damped;

use crate::controllers::body::procedural::tuning::ProceduralTuning;

/// Why the torso is posed the way it is: the case [`classify`] matched.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub enum Case {
    #[default]
    NotInHeadset,
    NotInGameplay,
    Sequence,
    Dead,
    Ragdoll,
    GettingUp,
    /// Seated and riding in a vehicle: not entering, leaving, or on a mounted gun.
    Seated,
    /// Standing in a vehicle's stunt area: a car's roof, a boat's deck, a plane's wing. The
    /// animation is the on-foot one, but the character is carried by the vehicle's interaction
    /// node, so it keeps its own case: the torso is procedural on the clip's hips, and the view
    /// hangs from the clip's head rather than from the root.
    StuntStanding,
    /// Hanging in a helicopter's stable stunt idle, not traversing onto or off it.
    StuntHanging,
    Vehicle,
    /// Attached to a wall at the end of a grapple's reel: a hang the clip holds still.
    GrappleAttach,
    /// Reeling in on the grapple line near the ground, or winding up for the reel on the ground: the
    /// torso follows the tracked head and the view holds the root, while the clip keeps the legs.
    GroundReel,
    Traversal,
    GrappleLock,
    LedgeClimb,
    Swimming,
    /// In the wingsuit, or going into it, or in the game's skydive (free fall), which presents as
    /// it. The arms follow the player's apart from the torso.
    Wingsuit,
    Parachute,
    /// Falling past the jump's grace.
    Flight,
    HitReaction,
    HandClimb,
    Jump,
    AuthoredMotion,
    NoMovementTask,
    OnFoot,
}

impl Case {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotInHeadset => "not in the headset",
            Self::NotInGameplay => "not in gameplay",
            Self::Sequence => "scripted sequence",
            Self::Dead => "dead",
            Self::Ragdoll => "ragdoll",
            Self::GettingUp => "getting up",
            Self::Seated => "seated in a vehicle",
            Self::StuntStanding => "standing on a vehicle",
            Self::StuntHanging => "hanging from a helicopter",
            Self::Vehicle => "vehicle",
            Self::GrappleAttach => "grapple wall attach",
            Self::GroundReel => "ground grapple reel",
            Self::Traversal => "grapple or stunt traversal",
            Self::GrappleLock => "grapple line locked",
            Self::LedgeClimb => "grapple ledge climb",
            Self::Swimming => "swimming",
            Self::Wingsuit => "wingsuit",
            Self::Parachute => "parachute",
            Self::Flight => "a fall past the jump's grace",
            Self::HitReaction => "hit reaction",
            Self::HandClimb => "climbing with the hands",
            Self::Jump => "jump",
            Self::AuthoredMotion => "authored motion",
            Self::NoMovementTask => "movement task not running",
            Self::OnFoot => "on foot",
        }
    }

    /// The torso's weight the case asks for.
    pub const fn target(self) -> f32 {
        match self {
            Self::OnFoot
            | Self::Jump
            | Self::HandClimb
            | Self::Parachute
            | Self::Seated
            | Self::StuntStanding
            | Self::StuntHanging
            | Self::GrappleAttach
            | Self::GroundReel
            | Self::GrappleLock
            | Self::Flight
            | Self::Swimming => 1.0,
            _ => 0.0,
        }
    }

    /// Whether a clip, a script, or physics poses Rico's whole body while he is out of a seat,
    /// and can carry his head anywhere against the root: a traversal or a hang, a ledge climb, the
    /// wingsuit, the parachute, a fall, a ragdoll and the get-up after it, a hit reaction, an
    /// authored motion such as a hard landing, a takeoff the mode detection has not classified
    /// yet, or standing on a vehicle's roof, whose stunt clips crouch and step down with the arms
    /// across the face. The camera keeps its eyes out in front of the animated face in these.
    pub(crate) const fn game_poses_body(self) -> bool {
        matches!(
            self,
            Self::Dead
                | Self::StuntStanding
                | Self::Ragdoll
                | Self::GettingUp
                | Self::GrappleAttach
                | Self::Traversal
                | Self::GrappleLock
                | Self::LedgeClimb
                | Self::Wingsuit
                | Self::Parachute
                | Self::Flight
                | Self::HitReaction
                | Self::AuthoredMotion
                | Self::NoMovementTask
        )
    }

    /// Whether the animation takes over at once, with no blend: a ragdoll writes the pose
    /// itself, and a death's fall is a ragdoll or an authored clip from its first tick.
    pub const fn snaps(self) -> bool {
        matches!(self, Self::Dead | Self::Ragdoll)
    }

    /// Whether the case renews the torso's hold through a flight: the procedural cases in the air.
    const fn renews_flight_hold(self) -> bool {
        matches!(self, Self::Jump | Self::Parachute | Self::GrappleLock)
    }

    /// Whether the torso's hold through a flight keeps the torso procedural in the case: the
    /// animation's cases a flight passes through between a jump or the parachute and the next. A
    /// fall is procedural of itself, and stays in the set so that the hold runs down through it: a
    /// reel after a long fall finds the hold spent.
    const fn within_flight_hold(self) -> bool {
        matches!(self, Self::Flight | Self::Traversal | Self::NoMovementTask)
    }

    /// Whether the headset's view is held in the case rather than hung from the animated head:
    /// upright, with the eyes on the tracked neck model, from the neutral head over the root or,
    /// where [`view_follows_head`](Self::view_follows_head), from the followed animated head.
    /// That is everything that happens to Rico on foot, through a fall and its landing, a stumble,
    /// an authored one-off, a ragdoll and its get-up, and a death. The player stands on their own
    /// feet through all of it, so no clip turns their view. The grapple line's lock, a reel-in
    /// along the ground, and the parachute hold the root as well: the physics that swings the body
    /// in the lock and the reel does not turn the view, under the parachute the held head and frame
    /// lean with the root's tilt ([`crate::controllers::locomotion::swing`]), and the procedural
    /// torso of a ground reel and of the lock cranes the neck up to the level view. Standing on a
    /// vehicle's roof is walking on a moving floor: its clips are the on-foot ones, which bob the
    /// animated head as they step, and the vehicle carries the root the view stands over.
    /// Vehicles' seats and traversals, the helicopter's hang, the grapple's other traversals and
    /// hangs, the ledge climb, swimming, the wingsuit, and scripted sequences keep the animated
    /// head.
    pub(crate) const fn view_holds_root(self) -> bool {
        matches!(
            self,
            Self::OnFoot
                | Self::StuntStanding
                | Self::Jump
                | Self::HandClimb
                | Self::Flight
                | Self::HitReaction
                | Self::AuthoredMotion
                | Self::NoMovementTask
                | Self::GrappleLock
                | Self::GroundReel
                | Self::Parachute
                | Self::Ragdoll
                | Self::GettingUp
                | Self::Dead
        )
    }

    /// Whether the held view follows Rico's animated head rather than standing over the root: a
    /// ragdoll, its get-up, and a death carry the body far from the root for seconds and leave it
    /// somewhere else, so a view held over the root would float away from the body.
    pub(crate) const fn view_follows_head(self) -> bool {
        matches!(self, Self::Ragdoll | Self::GettingUp | Self::Dead)
    }

    /// Whether a clip or the physics may carry Rico's head down to the ground, so the view's floor
    /// holds it above the ground: every case but those that hold the body where the root does not
    /// stand on the ground under it (a seat, a hang from the hands or a line, a climb, a swim).
    pub(crate) const fn head_may_lie(self) -> bool {
        !matches!(
            self,
            Self::Seated
                | Self::StuntHanging
                | Self::Vehicle
                | Self::GrappleAttach
                | Self::Traversal
                | Self::GrappleLock
                | Self::LedgeClimb
                | Self::Swimming
                | Self::HandClimb
        )
    }

    /// Whether the held view escapes to the animated head when a clip carries the head well away
    /// from the root for longer than a dip: a landing (which reads as on foot once grounded), a
    /// fall, a stumble, an authored one-off, or the movement task stopping, on the ground or on a
    /// vehicle's roof. A jump and a climb by the hands stay over the root.
    pub(crate) const fn view_may_escape(self) -> bool {
        matches!(
            self,
            Self::OnFoot
                | Self::StuntStanding
                | Self::Flight
                | Self::HitReaction
                | Self::AuthoredMotion
                | Self::NoMovementTask
        )
    }
}

/// What the character is doing, as [`classify`] needs it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct CharacterState {
    pub(crate) in_headset: bool,
    pub in_gameplay: bool,
    /// Driven by a scripted sequence.
    pub sequence: bool,
    pub dead: bool,
    pub ragdoll: bool,
    pub getting_up: bool,
    pub vehicle: bool,
    /// Seated and riding in the vehicle, not in a stunt position: a narrower [`vehicle`](Self::vehicle).
    pub seated: bool,
    /// Standing in a vehicle's stunt area, not traversing it: a narrower [`vehicle`](Self::vehicle).
    pub(crate) stunt_standing: bool,
    /// Hanging in a helicopter's stable stunt idle, not traversing it.
    pub(crate) stunt_hanging: bool,
    pub traversal: bool,
    /// Attached to a wall at the end of a grapple's reel.
    pub(crate) grapple_attach: bool,
    /// Reeling in on the grapple line near the ground, or winding up for the reel on the ground.
    pub(crate) ground_reel: bool,
    /// Climbing over a ledge at the end of a grapple.
    pub(crate) ledge_climb: bool,
    pub swimming: bool,
    /// In the wingsuit, or going into it, or skydiving.
    pub wingsuit: bool,
    /// Under the parachute.
    pub parachute: bool,
    /// Falling past the jump's grace.
    pub flight: bool,
    /// Within the hold of a stumble's or a knock-back's act.
    pub(crate) hit_reaction: bool,
    /// Hanging from a hand that grips the world.
    pub(crate) hand_climb: bool,
    /// In the air within the jump's grace: a jump, a fall, or the proxy off its support. It wins
    /// over a movement task that ran this tick, which it can on the tick the body leaves the ground.
    pub jump: bool,
    pub(crate) authored_motion: bool,
    /// Whether the on-foot movement task ran since the last gate.
    pub(crate) movement_task: bool,
}

/// Whether a reel-in's height over the ground places it on the ground, within `near_ground_m`.
pub(crate) fn reeling_near_ground(height_over_ground_m: Option<f32>, near_ground_m: f32) -> bool {
    height_over_ground_m.is_some_and(|height| height.is_finite() && height <= near_ground_m)
}

/// The case `state` falls in.
pub fn classify(state: &CharacterState) -> Case {
    if !state.in_headset {
        Case::NotInHeadset
    } else if !state.in_gameplay {
        Case::NotInGameplay
    } else if state.sequence {
        Case::Sequence
    } else if state.dead {
        Case::Dead
    } else if state.ragdoll {
        Case::Ragdoll
    } else if state.getting_up {
        Case::GettingUp
    } else if state.vehicle && state.stunt_hanging && !state.traversal {
        Case::StuntHanging
    } else if state.vehicle && state.stunt_standing && !state.traversal {
        Case::StuntStanding
    } else if state.vehicle && state.seated {
        Case::Seated
    } else if state.vehicle {
        Case::Vehicle
    } else if state.grapple_attach {
        Case::GrappleAttach
    } else if state.ground_reel && !state.clip_owns_body() {
        Case::GroundReel
    } else if state.traversal {
        Case::Traversal
    } else if state.ledge_climb {
        Case::LedgeClimb
    } else if state.swimming {
        Case::Swimming
    } else if state.wingsuit {
        Case::Wingsuit
    } else if state.parachute {
        Case::Parachute
    } else if state.flight {
        Case::Flight
    } else if state.hit_reaction {
        Case::HitReaction
    } else if state.hand_climb {
        Case::HandClimb
    } else if state.jump {
        Case::Jump
    } else if state.authored_motion {
        Case::AuthoredMotion
    } else if !state.movement_task {
        Case::NoMovementTask
    } else {
        Case::OnFoot
    }
}

impl CharacterState {
    /// Whether a clip or the physics owns the whole body in a way the grapple line's lock and the
    /// relaxed legs must not override: a ledge climb, a swim, the wingsuit, the parachute, a hit
    /// reaction, a climb by the hands, or an authored motion. The classifier ranks these below the
    /// grapple's cases, so one of them can be set while a traversal or a wall attach is the case.
    fn clip_owns_body(&self) -> bool {
        self.ledge_climb
            || self.swimming
            || self.wingsuit
            || self.parachute
            || self.hit_reaction
            || self.hand_climb
            || self.authored_motion
    }
}

/// The case `state` falls in while the grapple line's lock holds the line, if `locked`: a
/// traversal, a wall attach, a fall past the grace, or on foot without the movement task read as
/// the lock, unless a clip owns the body. The procedural body and the steady view both read it.
pub(crate) fn classify_locked(state: &CharacterState, locked: bool) -> Case {
    let case = classify(state);
    if locked
        && !state.clip_owns_body()
        && matches!(
            case,
            Case::Traversal | Case::GrappleAttach | Case::Flight | Case::NoMovementTask
        )
    {
        Case::GrappleLock
    } else {
        case
    }
}

/// Whether the legs relax from the animation toward the grapple line's pose in `case`: the cases
/// the line hangs the body in, unless a clip owns the body.
pub(super) fn relaxes_legs(case: Case, state: &CharacterState) -> bool {
    matches!(
        case,
        Case::GrappleLock
            | Case::Traversal
            | Case::GrappleAttach
            | Case::Flight
            | Case::NoMovementTask
    ) && !state.clip_owns_body()
}

/// The torso's weight, eased toward its case's.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct TorsoBlend {
    spring: Spring,
    /// What is left of the torso's hold through a flight, seconds.
    hold_s: f32,
    /// The weight the blend last eased toward.
    target: f32,
}

impl TorsoBlend {
    pub const fn new() -> Self {
        Self {
            spring: Spring::new(),
            hold_s: 0.0,
            target: 0.0,
        }
    }

    /// Ease toward `case`'s weight over `dt` seconds, or toward the procedural pose while a flight
    /// holds the torso.
    pub fn step(&mut self, case: Case, dt: f32, config: &ProceduralTuning) -> f32 {
        let target = self.hold(case, dt, config.blend.flight_hold_s);
        self.target = target;
        if case.snaps() {
            self.spring = Spring {
                value: target,
                velocity: 0.0,
            };
        } else {
            let time = if target < self.spring.value {
                config.blend.out_s
            } else {
                config.blend.in_s
            };
            self.spring.step(target, dt, time);
        }
        self.weight()
    }

    pub fn weight(&self) -> f32 {
        self.spring.value
    }

    /// The weight the blend last eased toward: its case's, or one while a flight holds the torso.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// The weight `case` asks for, through the hold: a jump or the parachute renews it, and the
    /// cases a flight passes through spend it on the procedural pose until it runs out. Any other
    /// case ends it. A renewed hold lasts `flight_hold_s`.
    fn hold(&mut self, case: Case, dt: f32, flight_hold_s: f32) -> f32 {
        if case.renews_flight_hold() {
            self.hold_s = flight_hold_s;
        } else if case.within_flight_hold() && self.hold_s > 0.0 {
            self.hold_s = (self.hold_s - dt).max(0.0);
            return 1.0;
        } else {
            self.hold_s = 0.0;
        }
        case.target()
    }

    /// Drop the torso to the animation at once.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

/// One weight in `0..=1` eased toward its target as the torso's is: over `in_s` toward one and the
/// quicker `out_s` back.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct WeightFollower {
    spring: Spring,
}

impl WeightFollower {
    pub const fn new() -> Self {
        Self {
            spring: Spring::new(),
        }
    }

    /// Ease toward `target` over `dt` seconds.
    pub fn step(&mut self, target: f32, dt: f32, in_s: f32, out_s: f32) -> f32 {
        let target = if target.is_finite() {
            target.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let time = if target < self.spring.value {
            out_s
        } else {
            in_s
        };
        self.spring.step(target, dt, time);
        self.spring.value
    }
}

/// A critically damped spring on a weight in `0..=1`.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    const fn new() -> Self {
        Self {
            value: 0.0,
            velocity: 0.0,
        }
    }

    /// Move toward `target` with the smoothing time `time` (about the time to cover most of the
    /// way). A weight within [`SETTLE`] of its target lands on it, so a torso fully handed over is
    /// exactly zero or one.
    fn step(&mut self, target: f32, dt: f32, time: f32) {
        (self.value, self.velocity) =
            critically_damped(self.value, self.velocity, target, time, dt);
        if (self.value - target).abs() < SETTLE {
            self.value = target;
            self.velocity = 0.0;
        }
        self.value = self.value.clamp(0.0, 1.0);
    }
}

/// How close a weight comes to its target before it lands on it.
const SETTLE: f32 = 1e-3;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::body::procedural::tuning::PROCEDURAL;

    fn on_foot() -> CharacterState {
        CharacterState {
            in_headset: true,
            in_gameplay: true,
            movement_task: true,
            ..CharacterState::default()
        }
    }

    #[test]
    fn a_ground_reel_takes_the_torso_and_holds_the_view_on_the_root() {
        let reeling = CharacterState {
            traversal: true,
            ground_reel: true,
            flight: true,
            ..on_foot()
        };
        assert_eq!(classify(&reeling), Case::GroundReel);
        assert_eq!(Case::GroundReel.target(), 1.0);
        assert!(Case::GroundReel.view_holds_root());
        assert!(!Case::GroundReel.view_follows_head());
        assert!(!Case::GroundReel.game_poses_body());
        assert!(!relaxes_legs(Case::GroundReel, &reeling));
        // A reel up in the air stays the traversal's.
        assert_eq!(
            classify(&CharacterState {
                ground_reel: false,
                ..reeling
            }),
            Case::Traversal
        );
        // A clip that owns the body still wins, as it does over a traversal.
        assert_eq!(
            classify(&CharacterState {
                swimming: true,
                ..reeling
            }),
            Case::Traversal
        );
        // The line's lock does not replace the ground reel's hold on the root.
        assert_eq!(classify_locked(&reeling, true), Case::GroundReel);
    }

    #[test]
    fn a_ground_reel_is_a_reel_near_the_ground() {
        assert!(reeling_near_ground(Some(0.0), 1.5));
        assert!(reeling_near_ground(Some(1.5), 1.5));
        assert!(!reeling_near_ground(Some(1.6), 1.5));
        assert!(!reeling_near_ground(Some(f32::NAN), 1.5));
        assert!(!reeling_near_ground(None, 1.5));
    }

    #[test]
    fn the_lock_relaxes_only_safe_airborne_grapple_cases() {
        let locked = CharacterState {
            traversal: true,
            ..on_foot()
        };
        assert_eq!(classify_locked(&locked, true), Case::GrappleLock);
        assert_eq!(classify_locked(&locked, false), Case::Traversal);
        for excluded in [
            CharacterState {
                in_headset: false,
                ..locked
            },
            CharacterState {
                in_gameplay: false,
                ..locked
            },
            CharacterState {
                sequence: true,
                ..locked
            },
            CharacterState {
                dead: true,
                ..locked
            },
            CharacterState {
                ragdoll: true,
                ..locked
            },
            CharacterState {
                getting_up: true,
                ..locked
            },
            CharacterState {
                vehicle: true,
                ..locked
            },
            CharacterState {
                ledge_climb: true,
                ..locked
            },
            CharacterState {
                swimming: true,
                ..locked
            },
            CharacterState {
                wingsuit: true,
                ..locked
            },
            CharacterState {
                parachute: true,
                ..locked
            },
            CharacterState {
                hit_reaction: true,
                ..locked
            },
            CharacterState {
                hand_climb: true,
                ..locked
            },
            CharacterState {
                authored_motion: true,
                ..locked
            },
            on_foot(),
        ] {
            assert_ne!(classify_locked(&excluded, true), Case::GrappleLock);
        }
    }

    #[test]
    fn the_table_picks_the_first_matching_case() {
        assert_eq!(classify(&on_foot()), Case::OnFoot);
        assert_eq!(
            classify(&CharacterState {
                jump: true,
                movement_task: false,
                ..on_foot()
            }),
            Case::Jump
        );
        assert_eq!(
            classify(&CharacterState {
                ragdoll: true,
                vehicle: true,
                ..on_foot()
            }),
            Case::Ragdoll
        );
        assert_eq!(
            classify(&CharacterState {
                dead: true,
                ragdoll: true,
                ..on_foot()
            }),
            Case::Dead
        );
        assert_eq!(
            classify(&CharacterState {
                in_headset: false,
                ..on_foot()
            }),
            Case::NotInHeadset
        );
        assert_eq!(
            classify(&CharacterState {
                movement_task: false,
                ..on_foot()
            }),
            Case::NoMovementTask
        );
        assert_eq!(
            classify(&CharacterState {
                authored_motion: true,
                ..on_foot()
            }),
            Case::AuthoredMotion
        );
        // Leaving the ground wins over the movement task that ran on the same tick.
        assert_eq!(
            classify(&CharacterState {
                jump: true,
                ..on_foot()
            }),
            Case::Jump
        );
        // The climb carries the body itself, and wins over the jump its start looks like.
        assert_eq!(
            classify(&CharacterState {
                ledge_climb: true,
                jump: true,
                ..on_foot()
            }),
            Case::LedgeClimb
        );
        assert_eq!(
            classify(&CharacterState {
                sequence: true,
                dead: true,
                ..on_foot()
            }),
            Case::Sequence
        );
        // A reaction wins over the jump a knock-back looks like, and loses to a ragdoll.
        assert_eq!(
            classify(&CharacterState {
                hit_reaction: true,
                jump: true,
                ..on_foot()
            }),
            Case::HitReaction
        );
        assert_eq!(
            classify(&CharacterState {
                hit_reaction: true,
                ragdoll: true,
                ..on_foot()
            }),
            Case::Ragdoll
        );
        // Hanging from the hands is on foot to the game; a reaction or a vehicle still wins.
        assert_eq!(
            classify(&CharacterState {
                hand_climb: true,
                ..on_foot()
            }),
            Case::HandClimb
        );
        assert_eq!(
            classify(&CharacterState {
                hand_climb: true,
                hit_reaction: true,
                ..on_foot()
            }),
            Case::HitReaction
        );
        assert_eq!(Case::HandClimb.target(), 1.0);
    }

    #[test]
    fn the_line_lock_and_the_canopy_hold_the_view_on_the_root_not_on_the_head() {
        for case in [Case::GrappleLock, Case::Parachute] {
            assert!(case.view_holds_root(), "{case:?}");
            assert!(!case.view_follows_head(), "{case:?}");
            // The neck cranes up to the held view rather than the clip's head hanging under it.
            assert_eq!(case.target(), 1.0, "{case:?}");
        }
        // The view reads the lock through the same table the procedural body does: a reel that
        // the lock holds is the lock's case, which holds the root.
        let reeling = CharacterState {
            traversal: true,
            ..on_foot()
        };
        assert!(classify_locked(&reeling, true).view_holds_root());
        assert!(!classify_locked(&reeling, false).view_holds_root());
        // The rest of the line's cases and the suit still hang the view from the animated head.
        for case in [
            Case::Traversal,
            Case::GrappleAttach,
            Case::Wingsuit,
            Case::LedgeClimb,
            Case::Swimming,
            Case::Vehicle,
        ] {
            assert!(!case.view_holds_root(), "{case:?}");
        }
    }

    #[test]
    fn the_grapple_wall_attach_is_a_hang_with_the_torso() {
        let attached = CharacterState {
            grapple_attach: true,
            traversal: true,
            flight: true,
            ..on_foot()
        };
        assert_eq!(classify(&attached), Case::GrappleAttach);
        assert_eq!(Case::GrappleAttach.target(), 1.0);
        assert!(Case::GrappleAttach.game_poses_body());
        assert!(!Case::OnFoot.game_poses_body());
        assert!(!Case::Seated.game_poses_body());
    }

    #[test]
    fn seated_riding_takes_the_torso() {
        let seated = CharacterState {
            vehicle: true,
            seated: true,
            ..on_foot()
        };
        assert_eq!(classify(&seated), Case::Seated);
        // Entering, leaving, or a stunt traversal is the vehicle's animation.
        assert_eq!(
            classify(&CharacterState {
                seated: false,
                ..seated
            }),
            Case::Vehicle
        );
        // A stale seat outside a vehicle is nothing.
        assert_eq!(
            classify(&CharacterState {
                vehicle: false,
                ..seated
            }),
            Case::OnFoot
        );
        assert_eq!(
            classify(&CharacterState {
                ragdoll: true,
                ..seated
            }),
            Case::Ragdoll
        );
        assert_eq!(Case::Seated.target(), 1.0);
        let roof = CharacterState {
            seated: false,
            stunt_standing: true,
            ..seated
        };
        assert_eq!(classify(&roof), Case::StuntStanding);
        assert_eq!(Case::StuntStanding.target(), 1.0);
        // A ragdoll thrown off the roof is the ragdoll.
        assert_eq!(
            classify(&CharacterState {
                ragdoll: true,
                ..roof
            }),
            Case::Ragdoll
        );
    }

    #[test]
    fn a_standing_stunt_takes_the_on_foot_body_and_the_on_foot_anchor() {
        let roof = CharacterState {
            vehicle: true,
            stunt_standing: true,
            ..on_foot()
        };
        // Its animation is the on-foot one, so its torso is procedural on the clip's hips.
        assert_eq!(classify(&roof), Case::StuntStanding);
        assert_eq!(Case::StuntStanding.target(), 1.0);
        // Its clips step as the on-foot ones do, so the view stands over the root the vehicle
        // carries rather than bobbing with the animated head, and a landing may still escape.
        assert!(Case::StuntStanding.view_holds_root());
        assert!(Case::StuntStanding.view_may_escape());
        assert!(!Case::StuntStanding.view_follows_head());
        assert!(!relaxes_legs(Case::StuntStanding, &roof));
        // A traversal through the area is still the vehicle's animation.
        assert_eq!(
            classify(&CharacterState {
                traversal: true,
                ..roof
            }),
            Case::Vehicle
        );
        // A ragdoll thrown off the roof is the ragdoll, not a stunt.
        assert_eq!(
            classify(&CharacterState {
                ragdoll: true,
                ..roof
            }),
            Case::Ragdoll
        );
        // The helicopter hang keeps its own case and the animation's hips.
        let rail = CharacterState {
            stunt_standing: false,
            stunt_hanging: true,
            ..roof
        };
        assert_eq!(classify(&rail), Case::StuntHanging);
        assert_eq!(Case::StuntHanging.target(), 1.0);
        assert!(!Case::StuntHanging.view_holds_root());
        let transition = CharacterState {
            vehicle: true,
            ..on_foot()
        };
        assert_eq!(classify(&transition), Case::Vehicle);
        assert_eq!(Case::Vehicle.target(), 0.0);
    }

    #[test]
    fn a_clip_that_owns_the_body_keeps_the_legs_and_the_line_lock_off() {
        let traversal = CharacterState {
            traversal: true,
            ..on_foot()
        };
        assert!(relaxes_legs(Case::Traversal, &traversal));
        assert_eq!(classify_locked(&traversal, true), Case::GrappleLock);
        let swimming = CharacterState {
            swimming: true,
            ..traversal
        };
        assert_eq!(classify(&swimming), Case::Traversal);
        assert!(!relaxes_legs(Case::Traversal, &swimming));
        assert_eq!(classify_locked(&swimming, true), Case::Traversal);
    }

    #[test]
    fn the_flying_states_are_told_apart() {
        let flying = |wingsuit, parachute, flight| CharacterState {
            wingsuit,
            parachute,
            flight,
            ..on_foot()
        };
        assert_eq!(classify(&flying(true, false, true)), Case::Wingsuit);
        assert_eq!(classify(&flying(false, true, true)), Case::Parachute);
        assert_eq!(classify(&flying(false, false, true)), Case::Flight);
        // The wingsuit's arms are not the torso: the body stays the flight pose.
        assert_eq!(Case::Wingsuit.target(), 0.0);
        // Under the parachute the torso is on the harness's hips.
        assert_eq!(Case::Parachute.target(), 1.0);
        // Swimming, the torso is on the swim's hips.
        assert_eq!(Case::Swimming.target(), 1.0);
        assert_eq!(
            classify(&CharacterState {
                swimming: true,
                ..flying(true, false, false)
            }),
            Case::Swimming
        );
    }

    #[test]
    fn a_weight_follower_eases_in_and_out_at_its_own_pace() {
        let mut follower = WeightFollower::new();
        let mut last = 0.0;
        for _ in 0..180 {
            let w = follower.step(1.0, 1.0 / 60.0, 0.35, 0.2);
            assert!(w >= last && w <= 1.0);
            last = w;
        }
        assert_eq!(last, 1.0);
        let out = (0..60)
            .position(|_| follower.step(0.0, 1.0 / 60.0, 0.35, 0.2) < 0.1)
            .unwrap();
        assert!(out < 30, "{out}");
        assert_eq!(follower.step(f32::NAN, 1.0, 0.35, 0.2), 0.0);
    }

    #[test]
    fn the_torso_eases_in_smoothly_and_reaches_its_target() {
        let config = PROCEDURAL.get();
        let mut blend = TorsoBlend::new();
        let mut last = 0.0;
        for _ in 0..90 {
            let w = blend.step(Case::OnFoot, 1.0 / 30.0, config);
            assert!(w >= last && w <= 1.0);
            last = w;
        }
        assert_eq!(blend.weight(), 1.0);
        assert_eq!(blend.step(Case::Jump, 1.0 / 30.0, config), 1.0);
    }

    #[test]
    fn leaving_is_quicker_than_arriving() {
        let config = PROCEDURAL.get();
        let ticks_to = |from: Case, to: Case, done: fn(f32) -> bool| {
            let mut blend = TorsoBlend::new();
            for _ in 0..300 {
                blend.step(from, 1.0 / 60.0, config);
            }
            (0..300)
                .position(|_| done(blend.step(to, 1.0 / 60.0, config)))
                .unwrap()
        };
        let arrive = ticks_to(Case::Vehicle, Case::OnFoot, |w| w > 0.9);
        let leave = ticks_to(Case::OnFoot, Case::Vehicle, |w| w < 0.1);
        assert!(leave < arrive, "{leave} >= {arrive}");
    }

    fn flight_hold_s() -> f32 {
        PROCEDURAL.get().blend.flight_hold_s
    }

    /// The weights over `seconds` of `case` at 60 Hz.
    fn ease(blend: &mut TorsoBlend, case: Case, seconds: f32) -> Vec<f32> {
        let config = PROCEDURAL.get();
        (0..(seconds * 60.0) as usize)
            .map(|_| blend.step(case, 1.0 / 60.0, config))
            .collect()
    }

    #[test]
    fn a_fall_keeps_the_torso_however_it_began() {
        let mut blend = TorsoBlend::new();
        ease(&mut blend, Case::OnFoot, 2.0);
        ease(&mut blend, Case::Jump, 1.0);
        let held = ease(&mut blend, Case::Flight, flight_hold_s() + 3.0);
        assert!(held.iter().all(|&w| w == 1.0), "{held:?}");
        assert_eq!(blend.target(), 1.0);
        assert_eq!(ease(&mut blend, Case::OnFoot, 0.5).last(), Some(&1.0));

        // A fall out of a reel, a ledge, or a vehicle starts from the clip's torso and eases in,
        // so it is the procedural torso that lands.
        let mut blend = TorsoBlend::new();
        ease(&mut blend, Case::Traversal, 2.0);
        let fall = ease(&mut blend, Case::Flight, 2.0);
        assert!(fall.windows(2).all(|pair| pair[0] <= pair[1]), "{fall:?}");
        assert_eq!(fall.last(), Some(&1.0));
        assert_eq!(ease(&mut blend, Case::OnFoot, 0.5).last(), Some(&1.0));
    }

    #[test]
    fn a_reel_after_a_long_fall_hands_the_torso_over_once_the_hold_has_run_out() {
        let mut blend = TorsoBlend::new();
        ease(&mut blend, Case::Jump, 1.0);
        ease(&mut blend, Case::Flight, flight_hold_s() + 1.0);
        let reel = ease(&mut blend, Case::Traversal, 2.0);
        assert_eq!(reel.last(), Some(&0.0));
        assert_eq!(blend.target(), 0.0);
    }

    #[test]
    fn toggling_the_canopy_around_a_reel_keeps_the_torso() {
        let mut blend = TorsoBlend::new();
        ease(&mut blend, Case::Parachute, 2.0);
        for _ in 0..4 {
            for (case, seconds) in [
                (Case::Traversal, 0.8),
                (Case::Parachute, 0.9),
                (Case::Flight, 0.5),
                (Case::Traversal, 0.4),
                (Case::Flight, 0.3),
                (Case::Parachute, 0.9),
            ] {
                let weights = ease(&mut blend, case, seconds);
                assert!(weights.iter().all(|&w| w == 1.0), "{case:?}: {weights:?}");
            }
        }
    }

    #[test]
    fn the_lock_keeps_the_torso_through_the_release_into_the_fall() {
        let mut blend = TorsoBlend::new();
        ease(&mut blend, Case::Traversal, 1.0);
        let lock = ease(&mut blend, Case::GrappleLock, 2.0);
        assert!(lock.windows(2).all(|pair| pair[0] <= pair[1]), "{lock:?}");
        assert_eq!(lock.last(), Some(&1.0));
        // The release passes through the reel's traversal for a few ticks before the fall.
        for (case, seconds) in [(Case::Traversal, 0.1), (Case::Flight, 1.0)] {
            let weights = ease(&mut blend, case, seconds);
            assert!(weights.iter().all(|&w| w == 1.0), "{case:?}: {weights:?}");
        }
    }

    #[test]
    fn a_reel_from_the_ground_hands_over_at_once() {
        let mut blend = TorsoBlend::new();
        ease(&mut blend, Case::OnFoot, 2.0);
        ease(&mut blend, Case::Jump, 0.2);
        ease(&mut blend, Case::OnFoot, 0.5);
        ease(&mut blend, Case::NoMovementTask, 0.05);
        let reel = ease(&mut blend, Case::Traversal, 0.5);
        assert!(reel.last().is_some_and(|&w| w < 0.1), "{reel:?}");
    }

    #[test]
    fn a_ragdoll_snaps_to_the_animation() {
        let config = PROCEDURAL.get();
        let mut blend = TorsoBlend::new();
        for _ in 0..60 {
            blend.step(Case::OnFoot, 1.0 / 30.0, config);
        }
        assert_eq!(blend.step(Case::Ragdoll, 1.0 / 30.0, config), 0.0);
    }
}
