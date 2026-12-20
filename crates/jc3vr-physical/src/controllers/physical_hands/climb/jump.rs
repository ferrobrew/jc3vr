//! What a jump pressed while the hands climb does, pure. The climb holds the game's jump back, so
//! the press starts the mantle over a gripped ledge's top, pushes the body off the wall the hands
//! hold, or does nothing.
//!
//! A ledge's top in hand decides: the press asks to go up and over it, so it starts the mantle
//! from as low as the hands' pull over the top does, and from lower it does nothing rather than
//! throw the body off the ledge it was asked to climb. With no ledge's top in hand, only a wall's
//! face, the press is a deliberate escape from a climb that leads nowhere: the hands let go, and
//! the body springs straight out from the wall and up, into the game's own fall.

use glam::Vec3;

use crate::controllers::physical_hands::climb::solve::{Mantle, MantleTuning};

/// What the climb knows when a jump is pressed under it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct JumpCheck {
    /// Whether the mantle already carries the body over a ledge.
    pub(crate) mantling: bool,
    /// The highest gripped ledge's top, where it is now, while a hand grips one.
    pub(crate) top: Option<Vec3>,
    /// The feet, game space.
    pub(crate) feet: Vec3,
    /// The normal of each surface a hand grips that is no ledge's top, toward the hand, as the
    /// surface faces now: the walls a push off them pushes away from.
    pub(crate) walls: [Option<Vec3>; 2],
}

/// How a jump with only a wall in hand pushes the body off it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PushOffTuning {
    /// Whether it does; otherwise the press does nothing.
    pub(crate) enabled: bool,
    /// The push's level speed straight out from the wall, metres per second.
    pub(crate) out_mps: f32,
    /// The push's upward speed, metres per second.
    pub(crate) up_mps: f32,
    /// The least level share of a gripped surface's normal for it to count as a wall's face,
    /// `0..=1`.
    pub(crate) min_face_level: f32,
}

/// What a jump pressed under the climb does.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum ClimbJump {
    /// Start the mantle over the gripped ledge's top.
    Mantle(Mantle),
    /// Let go of the wall, the body leaving at this velocity relative to what the hands gripped.
    PushOff(Vec3),
}

/// Why a jump pressed under the climb did nothing.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum JumpRefusal {
    /// The mantle already carries the body over.
    Mantling,
    /// The feet are further below the gripped top than the arms carry a body over it from.
    TooLow,
    /// The feet are right under the gripped top, with no way over it.
    NoWayOver,
    /// No hand grips a ledge's top, and pushing off a wall is switched off.
    NoLedge,
    /// No hand grips a ledge's top or a wall's face: only a top gripped while standing beside it,
    /// which is no ledge
    /// ([`is_ledge`](crate::controllers::physical_hands::climb::solve::is_ledge)), or an
    /// underside.
    NoWall,
    /// The gripped walls face opposite ways, so no way leads off them.
    NoWayOff,
    /// The climb ended before its next step took the jump.
    Ended,
}

impl JumpRefusal {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            JumpRefusal::Mantling => "the mantle already carries the body over",
            JumpRefusal::TooLow => "the feet are too far below the gripped top",
            JumpRefusal::NoWayOver => "the feet are right under the gripped top",
            JumpRefusal::NoLedge => "no hand grips a ledge's top, and pushing off a wall is off",
            JumpRefusal::NoWall => "no hand grips a ledge's top or a wall's face",
            JumpRefusal::NoWayOff => "the gripped walls face opposite ways",
            JumpRefusal::Ended => "the climb ended before the jump reached it",
        }
    }
}

/// What a jump pressed while the hands climb does.
///
/// With a ledge's top in hand the jump mantles from as low as the hands' pull over the top does
/// (`pull_start_m`, the chest at the edge), but needs neither the pull nor the climb's rise, and
/// the feet may still stand where the climb started: the press is the player's deliberate ask, and
/// a floor or a low table gripped while standing is never a ledge. From lower it does nothing.
///
/// With only walls in hand it pushes off them ([`push_off`]), unless `push.enabled` is off. It
/// never starts the game's jump under the climb.
pub(crate) fn climb_jump(
    check: &JumpCheck,
    mantle: &MantleTuning,
    push: &PushOffTuning,
) -> Result<ClimbJump, JumpRefusal> {
    if check.mantling {
        return Err(JumpRefusal::Mantling);
    }
    if let Some(top) = check.top.filter(|top| top.is_finite()) {
        if check.feet.y < top.y - mantle.pull_start_m {
            return Err(JumpRefusal::TooLow);
        }
        return check
            .feet
            .is_finite()
            .then(|| Mantle::start(top, check.feet))
            .flatten()
            .map(ClimbJump::Mantle)
            .ok_or(JumpRefusal::NoWayOver);
    }
    if !push.enabled {
        return Err(JumpRefusal::NoLedge);
    }
    push_off(check.walls.into_iter().flatten(), push).map(ClimbJump::PushOff)
}

/// The velocity a push off the walls whose normals (toward the hands) are `walls` gives the body,
/// relative to them: level and straight out along the mean of the walls' level directions at
/// `out_mps`, and up at `up_mps`. Neither the stick nor the head bends it, so the same press off
/// the same wall always leaves the same way; the stick steers what follows through the game.
///
/// A normal that is not finite, or whose level share is below `min_face_level` (a top or an
/// underside rather than a face), is no wall to push off.
pub(crate) fn push_off(
    walls: impl IntoIterator<Item = Vec3>,
    tuning: &PushOffTuning,
) -> Result<Vec3, JumpRefusal> {
    let (sum, count) = walls
        .into_iter()
        .filter_map(|normal| {
            let normal = normal.try_normalize()?;
            let level = Vec3::new(normal.x, 0.0, normal.z);
            (level.length() >= tuning.min_face_level)
                .then_some(level)?
                .try_normalize()
        })
        .fold((Vec3::ZERO, 0u32), |(sum, count), out| {
            (sum + out, count + 1)
        });
    if count == 0 {
        return Err(JumpRefusal::NoWall);
    }
    let out = sum / count as f32;
    if out.length() < MIN_WAY_OFF {
        return Err(JumpRefusal::NoWayOff);
    }
    Ok(out.normalize() * tuning.out_mps.max(0.0) + Vec3::Y * tuning.up_mps.max(0.0))
}

/// The shortest mean of the walls' level directions that still points a way off them: shorter,
/// and the walls face opposite ways. A numerical tolerance, not a feel.
const MIN_WAY_OFF: f32 = 1e-3;

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;

    const STEP: f32 = 1.0 / 30.0;

    fn mantle_tuning() -> MantleTuning {
        MantleTuning {
            start_m: 0.9,
            clearance_m: 0.08,
            forward_m: 0.4,
            speed_mps: 2.0,
            min_speed_mps: 0.3,
            min_climb_m: 0.25,
            land_past_m: 0.3,
            land_speed_mps: 1.0,
            arrived_m: 0.05,
            over_below_clearance_share: 0.5,
            landed_below_m: 0.15,
            pull_start_m: 1.35,
            pull_m: 0.12,
            step_s: STEP,
        }
    }

    fn push_tuning() -> PushOffTuning {
        PushOffTuning {
            enabled: true,
            out_mps: 4.0,
            up_mps: 3.0,
            min_face_level: 0.5,
        }
    }

    fn jump(
        top: Option<Vec3>,
        feet: Vec3,
        walls: [Option<Vec3>; 2],
    ) -> Result<ClimbJump, JumpRefusal> {
        climb_jump(
            &JumpCheck {
                mantling: false,
                top,
                feet,
                walls,
            },
            &mantle_tuning(),
            &push_tuning(),
        )
    }

    #[test]
    fn a_jump_with_a_ledges_top_in_hand_mantles_over_it() {
        let top = Vec3::new(0.0, 10.0, -1.0);
        // The 18 December roof: feet 0.955 m below the top, the body still, the arms not drawn in.
        let feet = Vec3::new(0.0, 10.0 - 0.955, 0.0);
        assert_eq!(
            jump(Some(top), feet, [None; 2]),
            Ok(ClimbJump::Mantle(Mantle::start(top, feet).unwrap()))
        );
        // From as low as the pull over the top starts it.
        assert!(matches!(
            jump(Some(top), Vec3::new(0.0, 8.66, 0.0), [None; 2]),
            Ok(ClimbJump::Mantle(_))
        ));
        // Feet already above the top still go over it.
        assert!(matches!(
            jump(Some(top), Vec3::new(0.0, 10.2, 0.0), [None; 2]),
            Ok(ClimbJump::Mantle(_))
        ));
    }

    #[test]
    fn a_ledges_top_in_hand_never_pushes_off_even_with_a_wall_in_the_other() {
        let top = Vec3::new(0.0, 10.0, -1.0);
        let wall = [None, Some(Vec3::Z)];
        // A dead hang from the ledge, too low to mantle: the press asked to go up, so it does
        // nothing rather than throw the body off the ledge.
        assert_eq!(
            jump(Some(top), Vec3::new(0.0, 8.6, 0.0), wall),
            Err(JumpRefusal::TooLow)
        );
        // Right under the top.
        assert_eq!(
            jump(
                Some(Vec3::new(0.0, 10.0, 0.0)),
                Vec3::new(0.0, 9.0, 0.0),
                wall
            ),
            Err(JumpRefusal::NoWayOver)
        );
        // Within reach, the ledge still wins over the wall.
        assert!(matches!(
            jump(Some(top), Vec3::new(0.0, 9.0, 0.0), wall),
            Ok(ClimbJump::Mantle(_))
        ));
    }

    #[test]
    fn a_jump_with_only_a_wall_in_hand_pushes_off_it_and_up() {
        let feet = Vec3::new(0.0, 9.0, 0.0);
        // A wall facing +Z, gripped by one hand.
        let Ok(ClimbJump::PushOff(velocity)) = jump(None, feet, [Some(Vec3::Z), None]) else {
            panic!("the jump must push off the wall");
        };
        assert!(
            velocity.abs_diff_eq(Vec3::new(0.0, 3.0, 4.0), 1e-5),
            "{velocity}"
        );
        assert!((velocity.length() - 5.0).abs() < 1e-5);
        // A face that leans back pushes straight out, level, at the same speeds.
        let leaning = Vec3::new(0.0, 0.6, 0.8);
        let Ok(ClimbJump::PushOff(velocity)) = jump(None, feet, [None, Some(leaning)]) else {
            panic!("the jump must push off the leaning face");
        };
        assert!(
            velocity.abs_diff_eq(Vec3::new(0.0, 3.0, 4.0), 1e-5),
            "{velocity}"
        );
        // A ledge's top that is not finite is no ledge, and the wall decides.
        assert!(matches!(
            jump(Some(Vec3::NAN), feet, [Some(Vec3::Z), None]),
            Ok(ClimbJump::PushOff(_))
        ));
    }

    #[test]
    fn two_walls_push_off_along_their_mean() {
        // An inside corner: walls facing +X and +Z push out along the diagonal between them.
        let velocity = push_off([Vec3::X, Vec3::Z], &push_tuning()).unwrap();
        let level = Vec2::new(velocity.x, velocity.z);
        assert!(
            level.abs_diff_eq(Vec2::splat(4.0 / 2f32.sqrt()), 1e-5),
            "{level}"
        );
        assert!((level.length() - 4.0).abs() < 1e-5);
        assert!((velocity.y - 3.0).abs() < 1e-6);
        // A normal that is not unit counts by its direction alone.
        let scaled = push_off([Vec3::Z * 3.0], &push_tuning()).unwrap();
        assert!(scaled.abs_diff_eq(Vec3::new(0.0, 3.0, 4.0), 1e-5));
        // Walls facing each other, as in a chimney, give no way off.
        assert_eq!(
            push_off([Vec3::X, Vec3::NEG_X], &push_tuning()),
            Err(JumpRefusal::NoWayOff)
        );
    }

    #[test]
    fn a_jump_without_a_ledge_or_a_wall_does_nothing() {
        let feet = Vec3::new(0.0, 9.0, 0.0);
        // Nothing gripped that faces sideways: a top gripped while standing, an underside, and a
        // normal that is not finite.
        for walls in [
            [None, None],
            [Some(Vec3::Y), None],
            [Some(Vec3::new(0.0, -0.95, 0.31)), None],
            [Some(Vec3::NAN), Some(Vec3::ZERO)],
        ] {
            assert_eq!(
                jump(None, feet, walls),
                Err(JumpRefusal::NoWall),
                "{walls:?}"
            );
        }
        // Already going over.
        assert_eq!(
            climb_jump(
                &JumpCheck {
                    mantling: true,
                    top: Some(Vec3::new(0.0, 10.0, -1.0)),
                    feet,
                    walls: [Some(Vec3::Z), None],
                },
                &mantle_tuning(),
                &push_tuning(),
            ),
            Err(JumpRefusal::Mantling)
        );
        // Pushing off switched off: a wall in hand does nothing, and a ledge still mantles.
        let off = PushOffTuning {
            enabled: false,
            ..push_tuning()
        };
        let check = |top| JumpCheck {
            mantling: false,
            top,
            feet,
            walls: [Some(Vec3::Z), None],
        };
        assert_eq!(
            climb_jump(&check(None), &mantle_tuning(), &off),
            Err(JumpRefusal::NoLedge)
        );
        assert!(matches!(
            climb_jump(
                &check(Some(Vec3::new(0.0, 10.0, -1.0))),
                &mantle_tuning(),
                &off
            ),
            Ok(ClimbJump::Mantle(_))
        ));
    }
}
