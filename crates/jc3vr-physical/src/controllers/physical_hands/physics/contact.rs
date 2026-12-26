//! The hand bodies' contact events: each contact a hand body or a held gun's body starts, with the
//! impulse the solver applied at it and what it met, as the physics system's collision listener
//! reports it.
//!
//! The listener (`CHavokCollisionListener`) hands a contact-impulse event
//! ([`hknpContactImpulseEvent`]) to the engine instance of each of the contact's bodies whose
//! switch for it is set ([`PfxInstance::m_IsContactImpulseEventActive`]), through the instance's
//! own event virtual ([`PfxRigidBody::OnContactImpulseEvent`]), which does nothing on the engine's
//! wrapper. So each hand body's wrapper is given a copy of the wrapper's virtual table
//! ([`PfxRigidBody::VFTABLE`]) whose event slot is [`on_contact_impulse`], and its switch and the
//! body's event flag are set ([`PfxRigidBody::SetContactImpulseEventActive`]). Every other slot,
//! the destructor included, is the engine's own, so the wrapper lives and dies as before. The copy
//! carries the slot before the table too, the compiler's run-time type information for the class,
//! so a type query on the wrapper still finds it. The copy is a static, valid for the payload's
//! lifetime, and the bodies are destroyed before the payload unloads; a wrapper forgotten without
//! being destroyed (its body went away under it) still points at the copy, so forgetting one pins
//! the payload's image for the rest of the game's run.
//!
//! The events arrive during the physics step ([`hknpWorld::stepSolve`] dispatches them on the
//! thread that steps the world), where the world must not be changed and the game's objects are
//! mid-update. The handler only records the contact in a queue of its own; the blows are dealt on
//! the game thread's next frame tick ([`crate::controllers::physical_hands::physics::blows`]).
//!
//! [`hknpWorld::stepSolve`]: jc3gi::physics::hknpWorld::stepSolve

use std::{
    ffi::c_void,
    fmt,
    ptr::NonNull,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
    },
};

use glam::Vec3;
use jc3gi::{
    havok::{hknpContactImpulseEvent, hknpContactJacobianUtil},
    physics::{PfxInstance, PfxRigidBody, PfxRigidBodyVftable},
};
use jc3vr_core::published::{Counter, Step};
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;
use windows::Win32::System::Threading::GetCurrentThreadId;

use crate::controllers::physical_hands::physics::{callback, hit::contact_impulse};

/// A body whose contacts are listened for: a hand's own, or the body of the gun a hand holds.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Source {
    Hand(Hand),
    /// The gun the hand holds.
    Gun(Hand),
}

impl Source {
    /// The hand whose body, or whose gun's body, this is.
    pub const fn hand(self) -> Hand {
        match self {
            Source::Hand(hand) | Source::Gun(hand) => hand,
        }
    }

    const fn index(self) -> usize {
        match self {
            Source::Hand(hand) => hand.index(),
            Source::Gun(hand) => 2 + hand.index(),
        }
    }

    const ALL: [Source; SOURCES] = [
        Source::Hand(Hand::Left),
        Source::Hand(Hand::Right),
        Source::Gun(Hand::Left),
        Source::Gun(Hand::Right),
    ];
}

impl From<Hand> for Source {
    fn from(hand: Hand) -> Self {
        Source::Hand(hand)
    }
}

/// A contact a hand body, or a held gun's body, started.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Contact {
    /// The hand whose body, or whose gun's body, met something.
    pub hand: Hand,
    /// Whether it was the gun's body.
    pub gun: bool,
    /// The impulse the solver applied at the contact over the step, newton seconds.
    pub(crate) impulse_ns: f32,
    /// The other body's id.
    pub(crate) other_body: u32,
    /// The address of the other body's engine instance, zero for a body without one: an identity,
    /// as the contact is read after the step and the instance may be gone by then.
    pub(crate) other_instance: usize,
    /// The address of the other instance's owner, zero for none, an identity likewise.
    pub(crate) other_object: usize,
    /// Where the body was before the step, game space.
    pub(crate) hand_position: Vec3,
    /// The velocity the body was driven at, or moved at, for the step, world space.
    pub(crate) hand_velocity: Vec3,
}

/// Why a hand body's contacts could not be listened for.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum ContactError {
    /// The wrapper's virtual table is not the engine's wrapper table.
    ForeignTable,
}

impl fmt::Display for ContactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContactError::ForeignTable => write!(
                f,
                "hand bodies: contact events: the wrapper's virtual table is not the engine's"
            ),
        }
    }
}

impl std::error::Error for ContactError {}

/// Listen for the contacts of `source`'s body, whose wrapper `wrapper` was just constructed.
///
/// # Safety
///
/// The thread that steps the physics world, outside the step; `wrapper` must be a live wrapper the
/// engine's constructor made.
pub(super) unsafe fn listen(
    wrapper: NonNull<PfxRigidBody>,
    source: Source,
) -> Result<(), ContactError> {
    // SAFETY: the wrapper's first word is its virtual table pointer.
    let slot = wrapper.as_ptr().cast::<*const PfxRigidBodyVftable>();
    let engine_table = PfxRigidBody::VFTABLE as *const PfxRigidBodyVftable;
    if unsafe { slot.read() } != engine_table {
        return Err(ContactError::ForeignTable);
    }
    let table = TABLE.get_or_init(|| {
        // SAFETY: the engine's table is a static of exactly this many slots, preceded by the
        // compiler's run-time type information pointer.
        let mut table = unsafe { engine_table.read() };
        let type_info = unsafe { engine_table.cast::<usize>().sub(1).read() };
        table.OnContactImpulseEvent = on_contact_impulse;
        HookedTable { type_info, table }
    });
    WRAPPERS[source.index()].store(wrapper.as_ptr() as usize, Ordering::Release);
    // SAFETY: the wrapper is live, as the caller guarantees.
    let body = unsafe { (*wrapper.as_ptr()).m_BodyId };
    BODY_IDS[source.index()].store(body, Ordering::Release);
    unsafe {
        slot.write(&table.table);
        (*wrapper.as_ptr()).SetContactImpulseEventActive(true);
    }
    Ok(())
}

/// Stop attributing contacts to `source`'s body: before its wrapper is destroyed.
pub(super) fn forget(source: Source) {
    WRAPPERS[source.index()].store(0, Ordering::Release);
    BODY_IDS[source.index()].store(NO_BODY, Ordering::Release);
    MOTION.lock()[source.index()] = None;
}

/// Stop attributing contacts to `source`'s body, whose wrapper is forgotten without being
/// destroyed. A wrapper that listened keeps pointing at the payload's copy of its table, and
/// whether the engine still reaches it is unknown, so the payload's image is pinned rather than
/// unmapped under it.
pub(super) fn abandon(source: Source) {
    if listening(source) {
        tracing::warn!(
            hand = source.hand().label(),
            gun = matches!(source, Source::Gun(_)),
            "hand bodies: a forgotten body still points at the payload's virtual table; pinning \
             the payload"
        );
        jc3vr_core::module::pin();
    }
    forget(source);
}

/// Whether `source`'s body has contact events on: its wrapper is hooked for them.
pub(super) fn listening(source: impl Into<Source>) -> bool {
    WRAPPERS[source.into().index()].load(Ordering::Acquire) != 0
}

/// Ignore `source`'s contacts for the next `steps` physics steps ([`Step`]): after its body is put
/// somewhere rather than moved there (made, added, placed, or carried by the rig), where it may
/// start inside what it meets and the contact would be a blow it never swung, and while it is held
/// in place. `steps` counts the physics world's fixed steps
/// ([`PhysicsSystem::STEP_SECONDS`](jc3gi::physics::PhysicsSystem::STEP_SECONDS)).
pub(super) fn mute_for(source: impl Into<Source>, steps: u64) {
    let until = Step::now().count().saturating_add(steps);
    MUTED_UNTIL[source.into().index()].fetch_max(until, Ordering::Relaxed);
}

/// Note where `source`'s body is and the velocity it is driven at, or moves at, for the coming
/// step.
pub(super) fn record_motion(source: impl Into<Source>, position: Vec3, velocity: Vec3) {
    MOTION.lock()[source.into().index()] = Some((position, velocity));
}

/// What [`record_motion`] last noted for `source`: where its body was before the step and the
/// velocity it was driven at, if one was noted since the body was last forgotten.
pub(super) fn recorded_motion(source: impl Into<Source>) -> Option<(Vec3, Vec3)> {
    MOTION.lock()[source.into().index()]
}

/// Take the contacts recorded since the last call, and how many were dropped because the queue was
/// full.
pub(super) fn take() -> (Vec<Contact>, u64) {
    let contacts = std::mem::take(&mut *QUEUE.lock());
    (contacts, DROPPED.take())
}

/// The engine wrapper's table with the event slot replaced, laid out as the compiler lays a virtual
/// table out: the run-time type information pointer in the slot before the first virtual.
#[repr(C)]
struct HookedTable {
    type_info: usize,
    table: PfxRigidBodyVftable,
}

static TABLE: OnceLock<HookedTable> = OnceLock::new();

/// How many bodies' contacts are listened for: each hand's own and its gun's.
const SOURCES: usize = 4;

/// Each source's wrapper, by its address, which is only compared; zero for none.
static WRAPPERS: [AtomicUsize; SOURCES] = [const { AtomicUsize::new(0) }; SOURCES];

/// Each listening source's body id; [`NO_BODY`] for none.
static BODY_IDS: [AtomicU32; SOURCES] = [const { AtomicU32::new(NO_BODY) }; SOURCES];

/// No body.
const NO_BODY: u32 = u32::MAX;

/// Whether `body` is one of the mod's own listening bodies: a hand's or a held gun's. A gun meets
/// its own hands through the joints, not as a contact, and a hand touching the gun it holds is
/// not a strike.
fn is_own_body(body: u32) -> bool {
    body != NO_BODY && BODY_IDS.iter().any(|id| id.load(Ordering::Acquire) == body)
}

/// Each source body's position and velocity for the coming step.
static MOTION: Mutex<[Option<(Vec3, Vec3)>; SOURCES]> = Mutex::new([None; SOURCES]);

/// The step until which each source's contacts are ignored.
static MUTED_UNTIL: [AtomicU64; SOURCES] = [const { AtomicU64::new(0) }; SOURCES];

static QUEUE: Mutex<Vec<Contact>> = Mutex::new(Vec::new());
static DROPPED: Counter = Counter::new();
static FIRST_EVENT: AtomicBool = AtomicBool::new(true);

/// The most contacts the queue holds between two frame ticks.
const QUEUE_CAPACITY: usize = 32;

/// The hand wrappers' event virtual. Records a contact the body started; never touches the world.
unsafe extern "system" fn on_contact_impulse(
    this: *mut PfxRigidBody,
    _input: *const c_void,
    event: *const hknpContactImpulseEvent,
    other: *mut PfxInstance,
    is_body_a: bool,
) {
    // The payload aborts on a panic, so the handler must not panic.
    // SAFETY: the listener passes the live event and the other body's instance, or null.
    unsafe { record(this, event, other, is_body_a) }
}

unsafe fn record(
    this: *mut PfxRigidBody,
    event: *const hknpContactImpulseEvent,
    other: *mut PfxInstance,
    is_body_a: bool,
) {
    let Some(event) = (unsafe { event.as_ref() }) else {
        return;
    };
    if event.m_status != hknpContactImpulseEvent::STATUS_STARTED
        && event.m_status != hknpContactImpulseEvent::STATUS_IMMEDIATE
    {
        return;
    }
    let this = this as usize;
    let Some(source) = Source::ALL
        .into_iter()
        .find(|source| this != 0 && WRAPPERS[source.index()].load(Ordering::Acquire) == this)
    else {
        return;
    };
    if Step::now().count() < MUTED_UNTIL[source.index()].load(Ordering::Relaxed) {
        return;
    }
    let points = if event.m_contactJacobian.is_null() {
        0
    } else {
        unsafe {
            hknpContactJacobianUtil::getNumContactPoints(
                u32::from(event.m_contactSolverType),
                event.m_contactJacobian,
            )
        }
    };
    let impulse_ns = contact_impulse(event.m_contactImpulses, points);
    if impulse_ns <= 0.0 {
        return;
    }
    if FIRST_EVENT.swap(false, Ordering::Relaxed) {
        // SAFETY: reads the calling thread's own id.
        let thread = unsafe { GetCurrentThreadId() };
        let game_thread = callback::registering_thread();
        if thread == game_thread {
            tracing::info!(
                thread,
                "hand bodies: the first contact event arrived on the game thread"
            );
        } else {
            tracing::warn!(
                thread,
                game_thread,
                "hand bodies: the first contact event arrived on another thread than the game's"
            );
        }
    }
    let other_body = event.m_bodyIds[usize::from(is_body_a)];
    if is_own_body(other_body) {
        return;
    }
    let (other_instance, other_object) = match unsafe { other.as_ref() } {
        Some(instance) => (other as usize, instance.m_GameObject as usize),
        None => (0, 0),
    };
    let (hand_position, hand_velocity) =
        MOTION.lock()[source.index()].unwrap_or((Vec3::ZERO, Vec3::ZERO));
    let mut queue = QUEUE.lock();
    if queue.len() >= QUEUE_CAPACITY {
        DROPPED.bump();
        return;
    }
    queue.push(Contact {
        hand: source.hand(),
        gun: matches!(source, Source::Gun(_)),
        impulse_ns,
        other_body,
        other_instance,
        other_object,
        hand_position,
        hand_velocity,
    });
}
