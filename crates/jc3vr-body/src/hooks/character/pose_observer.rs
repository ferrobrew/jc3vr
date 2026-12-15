//! The observer of the local player's pose-finalization pass: called with the character at the
//! solve gate after the procedural body and the deferred hand targets are queued, before the
//! solve, with the pass's effective solve step before the solve, and at the pass's end, after the
//! solve and every joint written after it. The observer is a field of the body's contributions
//! ([`crate::contributions::BodyContributions::pose_observer`]).
//!
//! All calls run on the thread that owns the character's pass. The gate and solve-step calls come
//! only for the local player's `MAIN` pass before its solve; the end call comes for every
//! character, and may pass null.

use jc3gi::character::character::Character;

use crate::contributions;

/// The points of the pose-finalization pass an observer sees.
pub struct PoseObserver {
    /// Called at the solve gate after the procedural body and the deferred hand targets are
    /// queued, before the solve.
    pub before_solve: unsafe fn(*mut Character),
    /// Called before the `MAIN` pass's solve, with the pass's effective solve step as a raw game
    /// value.
    pub solve_step: unsafe fn(*mut Character, i32),
    /// Called at the end of the pass, after the solve and every joint written after them.
    pub after_pass: unsafe fn(*mut Character),
}

/// Call the observer's [`PoseObserver::before_solve`], when one is registered.
///
/// # Safety
///
/// `character` must be a live character at the solve gate of its pose-finalization pass, after
/// every target queued there, on the thread that owns the pass.
pub(super) unsafe fn before_solve(character: *mut Character) {
    if let Some(observer) = observer() {
        unsafe { (observer.before_solve)(character) };
    }
}

/// Call the observer's [`PoseObserver::solve_step`], when one is registered.
///
/// # Safety
///
/// `character` must be a live character before the `MAIN` pass's solve of its pose-finalization
/// pass, on the thread that owns the pass.
pub(super) unsafe fn solve_step(character: *mut Character, step: i32) {
    if let Some(observer) = observer() {
        unsafe { (observer.solve_step)(character, step) };
    }
}

/// Call the observer's [`PoseObserver::after_pass`], when one is registered.
///
/// # Safety
///
/// `character` must be null or a live character at the end of its pose-finalization pass, on the
/// thread that owns the pass.
pub(super) unsafe fn after_pass(character: *mut Character) {
    if let Some(observer) = observer() {
        unsafe { (observer.after_pass)(character) };
    }
}

fn observer() -> Option<&'static PoseObserver> {
    contributions::get().and_then(|contributions| contributions.pose_observer.as_ref())
}
