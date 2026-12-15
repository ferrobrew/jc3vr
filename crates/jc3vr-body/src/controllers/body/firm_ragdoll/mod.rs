//! The firm ragdoll: Rico's body hung from the physics for grapple swings, hangs, and the canopy.
//!
//! Swinging on the grapple lock, hanging from a hook, and riding the canopy, Rico's animated legs
//! ignore the swing: they stay in the clip's pose however the line throws the body, and under the
//! canopy they hang stiff. The game's ragdoll has presets that keep the upper body keyframed to
//! the animated pose and drive the hips and legs as dynamic bodies with constraint motors toward
//! it: the grapple hang's ([`RagdollParamIdSymbolTable::GRAPPLE_HANG`]) and the canopy's, which the
//! game already applies under the canopy. A preset with keyframed bones keeps the ragdoll under the
//! owner's control, so the character does not ragdoll and its animation graph never sees one.
//!
//! The firm mode wants the grapple hang's preset while the lock holds the line, and keeps the
//! canopy's own preset under the canopy, while the body settings' `firm_ragdoll` switch is on. The
//! character's preset id is written with its sync flag (as the game's canopy update writes it), so
//! the next pre-physics pass makes the ragdoll, and the ragdoll's blend weight is written each tick
//! just before the post-physics pass blends the simulated pose into the animated one
//! ([`Character::PostPhysicsUpdateRagdoll`]). On the line nothing in the preset's sync raises the
//! weight, so the mode ramps it in over the body tuning's `firm_ragdoll.blend_in_s` and out over
//! its `blend_out_s`; under the canopy the game's own canopy update raises it slowly and lowers it
//! fast, and the mode's ramp only caps it. The saved preset id comes back once the mode is out.
//! The blend lands before the HumanIK solve, so the head, the hands, and the chest stay the mod's;
//! the procedural legs stand down while the physics has any weight, so the physics owns them.
//!
//! The ragdoll's pre-physics step reads its muscle target from the raw animation, before the mod's
//! solve. [`feed`] builds the producer to hand it instead ([`stand_in`]), whose current pose stands
//! on this tick's clip, with the last tick's final pose's turns above the spine and the IK body's
//! legs below the hips ([`target`]), from the bones and legs the IK body publishes at each gate
//! while the mode is in ([`publish_source`]). A detour on the local player's ragdoll's
//! pre-physics step ([`RagdollInstance::PrePhysicsUpdate`]) hands it over, together with the
//! character's world matrix led by a step of its measured velocity: the step places the target on
//! the world matrix from before the proxy's step and the blend reads the bodies against the matrix
//! after it, so a target on the unled matrix trails the root by a step of its motion, a metre at a
//! swing's speed.
//!
//! A guard measures how far the last final pose drew the hips from where this tick's clip puts
//! them. Past the tuning's `firm_ragdoll.guard_m` the physics has carried the body away from the
//! root, and the mode drops its weight to zero at once and stays out of that spell until its want
//! ends or another spell is wanted.
//!
//! [`RagdollInstance::PrePhysicsUpdate`]: jc3gi::animation::ragdoll::RagdollInstance::PrePhysicsUpdate
//! [`RagdollParamIdSymbolTable::GRAPPLE_HANG`]: jc3gi::animation::symbol_table::RagdollParamIdSymbolTable::GRAPPLE_HANG
//! [`Character::PostPhysicsUpdateRagdoll`]: jc3gi::character::character::Character::PostPhysicsUpdateRagdoll

mod stand_in;
pub(crate) mod target;

use std::sync::atomic::{AtomicBool, Ordering};

use detours_macro::detour;
use glam::{Mat4, Vec3};
use jc3gi::{
    animation::{
        pose_producer::PoseProducer, ragdoll::RagdollInstance,
        symbol_table::RagdollParamIdSymbolTable,
    },
    character::character::Character,
    types::math::Matrix4,
};
use jc3vr_core::{game_tick::GameTick, published::Stamp};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

pub(crate) use crate::controllers::body::firm_ragdoll::stand_in::TargetReport;
use crate::{
    controllers::{
        body::{
            config::BODY_REMAP_CONFIG,
            firm_ragdoll::{
                stand_in::StandIn,
                target::{IkLegs, TargetBones},
            },
            procedural::tuning::PROCEDURAL,
        },
        physics::local_player::LocalPlayer,
    },
    tuning::FRESHNESS,
};

pub fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&PRE_PHYSICS_UPDATE_BINDER)
        .with_static_binder(&POST_PHYSICS_UPDATE_RAGDOLL_BINDER)
}

/// What the firm mode is asked for on an input tick.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Want {
    /// Nothing: the animation owns the body.
    Off,
    /// The grapple lock holds the line: the grapple hang's preset.
    Line,
    /// Under the canopy: the canopy's own preset, at the game's weight.
    Canopy,
}

/// What the firm mode is in for.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Spell {
    /// The grapple lock's line, on the grapple hang's preset, at the mode's own weight.
    Line,
    /// The canopy, on its own preset, at the game's weight capped by the mode's ramp.
    Canopy,
}

impl Spell {
    /// What the spell is for, as the readout names it.
    pub fn name(self) -> &'static str {
        match self {
            Spell::Line => "line",
            Spell::Canopy => "canopy",
        }
    }
}

/// The firm mode's readout, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct FirmStatus {
    /// The blend weight written last.
    pub weight: f32,
    /// Whether the mode is in, ramping in or holding.
    pub active: bool,
    /// What the mode is in or going out for.
    pub spell: Option<Spell>,
    /// The preset id the mode is on, when it is in.
    pub preset: Option<u32>,
    /// How many ticks the muscle target was composed, and how many could not be.
    pub targets: u64,
    pub refused: u64,
    /// Whether the last target took the IK body's legs rather than the clip's.
    pub ik_legs: bool,
    /// How far the last target stood from the clip, and the drawn hips from the root.
    pub report: TargetReport,
    /// The furthest the drawn hips stood from the root in this spell, or the last, metres.
    pub peak_offset_m: f32,
    /// Whether the guard let go of the body in this spell.
    pub tripped: bool,
}

/// The firm mode's readout.
pub fn status() -> FirmStatus {
    STATE.lock().status
}

/// Whether the physics owns the legs this tick: the procedural legs stand down.
pub(crate) fn owns_legs() -> bool {
    OWNS_LEGS.load(Ordering::Relaxed)
}

/// Publish the bones the muscle target is composed on and the IK body's legs, from the solve gate
/// while the physics owns the legs.
pub(crate) fn publish_source(bones: TargetBones, legs: Option<IkLegs>, now: Stamp) {
    *SOURCE.lock() = Some(Source {
        bones,
        legs,
        at: now,
    });
}

/// The producer to hand the local player's ragdoll's pre-physics step in place of `producer`: the
/// stand-in holding the muscle target while the firm mode is in and the IK body has published its
/// source, and `producer` itself otherwise. Trips the guard when the last final pose drew the hips
/// too far from the root.
///
/// # Safety
///
/// `character` must be the live local player and `producer` its animation controller's producer,
/// between the producer's buffer exchange and the end of the ragdoll's pre-physics step, on the
/// thread running it. The returned producer is valid until the next call.
pub(crate) unsafe fn feed(character: &Character, producer: *mut PoseProducer) -> *mut PoseProducer {
    let source = SOURCE.lock().filter(|source| {
        FRESHNESS
            .get()
            .body
            .firm_ragdoll_source_ms
            .window()
            .holds(source.at, Stamp::now())
    });
    let (Some(source), true, Some(live)) =
        (source, in_mode(character), unsafe { producer.as_ref() })
    else {
        return producer;
    };
    let fed = unsafe { STAND_IN.lock().refresh(live, source.bones, source.legs) };
    let mut state = STATE.lock();
    match fed {
        Some((stand_in, report)) => {
            if state.status.targets == state.logged_targets {
                tracing::info!(
                    target: "controllers",
                    ik_legs = source.legs.is_some(),
                    upper_shift_m = report.upper_shift_m,
                    left_thigh_turn_deg = report.thigh_turn_deg[0],
                    right_thigh_turn_deg = report.thigh_turn_deg[1],
                    hips_offset_m = report.hips_offset_m,
                    "firm ragdoll: the muscle target stands on the clip",
                );
            }
            state.status.targets += 1;
            state.status.ik_legs = source.legs.is_some();
            state.status.report = report;
            state.status.peak_offset_m = state.status.peak_offset_m.max(report.hips_offset_m);
            guard(&mut state, report.hips_offset_m);
            stand_in
        }
        None => {
            state.status.refused += 1;
            tracing::debug!(target: "controllers", "firm ragdoll: the muscle target could not be composed");
            producer
        }
    }
}

/// Step the firm mode for the local player on an input tick, asked for `want`, in a game tick
/// before the world update. With the body settings' switch off it is asked for nothing.
pub fn input_tick(game: &GameTick<'_>, want: Want) {
    let want = if BODY_REMAP_CONFIG.query(|c| c.firm_ragdoll) {
        want
    } else {
        Want::Off
    };
    if let Some(mut player) = LocalPlayer::get(game) {
        tick(&mut player, want);
    }
}

/// Step the firm mode for the local `player`.
fn tick(player: &mut LocalPlayer<'_>, want: Want) {
    let character = player.character_mut();
    let now = Stamp::now();
    let mut state = STATE.lock();
    let mut current = character.m_CurrentRagdollParamsID;
    step(
        &mut state,
        want,
        &mut current,
        now,
        |spell| match spell {
            Spell::Line => unsafe { preset_id(RagdollParamIdSymbolTable::GRAPPLE_HANG) },
            Spell::Canopy => unsafe { preset_id(RagdollParamIdSymbolTable::PARACHUTING) },
        },
        |id| unsafe { request_preset(character, id) },
    );
    state.status.active = matches!(state.mode, Mode::In { .. });
    state.status.spell = state.mode.spell();
    state.status.preset = state.mode.preset();
    if state.mode == Mode::Off {
        state.status.weight = 0.0;
        OWNS_LEGS.store(false, Ordering::Relaxed);
    }
}

/// Step the firm mode's state for one tick: `current` is the character's current ragdoll preset
/// and is kept as the requests change it, `preset` resolves a spell's preset id, and `request`
/// asks the game for a preset.
fn step(
    state: &mut State,
    want: Want,
    current: &mut u32,
    now: Stamp,
    preset: impl Fn(Spell) -> Option<u32>,
    mut request: impl FnMut(u32),
) {
    // A spell the guard let go of stays out until its want ends or another spell takes over.
    let wanted_spell = want.spell();
    if state.status.tripped && state.tripped_by != wanted_spell {
        state.status.tripped = false;
        state.tripped_by = None;
    }
    let wanted = if state.status.tripped {
        None
    } else {
        wanted_spell
    };
    loop {
        match (state.mode, wanted) {
            (Mode::Off, None) => {
                state.logged_targets = state.status.targets;
                break;
            }
            (Mode::Off, Some(Spell::Line)) => {
                let Some(hang) = preset(Spell::Line) else {
                    break;
                };
                state.saved = Some(*current);
                if *current != hang {
                    *current = hang;
                    request(hang);
                }
                state.mode = Mode::In {
                    spell: Spell::Line,
                    preset: hang,
                    since: now,
                };
                state.status.peak_offset_m = 0.0;
                tracing::info!(target: "controllers", "firm ragdoll: in for the grapple line");
                break;
            }
            (Mode::Off, Some(Spell::Canopy)) => {
                // The canopy's preset is the game's; the mode only caps its weight.
                let Some(canopy) = preset(Spell::Canopy) else {
                    break;
                };
                if *current == canopy {
                    state.saved = None;
                    state.mode = Mode::In {
                        spell: Spell::Canopy,
                        preset: canopy,
                        since: now,
                    };
                    state.status.peak_offset_m = 0.0;
                    tracing::info!(target: "controllers", "firm ragdoll: in for the canopy");
                }
                break;
            }
            (Mode::In { spell, preset, .. }, Some(wanted)) if wanted == spell => {
                // A graph state's own preset write (its exit clears the id, which destroys the
                // ragdoll) is taken back while the mode still wants its preset.
                if *current != preset && state.saved.is_some() {
                    *current = preset;
                    request(preset);
                }
                break;
            }
            (Mode::In { spell, preset, .. }, _) => {
                state.mode = Mode::Out {
                    spell,
                    preset,
                    since: now,
                    from: state.status.weight,
                };
                tracing::info!(
                    target: "controllers",
                    ?spell,
                    weight = state.status.weight,
                    peak_hips_offset_m = state.status.peak_offset_m,
                    "firm ragdoll: out",
                );
                break;
            }
            (Mode::Out { spell, preset, .. }, Some(wanted)) if wanted == spell => {
                state.mode = Mode::In {
                    spell,
                    preset,
                    since: now,
                };
                break;
            }
            (Mode::Out { preset, since, .. }, _) => {
                if now.saturating_duration_since(since).as_secs_f32()
                    < PROCEDURAL.get().firm_ragdoll.blend_out_s
                {
                    break;
                }
                // Only restore what the spell replaced while it still owns the current preset and
                // no other spell is taking over; a native preset the game installed stays.
                let saved = state.saved.take();
                if wanted.is_none()
                    && *current == preset
                    && let Some(saved) = saved
                    && *current != saved
                {
                    *current = saved;
                    request(saved);
                }
                state.mode = Mode::Off;
                continue;
            }
        }
    }
}

impl Want {
    fn spell(self) -> Option<Spell> {
        match self {
            Want::Off => None,
            Want::Line => Some(Spell::Line),
            Want::Canopy => Some(Spell::Canopy),
        }
    }
}

/// Whether the firm mode is in or going out on `character`'s current preset.
fn in_mode(character: &Character) -> bool {
    STATE
        .lock()
        .mode
        .preset()
        .is_some_and(|preset| character.m_CurrentRagdollParamsID == preset)
}

/// Let go of the body when the last final pose drew the hips `offset_m` from the root, past the
/// guard's bound: the weight drops to zero at once, and the mode stays out until the line or the
/// canopy ends.
fn guard(state: &mut State, offset_m: f32) {
    let bound_m = PROCEDURAL.get().firm_ragdoll.guard_m;
    let (Mode::In { spell, preset, .. } | Mode::Out { spell, preset, .. }) = state.mode else {
        return;
    };
    if offset_m <= bound_m || state.status.tripped {
        return;
    }
    tracing::warn!(
        target: "controllers",
        ?spell,
        offset_m,
        bound_m,
        weight = state.status.weight,
        "firm ragdoll: the drawn body left the root; out until the spell ends",
    );
    state.status.tripped = true;
    state.tripped_by = Some(spell);
    state.mode = Mode::Out {
        spell,
        preset,
        since: Stamp::now(),
        from: 0.0,
    };
}

#[detour(address = jc3gi::animation::ragdoll::RagdollInstance::PrePhysicsUpdate_ADDRESS)]
fn pre_physics_update(
    instance: *mut RagdollInstance,
    wanted_world_matrix: *const Matrix4,
    pose: *mut PoseProducer,
    dt: f32,
) {
    // SAFETY: the local player is read for identity and its velocity; the owner steps its own
    // live instance with its character's producer, between the producer's exchange and the
    // physics.
    let (pose, led) = match unsafe { Character::GetLocalPlayerCharacter().as_ref() } {
        Some(player) if !instance.is_null() && std::ptr::eq(player.m_Ragdoll.px, instance) => {
            let pose = unsafe { feed(player, pose) };
            let led = if in_mode(player) && !wanted_world_matrix.is_null() {
                led_world(
                    Mat4::from(unsafe { *wanted_world_matrix }),
                    Vec3::from(player.m_MeasuredWorldVelocity),
                    dt,
                )
                .map(Matrix4::from)
            } else {
                None
            };
            (pose, led)
        }
        _ => (pose, None),
    };
    let wanted = led
        .as_ref()
        .map_or(wanted_world_matrix, |led| led as *const Matrix4);
    PRE_PHYSICS_UPDATE
        .get()
        .unwrap()
        .call(instance, wanted, pose, dt);
}

/// The world matrix `world` led by a step `dt` of the velocity `velocity`: where the proxy's step
/// is about to carry the root. `None` for a step that is not finite.
fn led_world(world: Mat4, velocity: Vec3, dt: f32) -> Option<Mat4> {
    let step = velocity * dt;
    step.is_finite().then(|| {
        let mut led = world;
        led.w_axis += step.extend(0.0);
        led
    })
}

#[detour(address = jc3gi::character::character::Character::PostPhysicsUpdateRagdoll_ADDRESS)]
fn post_physics_update_ragdoll(character: *mut Character, dt: f32) {
    // SAFETY: the post-physics pass passes its live character.
    if let Some(character) = unsafe { character.as_mut() }.filter(|c| c.m_IsLocalCharacter) {
        let mut state = STATE.lock();
        let mode = state.mode;
        let mut written = None;
        if let (Some(spell), Some(preset)) = (mode.spell(), mode.preset())
            && character.m_CurrentRagdollParamsID == preset
            && let Some(instance) = unsafe { character.m_Ragdoll.px.as_mut() }
        {
            let ramp = mode.weight(Stamp::now());
            let weight = match spell {
                Spell::Line => ramp,
                Spell::Canopy => ramp.min(instance.m_BlendWeight),
            };
            instance.m_BlendWeight = weight;
            written = Some(weight);
        }
        if let Some(weight) = written {
            state.status.weight = weight;
        }
        OWNS_LEGS.store(written.is_some_and(|w| w > 0.0), Ordering::Relaxed);
    }
    POST_PHYSICS_UPDATE_RAGDOLL
        .get()
        .unwrap()
        .call(character, dt);
}

/// The runtime id of the ragdoll preset `name`.
///
/// # Safety
///
/// The game thread, once the character manager's ragdoll description has loaded.
unsafe fn preset_id(name: &std::ffi::CStr) -> Option<u32> {
    let table = unsafe { RagdollParamIdSymbolTable::get() }?;
    let id = unsafe { table.string_to_id(name.as_ptr().cast()) };
    u32::try_from(id).ok().filter(|id| *id != 0)
}

/// Ask for the ragdoll preset `id`, at once, as the game's canopy update asks for its presets: the
/// next pre-physics pass makes, re-params, or (for zero) destroys the ragdoll.
///
/// # Safety
///
/// `character` is live, on the game thread outside the character's passes.
unsafe fn request_preset(character: &mut Character, id: u32) {
    character.m_CurrentRagdollParamsID = id;
    character.m_RagdollParameterBlendTime = 0.0;
    character.m_RagdollParameterReset = false;
    character.m_SyncRagdollState = true;
}

/// The firm mode's phase.
#[derive(Debug, Copy, Clone, PartialEq)]
enum Mode {
    Off,
    /// In for `spell` on `preset`, ramping in since `since`.
    In {
        spell: Spell,
        preset: u32,
        since: Stamp,
    },
    /// Going out of `spell` on `preset`, ramping down from the weight `from` since `since`.
    Out {
        spell: Spell,
        preset: u32,
        since: Stamp,
        from: f32,
    },
}

impl Mode {
    /// The mode's own ramp at `now`; under the canopy it caps the game's weight.
    fn weight(self, now: Stamp) -> f32 {
        match self {
            Mode::Off => 0.0,
            Mode::In { since, .. } => {
                let blend_in_s = PROCEDURAL.get().firm_ragdoll.blend_in_s;
                (now.saturating_duration_since(since).as_secs_f32() / blend_in_s).clamp(0.0, 1.0)
            }
            Mode::Out { since, from, .. } => {
                let blend_out_s = PROCEDURAL.get().firm_ragdoll.blend_out_s;
                let out = now.saturating_duration_since(since).as_secs_f32() / blend_out_s;
                (from * (1.0 - out)).clamp(0.0, 1.0)
            }
        }
    }

    fn spell(self) -> Option<Spell> {
        match self {
            Mode::Off => None,
            Mode::In { spell, .. } | Mode::Out { spell, .. } => Some(spell),
        }
    }

    fn preset(self) -> Option<u32> {
        match self {
            Mode::Off => None,
            Mode::In { preset, .. } | Mode::Out { preset, .. } => Some(preset),
        }
    }
}

struct State {
    mode: Mode,
    /// The preset id to restore once the mode is out, when the mode wrote one of its own.
    saved: Option<u32>,
    status: FirmStatus,
    /// The spell the guard let go of, while its trip holds.
    tripped_by: Option<Spell>,
    /// The target count when the mode last came in, so the first target of each spell is logged.
    logged_targets: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    mode: Mode::Off,
    saved: None,
    status: FirmStatus {
        weight: 0.0,
        active: false,
        spell: None,
        preset: None,
        targets: 0,
        refused: 0,
        ik_legs: false,
        report: TargetReport {
            upper_shift_m: 0.0,
            thigh_turn_deg: [0.0; 2],
            hips_offset_m: 0.0,
        },
        peak_offset_m: 0.0,
        tripped: false,
    },
    tripped_by: None,
    logged_targets: 0,
});

/// What the IK body publishes for the muscle target.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Source {
    bones: TargetBones,
    legs: Option<IkLegs>,
    at: Stamp,
}

static SOURCE: Mutex<Option<Source>> = Mutex::new(None);

static STAND_IN: Mutex<StandIn> = Mutex::new(StandIn::new());

static OWNS_LEGS: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glam::Quat;

    use super::*;

    #[test]
    fn the_weight_ramps_in_and_out_from_where_it_was() {
        let start = Stamp::now();
        let at = |s: f32| start + Duration::from_secs_f32(s);
        let tuning = PROCEDURAL.get().firm_ragdoll;
        let entering = Mode::In {
            spell: Spell::Line,
            preset: 7,
            since: start,
        };
        assert_eq!(entering.weight(start), 0.0);
        assert!((entering.weight(at(tuning.blend_in_s * 0.5)) - 0.5).abs() < 1e-3);
        assert_eq!(entering.weight(at(1.0)), 1.0);
        let leaving = Mode::Out {
            spell: Spell::Canopy,
            preset: 7,
            since: start,
            from: 0.6,
        };
        assert!((leaving.weight(start) - 0.6).abs() < 1e-6);
        assert_eq!(leaving.weight(at(tuning.blend_out_s)), 0.0);
        assert_eq!(Mode::Off.weight(start), 0.0);
        assert_eq!(leaving.preset(), Some(7));
        assert_eq!(leaving.spell(), Some(Spell::Canopy));
    }

    #[test]
    fn the_world_matrix_is_led_by_a_step_of_the_velocity() {
        let world = Mat4::from_rotation_translation(
            Quat::from_rotation_y(0.7),
            Vec3::new(10.0, 20.0, 30.0),
        );
        let led = led_world(world, Vec3::new(30.0, -3.0, 0.0), 0.5).unwrap();
        assert!(
            led.w_axis
                .truncate()
                .abs_diff_eq(Vec3::new(25.0, 18.5, 30.0), 1e-4)
        );
        // The rotation is left as it is.
        assert_eq!(led.x_axis, world.x_axis);
        assert_eq!(led.z_axis, world.z_axis);
        assert_eq!(
            led_world(world, Vec3::ZERO, 1.0 / 60.0),
            Some(world),
            "a still root is not led"
        );
        assert_eq!(led_world(world, Vec3::splat(f32::NAN), 0.1), None);
    }

    fn state(mode: Mode, saved: Option<u32>) -> State {
        State {
            mode,
            saved,
            status: FirmStatus::default(),
            tripped_by: None,
            logged_targets: 0,
        }
    }

    #[test]
    fn the_guard_lets_go_past_its_bound_and_holds_off_until_the_spell_ends() {
        let bound_m = PROCEDURAL.get().firm_ragdoll.guard_m;
        let mut state = state(
            Mode::In {
                spell: Spell::Line,
                preset: 7,
                since: Stamp::now(),
            },
            Some(0),
        );
        guard(&mut state, bound_m * 0.5);
        assert!(!state.status.tripped);
        assert!(matches!(state.mode, Mode::In { .. }));
        guard(&mut state, bound_m * 2.0);
        assert!(state.status.tripped);
        assert_eq!(state.tripped_by, Some(Spell::Line));
        let Mode::Out { from, spell, .. } = state.mode else {
            panic!("{:?}", state.mode);
        };
        assert_eq!((from, spell), (0.0, Spell::Line));
        assert_eq!(state.mode.weight(Stamp::now()), 0.0);
    }

    #[test]
    fn the_out_spell_restores_its_saved_preset_only_while_it_owns_the_current_one() {
        let tuning = PROCEDURAL.get().firm_ragdoll;
        let since = Stamp::now();
        let done = since + Duration::from_secs_f32(tuning.blend_out_s);
        let (hang, canopy, old) = (7, 9, 3);
        let presets = |spell| match spell {
            Spell::Line => Some(hang),
            Spell::Canopy => Some(canopy),
        };
        let out = Mode::Out {
            spell: Spell::Line,
            preset: hang,
            since,
            from: 1.0,
        };
        // The line still owns its preset when it ends: the old preset comes back.
        let mut ended = state(out, Some(old));
        let mut current = hang;
        let mut requested = Vec::new();
        step(&mut ended, Want::Off, &mut current, done, presets, |id| {
            requested.push(id)
        });
        assert_eq!(requested, [old]);
        assert_eq!(current, old);
        assert_eq!(ended.mode, Mode::Off);
        assert_eq!(ended.saved, None);
        // The canopy installed its preset: the old one does not overwrite it, and the incoming
        // spell is entered on the same tick.
        let mut taken_over = state(out, Some(old));
        let mut current = canopy;
        let mut requested = Vec::new();
        step(
            &mut taken_over,
            Want::Canopy,
            &mut current,
            done,
            presets,
            |id| requested.push(id),
        );
        assert!(requested.is_empty());
        assert_eq!(current, canopy);
        assert_eq!(
            taken_over.mode,
            Mode::In {
                spell: Spell::Canopy,
                preset: canopy,
                since: done,
            }
        );
        assert_eq!(taken_over.saved, None);
        // A new spell wanted while the line still holds its preset drops the old preset rather
        // than restoring it under the incoming spell.
        let mut handing_over = state(out, Some(old));
        let mut current = hang;
        let mut requested = Vec::new();
        step(
            &mut handing_over,
            Want::Canopy,
            &mut current,
            done,
            presets,
            |id| requested.push(id),
        );
        assert!(requested.is_empty());
        assert_eq!(current, hang);
        assert_eq!(handing_over.mode, Mode::Off);
        assert_eq!(handing_over.saved, None);
    }

    #[test]
    fn the_guard_trip_ends_when_another_spell_is_wanted() {
        let tuning = PROCEDURAL.get().firm_ragdoll;
        let (hang, canopy) = (7, 9);
        let mut state = state(
            Mode::In {
                spell: Spell::Line,
                preset: hang,
                since: Stamp::now(),
            },
            Some(0),
        );
        guard(&mut state, tuning.guard_m * 2.0);
        assert!(state.status.tripped);
        let done = Stamp::now() + Duration::from_secs_f32(tuning.blend_out_s);
        let mut current = canopy;
        let mut requested = Vec::new();
        step(
            &mut state,
            Want::Canopy,
            &mut current,
            done,
            |spell| match spell {
                Spell::Line => Some(hang),
                Spell::Canopy => Some(canopy),
            },
            |id| requested.push(id),
        );
        assert!(requested.is_empty());
        assert!(!state.status.tripped);
        assert_eq!(state.tripped_by, None);
        assert_eq!(
            state.mode,
            Mode::In {
                spell: Spell::Canopy,
                preset: canopy,
                since: done,
            }
        );
    }
}
