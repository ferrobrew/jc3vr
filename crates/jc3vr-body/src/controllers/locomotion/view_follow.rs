//! Where the held view's head comes from: over the root, or following Rico's animated head.
//!
//! The held view hangs from the neutral head over the root while the player is on their own feet,
//! so no clip's bob, crouch, or landing moves it. A ragdoll, its get-up, and a death carry Rico's
//! body far from the root for seconds and end with it somewhere else, and a view held over the
//! root then floats above and behind the body. In those the held view follows the animated head
//! instead, through a critically damped follower of the head's offset from the root with a speed
//! cap, so the head's flail and fall about the body are an ease rather than a drop while the
//! body's own motion (a ragdoll thrown off a car, a long fall) carries the view uncapped. The
//! view's frame stays upright either way; only its position follows.
//!
//! A landing or an authored one-off that carries the head well away from the root for longer than
//! a dip (a fast fall's landing that pitches Rico forward, a crash that turns into a roll) escapes
//! to the follower too ([`Escape`]), and comes back once the head is over the root again. A short
//! landing crouch never reaches the escape, which is what keeps a jump off a roof from moving the
//! view.
//!
//! Switching between the two sources never jumps the view: the follower starts where the view is,
//! and on the way back to the root the difference winds down to nothing ([`HeadFollower`]).
//!
//! A ragdoll's root is not always the body's: the game re-places it under the tumbling body from
//! time to time, and at the get-up's pose match, a metre in one tick while the head moves half as
//! far. Following, a tick whose head moves that far against the root is taken as the root re-placed
//! rather than the body moving: the view carries on at the root's last velocity and eases onto the
//! head from there, rather than jumping with the root.
//!
//! How tightly the head is followed is the caller's ([`FollowGain`]): eased, or tight while Rico is
//! thrown about, so the throw and the tumble are felt and the eyes stay at his head.

use body_rig::math::smooth::damp;
use glam::Vec3;

use crate::controllers::locomotion::tuning::LOCOMOTION;

/// Which head the held view hangs from.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum HeldSource {
    /// The neutral head over the root.
    Root,
    /// Rico's animated head, followed.
    Head,
}

/// Which head the headset's camera hangs from, as the diagnostics name it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum CameraHead {
    /// Rico's animated head: the view is not held, as in a vehicle, on the grapple's line, or
    /// before the neutral head is measured.
    Animated,
    /// The neutral head over the root.
    Root,
    /// Rico's animated head, followed by the held view.
    Followed,
}

impl CameraHead {
    /// The head the camera hangs from, given whether the view is held at all (`held` is `None`
    /// when it is not) and the source it is held from.
    pub(crate) fn of(held: Option<HeldSource>) -> Self {
        match held {
            None => Self::Animated,
            Some(HeldSource::Root) => Self::Root,
            Some(HeldSource::Head) => Self::Followed,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Animated => "animated head",
            Self::Root => "neutral head over the root",
            Self::Followed => "followed animated head",
        }
    }
}

/// How tightly the followed head follows Rico's animated head about the root: its smoothing,
/// seconds, and its fastest speed.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct FollowGain {
    pub(crate) smoothing_s: f32,
    pub(crate) max_speed_mps: f32,
}

impl FollowGain {
    /// The follow's usual gain, which eases a get-up's rise and a wingsuit's opening.
    pub(crate) fn eased() -> Self {
        let tuning = &LOCOMOTION.get().follow;
        Self {
            smoothing_s: tuning.smoothing_s,
            max_speed_mps: tuning.max_speed_mps,
        }
    }

    /// The tight gain while Rico is thrown about: a ragdoll, a death, or the boost wingsuit's
    /// recovery from a tumble.
    pub(crate) fn tight() -> Self {
        let tuning = &LOCOMOTION.get().follow;
        Self {
            smoothing_s: tuning.tumble_smoothing_s,
            max_speed_mps: tuning.tumble_max_speed_mps,
        }
    }
}

/// The held view's head at the previous and the current tick.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct HeadPair {
    pub previous: Vec3,
    pub current: Vec3,
}

/// Follows the held view's head from one source to the other without a jump.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct HeadFollower {
    state: FollowState,
    last: Option<Vec3>,
}

#[derive(Debug, Copy, Clone, PartialEq, Default)]
enum FollowState {
    /// Not running: the head is the source's.
    #[default]
    Idle,
    /// Over the root, with what is left of the difference from the previous source and its rate.
    Root { offset: Vec3, rate: Vec3 },
    /// Following the animated head: the followed head's offset from the root and its rate, and
    /// the root's last tick, for telling the body's motion from the root's re-placing.
    Head {
        offset: Vec3,
        rate: Vec3,
        root: RootTrack,
    },
}

/// The root and the head's offset from it at the last followed tick, and the root's velocity
/// before it.
#[derive(Debug, Copy, Clone, PartialEq)]
struct RootTrack {
    root: Vec3,
    target: Vec3,
    velocity: Vec3,
}

impl RootTrack {
    fn new(root: Vec3, target: Vec3) -> Self {
        Self {
            root,
            target,
            velocity: Vec3::ZERO,
        }
    }

    /// Fold in this tick's `root` and the head's `target` offset from it over `dt` seconds, and
    /// return how far the followed offset `from` moves so the view does not ride a re-placed
    /// root: when the head's offset moved more than `jump_m` against the root this tick, the root
    /// was re-placed under the body, and the view takes the root's last velocity instead of its
    /// step. Zero on any other tick.
    fn rebase(&mut self, root: Vec3, target: Vec3, dt: f32, jump_m: f32) -> Vec3 {
        let step = root - self.root;
        let jumped = (target - self.target).length() > jump_m;
        let shift = if jumped {
            self.velocity * dt - step
        } else {
            if dt > 0.0 {
                self.velocity = step / dt;
            }
            Vec3::ZERO
        };
        self.root = root;
        self.target = target;
        if shift.is_finite() { shift } else { Vec3::ZERO }
    }
}

impl HeadFollower {
    pub const fn new() -> Self {
        Self {
            state: FollowState::Idle,
            last: None,
        }
    }

    /// Advance by one tick of `dt` seconds with the view hung from `source`: `root` is the neutral
    /// head over the root and `animated` Rico's animated head, both world space. `gain` is how
    /// tightly a followed head follows.
    pub fn step(
        &mut self,
        source: HeldSource,
        root: Vec3,
        animated: Vec3,
        dt: f32,
        gain: FollowGain,
    ) -> HeadPair {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let current = if root.is_finite() && animated.is_finite() {
            self.advance(source, root, animated, dt, gain)
        } else {
            self.state = FollowState::Idle;
            match source {
                HeldSource::Root => root,
                HeldSource::Head => animated,
            }
        };
        let previous = self.last.unwrap_or(current);
        self.last = Some(current);
        HeadPair { previous, current }
    }

    /// Forget the follow: the next step starts at its source.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    fn advance(
        &mut self,
        source: HeldSource,
        root: Vec3,
        animated: Vec3,
        dt: f32,
        gain: FollowGain,
    ) -> Vec3 {
        let tuning = &LOCOMOTION.get().follow;
        let shown = self.last.filter(|last| last.is_finite());
        match (source, self.state) {
            (HeldSource::Root, FollowState::Root { offset, rate }) => {
                let (offset, rate) = damp(offset, rate, Vec3::ZERO, tuning.return_smoothing_s, dt);
                self.state = FollowState::Root { offset, rate };
                root + offset
            }
            (HeldSource::Root, _) => {
                let offset = shown.map_or(Vec3::ZERO, |shown| shown - root);
                self.state = FollowState::Root {
                    offset,
                    rate: Vec3::ZERO,
                };
                self.advance(source, root, animated, dt, gain)
            }
            (
                HeldSource::Head,
                FollowState::Head {
                    offset: from,
                    rate,
                    root: mut track,
                },
            ) => {
                let target = animated - root;
                let from = from + track.rebase(root, target, dt, tuning.root_jump_m);
                let (offset, rate) = damp(from, rate, target, gain.smoothing_s, dt);
                let step = offset - from;
                let max_step = gain.max_speed_mps * dt;
                let (offset, rate) = if step.length() > max_step {
                    (
                        from + step.normalize() * max_step,
                        rate.clamp_length_max(gain.max_speed_mps),
                    )
                } else {
                    (offset, rate)
                };
                self.state = FollowState::Head {
                    offset,
                    rate,
                    root: track,
                };
                root + offset
            }
            (HeldSource::Head, _) => {
                // Seeded on this tick's root, so the first followed tick sees no jump.
                self.state = FollowState::Head {
                    offset: shown.unwrap_or(animated) - root,
                    rate: Vec3::ZERO,
                    root: RootTrack::new(root, animated - root),
                };
                self.advance(source, root, animated, dt, gain)
            }
        }
    }
}

/// Whether a landing or a one-off has carried Rico's head far enough from the root, for long
/// enough, that the held view follows it.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct Escape {
    away_s: f32,
    escaped: bool,
}

impl Escape {
    pub const fn new() -> Self {
        Self {
            away_s: 0.0,
            escaped: false,
        }
    }

    /// Fold in one tick of `dt` seconds. `allowed` says the case may escape at all, and
    /// `distance` is how far the animated head is from the neutral head over the root
    /// ([`escape_distance`]). Returns whether the view follows the animated head.
    pub fn step(&mut self, allowed: bool, distance: f32, dt: f32) -> bool {
        let tuning = &LOCOMOTION.get().follow;
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if !allowed || !distance.is_finite() {
            *self = Self::new();
            return false;
        }
        if self.escaped {
            if distance < tuning.escape_return_m {
                *self = Self::new();
            }
            return self.escaped;
        }
        if distance > tuning.escape_m {
            self.away_s += dt;
            self.escaped = self.away_s >= tuning.escape_s;
        } else {
            self.away_s = 0.0;
        }
        self.escaped
    }

    /// Start escaped: the view takes over from a source that left the head well away from the
    /// root's, and follows the animated head until it is over the root again rather than cutting
    /// through the body. `away` is the animated head less the neutral head over the root:
    /// horizontally past [`escape_m`](FollowTuning::escape_m), or dropped below it by more than
    /// [`seed_drop_m`](FollowTuning::seed_drop_m), which starts the view on the head after a body
    /// that came up from a crouch.
    pub fn seed(&mut self, away: Vec3) {
        if !away.is_finite() {
            return;
        }
        let tuning = &LOCOMOTION.get().follow;
        let horizontal = Vec3::new(away.x, 0.0, away.z).length();
        let drop = (-away.y).max(0.0);
        if horizontal > tuning.escape_m || drop > tuning.seed_drop_m {
            self.escaped = true;
        }
    }
}

/// An instant recovery from a ragdoll ([`crate::hooks::animation::getup`]), which stands Rico up
/// in one tick while his animated pose still lies on the ground and rises into the idle over the
/// next few. The held view cuts to the root with him rather than following the head up through the
/// body, and the escape stays off while the pose rises under it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(crate) enum Recovery {
    /// No recovery under way.
    #[default]
    Idle,
    /// Rico has been stood up; the view cuts to the root once the case no longer follows the head.
    Pending,
    /// The view has cut to the root and holds it there until the animated head is back over it.
    Rising,
}

impl Recovery {
    /// Note that Rico was stood up at once.
    pub(crate) fn begin(&mut self) {
        *self = Self::Pending;
    }

    /// Fold in one tick: `follows` says the case has the view follow the head, and `distance` is
    /// how far the animated head is from the neutral head over the root ([`escape_distance`]).
    /// Returns whether the view cuts to the root on this tick.
    pub(crate) fn step(&mut self, follows: bool, distance: f32) -> bool {
        match *self {
            Self::Pending if !follows => {
                *self = Self::Rising;
                true
            }
            Self::Rising
                if follows
                    || distance.is_nan()
                    || distance < LOCOMOTION.get().follow.escape_return_m =>
            {
                *self = Self::Idle;
                false
            }
            _ => false,
        }
    }

    /// Whether the view is held over the root against the escape.
    pub(crate) fn holds_root(self) -> bool {
        self == Self::Rising
    }
}

/// How far the animated head is from the neutral head over the root for the escape, given the
/// difference `away` between them, metres: the horizontal distance, or the head's drop scaled so a
/// drop of the locomotion tuning's `follow.escape_drop_m` counts as its `follow.escape_m`,
/// whichever is further. A landing's crouch drops
/// the head well short of the drop's threshold; a body lying on the ground does not.
pub(crate) fn escape_distance(away: Vec3) -> f32 {
    let tuning = &LOCOMOTION.get().follow;
    let horizontal = Vec3::new(away.x, 0.0, away.z).length();
    let drop = (-away.y).max(0.0) * tuning.escape_m / tuning.escape_drop_m;
    horizontal.max(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn the_camera_head_names_the_held_source() {
        assert_eq!(CameraHead::of(None), CameraHead::Animated);
        assert_eq!(CameraHead::of(Some(HeldSource::Root)), CameraHead::Root);
        assert_eq!(CameraHead::of(Some(HeldSource::Head)), CameraHead::Followed);
    }

    #[test]
    fn over_the_root_the_head_is_the_roots() {
        let mut follow = HeadFollower::new();
        let root = Vec3::new(1.0, 1.7, 2.0);
        let pair = follow.step(HeldSource::Root, root, Vec3::ZERO, DT, FollowGain::eased());
        assert_eq!(pair.current, root);
        let moved = root + Vec3::X;
        assert_eq!(
            follow
                .step(HeldSource::Root, moved, Vec3::ZERO, DT, FollowGain::eased())
                .current,
            moved
        );
    }

    #[test]
    fn following_starts_where_the_view_is_and_reaches_the_head() {
        let mut follow = HeadFollower::new();
        let root = Vec3::new(0.0, 1.7, 0.0);
        let head = Vec3::new(0.0, 0.3, 0.6);
        follow.step(HeldSource::Root, root, head, DT, FollowGain::eased());
        let first = follow
            .step(HeldSource::Head, root, head, DT, FollowGain::eased())
            .current;
        assert!(first.distance(root) < 0.1, "{first}");
        let mut last = first;
        for _ in 0..120 {
            last = follow
                .step(HeldSource::Head, root, head, DT, FollowGain::eased())
                .current;
        }
        assert!(last.distance(head) < 0.01, "{last}");
    }

    #[test]
    fn the_follow_never_moves_faster_than_its_cap() {
        let mut follow = HeadFollower::new();
        let root = Vec3::new(0.0, 1.7, 0.0);
        let head = Vec3::new(0.0, -5.0, 0.0);
        let mut last = follow
            .step(HeldSource::Root, root, head, DT, FollowGain::eased())
            .current;
        for _ in 0..60 {
            let next = follow
                .step(HeldSource::Head, root, head, DT, FollowGain::eased())
                .current;
            assert!(next.distance(last) <= LOCOMOTION.get().follow.max_speed_mps * DT + 1e-5);
            last = next;
        }
    }

    #[test]
    fn a_body_moving_fast_carries_the_followed_view_with_it() {
        // A ragdoll thrown off a car at 20 m/s, its head a steady offset from the root.
        let mut follow = HeadFollower::new();
        let offset = Vec3::new(0.0, -1.2, 0.4);
        let velocity = Vec3::new(20.0, -3.0, 0.0);
        let mut root = Vec3::new(0.0, 1.7, 0.0);
        follow.step(
            HeldSource::Root,
            root,
            root + offset,
            DT,
            FollowGain::eased(),
        );
        let mut last = Vec3::ZERO;
        for _ in 0..120 {
            root += velocity * DT;
            last = follow
                .step(
                    HeldSource::Head,
                    root,
                    root + offset,
                    DT,
                    FollowGain::eased(),
                )
                .current;
        }
        assert!(
            last.distance(root + offset) < 0.01,
            "the view keeps up with the body: {last} against {}",
            root + offset
        );
    }

    #[test]
    fn a_root_re_placed_under_the_ragdoll_does_not_jump_the_view() {
        // A ragdoll sliding at 3 m/s whose root the game moves a metre ahead in one tick, while
        // the head moves half as far: the shape of the wingsuit crashes' ragdolls.
        let jump_m = LOCOMOTION.get().follow.root_jump_m;
        let max_speed = LOCOMOTION.get().follow.max_speed_mps;
        let velocity = Vec3::new(3.0, 0.0, 0.0);
        let mut follow = HeadFollower::new();
        let mut root = Vec3::new(0.0, 0.3, 0.0);
        let mut head = root + Vec3::new(0.0, 0.1, -0.7);
        follow.step(HeldSource::Root, root, head, DT, FollowGain::eased());
        let mut last = follow
            .step(HeldSource::Head, root, head, DT, FollowGain::eased())
            .current;
        for _ in 0..60 {
            root += velocity * DT;
            head += velocity * DT;
            last = follow
                .step(HeldSource::Head, root, head, DT, FollowGain::eased())
                .current;
        }
        root += Vec3::new(1.0, 0.0, 0.0);
        head += Vec3::new(0.45, 0.0, 0.0);
        assert!((Vec3::new(0.55, 0.0, 0.0)).length() > jump_m);
        let after = follow
            .step(HeldSource::Head, root, head, DT, FollowGain::eased())
            .current;
        // The view carries on at the root's velocity and takes one capped step toward the head,
        // rather than the root's metre.
        assert!(
            after.distance(last) <= (velocity.length() + max_speed) * DT + 1e-4,
            "the view carries on at the root's velocity: {after} from {last}"
        );
        // From there it eases onto the head, never faster than the follow's cap about the root.
        let mut previous = after;
        for _ in 0..120 {
            root += velocity * DT;
            head += velocity * DT;
            let next = follow
                .step(HeldSource::Head, root, head, DT, FollowGain::eased())
                .current;
            assert!(next.distance(previous) <= (velocity.length() + max_speed) * DT + 1e-4);
            previous = next;
        }
        assert!(previous.distance(head) < 0.01, "{previous} against {head}");
    }

    #[test]
    fn a_tight_follow_keeps_the_view_at_a_tumbling_head() {
        // The head swings round the root at 6 m/s, faster than the eased follow's cap, as in a
        // flailing ragdoll.
        let root = Vec3::new(0.0, 1.7, 0.0);
        let radius = 0.8;
        let speed = 6.0;
        let worst_lag = |gain: FollowGain| {
            let mut follow = HeadFollower::new();
            follow.step(HeldSource::Head, root, root, DT, gain);
            let mut worst = 0.0_f32;
            for tick in 1..=90 {
                let angle = tick as f32 * DT * speed / radius;
                let head = root + Vec3::new(angle.sin(), angle.cos() - 1.0, 0.0) * radius;
                let shown = follow.step(HeldSource::Head, root, head, DT, gain).current;
                if tick > 15 {
                    worst = worst.max(shown.distance(head));
                }
            }
            worst
        };
        let eased = worst_lag(FollowGain::eased());
        let tight = worst_lag(FollowGain::tight());
        assert!(
            tight < eased * 0.5,
            "the tight follow stays nearer the head: {tight} against {eased}"
        );
        assert!(
            tight < speed * LOCOMOTION.get().follow.tumble_smoothing_s * 1.5,
            "{tight}"
        );
    }

    #[test]
    fn the_escape_counts_a_long_drop_and_not_a_crouch() {
        assert!(escape_distance(Vec3::new(0.0, -0.5, 0.0)) < LOCOMOTION.get().follow.escape_m);
        assert!(escape_distance(Vec3::new(0.0, -1.3, 0.0)) > LOCOMOTION.get().follow.escape_m);
        assert!(escape_distance(Vec3::new(0.0, 0.5, 0.5)) > LOCOMOTION.get().follow.escape_m);
        assert!(escape_distance(Vec3::new(0.3, 0.0, 0.0)) < LOCOMOTION.get().follow.escape_m);
    }

    #[test]
    fn a_seeded_escape_follows_until_the_head_is_back() {
        let mut escape = Escape::new();
        escape.seed(Vec3::new(0.2, 0.0, 0.0));
        assert!(!escape.step(true, 0.3, DT), "a near head seeds nothing");
        escape.seed(Vec3::new(0.0, -0.5, 0.0));
        assert!(escape.step(true, 1.0, DT));
        assert!(escape.step(true, 0.3, DT));
        assert!(!escape.step(true, 0.1, DT));
    }

    #[test]
    fn a_handover_by_a_drop_starts_the_view_on_the_head() {
        let mut escape = Escape::new();
        escape.seed(Vec3::new(0.0, -0.2, 0.0));
        assert!(
            !escape.step(true, 0.9, DT),
            "a shallow drop does not seed the escape"
        );
        let mut escape = Escape::new();
        escape.seed(Vec3::new(0.0, -0.4, 0.0));
        assert!(
            escape.step(true, 0.25, DT),
            "a deeper drop starts the view on the head"
        );
    }

    #[test]
    fn returning_to_the_root_winds_the_difference_down() {
        let mut follow = HeadFollower::new();
        let root = Vec3::new(0.0, 1.7, 0.0);
        let head = Vec3::new(0.0, 0.5, 0.5);
        for _ in 0..120 {
            follow.step(HeldSource::Head, root, head, DT, FollowGain::eased());
        }
        let first = follow
            .step(HeldSource::Root, root, head, DT, FollowGain::eased())
            .current;
        assert!(first.distance(head) < 0.1, "{first}");
        let mut last = first;
        for _ in 0..120 {
            last = follow
                .step(HeldSource::Root, root, head, DT, FollowGain::eased())
                .current;
        }
        assert!(last.distance(root) < 0.01, "{last}");
    }

    #[test]
    fn the_previous_head_is_the_last_ticks() {
        let mut follow = HeadFollower::new();
        let a = follow.step(
            HeldSource::Root,
            Vec3::Y,
            Vec3::ZERO,
            DT,
            FollowGain::eased(),
        );
        assert_eq!(a.previous, a.current);
        let b = follow.step(
            HeldSource::Root,
            Vec3::Y * 2.0,
            Vec3::ZERO,
            DT,
            FollowGain::eased(),
        );
        assert_eq!(b.previous, a.current);
    }

    #[test]
    fn a_landing_dip_does_not_escape_and_a_long_excursion_does() {
        let mut escape = Escape::new();
        for _ in 0..18 {
            assert!(!escape.step(true, 0.9, DT));
        }
        assert!(!escape.step(true, 0.1, DT));
        let mut escaped = false;
        for _ in 0..30 {
            escaped = escape.step(true, 0.9, DT);
        }
        assert!(escaped);
        assert!(
            escape.step(true, 0.3, DT),
            "it holds until the head is back"
        );
        assert!(!escape.step(true, 0.1, DT));
    }

    #[test]
    fn a_case_that_may_not_escape_never_does() {
        let mut escape = Escape::new();
        for _ in 0..120 {
            assert!(!escape.step(false, 2.0, DT));
        }
    }

    #[test]
    fn a_recovery_cuts_once_the_case_leaves_the_head() {
        let mut recovery = Recovery::default();
        assert!(
            !recovery.step(false, 1.0),
            "nothing to cut without a recovery"
        );
        recovery.begin();
        assert!(!recovery.step(true, 1.0), "the case still follows the head");
        assert!(recovery.step(false, 1.0), "the case left the head: cut");
        assert!(recovery.holds_root());
        assert!(!recovery.step(false, 1.0), "the cut happens once");
    }

    #[test]
    fn a_recovery_holds_the_root_until_the_head_is_back() {
        let return_m = LOCOMOTION.get().follow.escape_return_m;
        let mut recovery = Recovery::default();
        recovery.begin();
        recovery.step(false, 1.0);
        recovery.step(false, return_m + 0.1);
        assert!(recovery.holds_root(), "the pose is still rising");
        recovery.step(false, return_m * 0.5);
        assert!(!recovery.holds_root(), "the head is back over the root");
    }

    #[test]
    fn a_new_ragdoll_ends_a_rising_recovery() {
        let mut recovery = Recovery::default();
        recovery.begin();
        recovery.step(false, 1.0);
        recovery.step(true, 1.0);
        assert!(!recovery.holds_root());
        assert!(
            !recovery.step(false, 1.0),
            "the next leave from the head is not cut"
        );
    }

    #[test]
    fn a_recovery_with_no_distance_ends() {
        let mut recovery = Recovery::default();
        recovery.begin();
        recovery.step(false, 1.0);
        recovery.step(false, f32::NAN);
        assert!(!recovery.holds_root());
    }

    #[test]
    fn a_cut_follower_starts_on_the_root_with_no_jump_in_the_pair() {
        let mut follow = HeadFollower::new();
        let root = Vec3::new(0.0, 1.7, 0.0);
        let head = Vec3::new(0.0, 0.4, 0.6);
        for _ in 0..60 {
            follow.step(HeldSource::Head, root, head, DT, FollowGain::eased());
        }
        follow.reset();
        let pair = follow.step(HeldSource::Root, root, head, DT, FollowGain::eased());
        assert_eq!(pair.current, root);
        assert_eq!(
            pair.previous, root,
            "the tick's pair does not interpolate the cut"
        );
    }
}
