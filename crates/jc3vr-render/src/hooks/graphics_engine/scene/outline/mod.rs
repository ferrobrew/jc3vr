//! The engine's own outlines, put round the models the layers above name ([`jc3vr_view::outline`]).
//!
//! The draw-list build ([`ModelInstanceManager::ShowUpdate`]) adds an instance to the outline passes when
//! it is flagged, so the flag is the instance's only for the length of that call ([`prepare`]). The colour
//! and the thickness are read from the instance again when the frame is drawn, on another thread, so those
//! stay. An instance has its own back a few builds after its last outline, once no frame that draws one is
//! left ([`Ledger`]): its glint is drawn with the same two.
//!
//! No instance is ever reached through a remembered address. What is remembered of one is given back to it
//! when the engine next passes it, and only if it still holds what it was painted with, since the address
//! may be another's by then.
//!
//! The engine adds an outline to the scene before it exposes it, so a colour that suits a sunlit road is a
//! neon sign at night. The colours here are of the finished picture, and are divided by the exposure of
//! the last frame ([`applied_exposure`]).
//!
//! The outline is of what can be seen of the model, as the engine draws one behind something only under
//! another flag.
//!
//! One kind of render block that the engine cannot outline is given the program of another ([`prop`]).
//!
//! [`ModelInstanceManager::ShowUpdate`]: jc3gi::graphics_engine::model_instance::ModelInstanceManager::ShowUpdate

use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use jc3gi::graphics_engine::{
    model_instance::{ModelInstance, ModelInstanceFlags},
    render_block::RBIInfo,
};
use jc3vr_core::published::Stamp;
use jc3vr_view::outline::{self, ModelFilter, Outline};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::hooks::graphics_engine::post::tone_mapping::applied_exposure;

mod prop;

pub(super) fn hook_library() -> HookLibrary {
    prop::hook_library()
}

/// An instance flagged for an outline until this drops.
pub(super) struct Flagged(*mut ModelInstance);

impl Drop for Flagged {
    fn drop(&mut self) {
        // SAFETY: per the contract of `prepare`, which made it.
        unsafe { (*self.0).m_Flags.remove(ModelInstanceFlags::OUTLINE) };
    }
}

/// Outline `instance` for the frame its draw lists are built for, if it is to have one and the game gives
/// it none itself. Costs two loads for nearly every other instance.
///
/// # Safety
///
/// `instance` is null, or live and changed by this thread alone until the guard drops.
pub(super) unsafe fn prepare(instance: *mut ModelInstance) -> Option<Flagged> {
    let model = instance as usize;
    let outline = outline::of(model);
    if outline.is_none() && !LEDGER_FILTER.may_hold(model) {
        return None;
    }
    // SAFETY: per this function's contract.
    let live = unsafe { instance.as_mut() }?;
    let holds = Paint::of(&live.m_RBIInfo);
    let Some(outline) = outline else {
        let own = change_ledger(|ledger| ledger.built_plain(model, holds));
        if let Some(own) = own {
            paint(&mut live.m_RBIInfo, own);
        }
        return None;
    };
    let outlined = ModelInstanceFlags::OUTLINE | ModelInstanceFlags::OUTLINE_NO_DEPTH;
    if live.m_Flags.intersects(outlined) {
        return None;
    }
    let glow = Paint::exposed(&outline, applied_exposure().unwrap_or(1.0));
    change_ledger(|ledger| ledger.painted(model, holds, glow, Stamp::now()));
    paint(&mut live.m_RBIInfo, glow);
    live.m_Flags |= ModelInstanceFlags::OUTLINE;
    Some(Flagged(instance))
}

/// What an instance's outline is drawn with.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct Paint {
    colour: [u8; 4],
    thickness: u8,
}

impl Paint {
    fn of(info: &RBIInfo) -> Self {
        Self {
            colour: info.m_aColor[COLOUR],
            thickness: info.m_aColor[THICKNESS.0][THICKNESS.1],
        }
    }

    /// What shows as `outline` in a picture exposed by `exposure`, or the least the instance can hold of
    /// it: a faint one in the dark would otherwise round to none.
    fn exposed(outline: &Outline, exposure: f32) -> Self {
        let byte = |share: f32| (share.clamp(0.0, 1.0) * 255.0).round() as u8;
        let gain = RBIInfo::OUTLINE_GAIN * exposure.max(f32::EPSILON);
        let light = outline.colour.map(|light| light.max(0.0) / gain);
        let brightest = light.into_iter().fold(0.0, f32::max);
        let least = 1.0 / 255.0;
        let raised = if brightest > 0.0 && brightest < least {
            least / brightest
        } else {
            1.0
        };
        let [r, g, b] = light.map(|light| byte(light * raised));
        Self {
            colour: [r, g, b, u8::MAX],
            thickness: byte(outline.thickness),
        }
    }
}

/// Give the instance of `info` the colours `paint`, and have its constants written anew if they differ.
fn paint(info: &mut RBIInfo, paint: Paint) {
    if Paint::of(info) == paint {
        return;
    }
    info.m_aColor[COLOUR] = paint.colour;
    info.m_aColor[THICKNESS.0][THICKNESS.1] = paint.thickness;
    // SAFETY: the word is the live instance's, and the engine changes it atomically from any thread.
    unsafe { AtomicU32::from_ptr(&raw mut info.m_ConstantBufferUpdates) }
        .fetch_or(RBIInfo::CONSTANTS_DIRTY, Ordering::AcqRel);
}

/// Change the ledger of painted instances, and the filter that says which instances to look up in it.
fn change_ledger<T>(change: impl FnOnce(&mut Ledger) -> T) -> T {
    let mut ledger = LEDGER.lock();
    let changed = change(&mut ledger);
    LEDGER_FILTER.set(ledger.0.iter().map(|entry| entry.model));
    changed
}

/// One painted instance.
#[derive(Debug, Copy, Clone)]
struct Entry {
    model: usize,
    /// What the instance had of its own.
    own: Paint,
    /// What it was painted with last.
    paint: Paint,
    /// When it was painted last.
    at: Stamp,
    /// How many times its lists have been built without an outline since.
    plain_builds: u32,
}

/// The painted instances, and what each has to get back.
#[derive(Debug, Default)]
struct Ledger(Vec<Entry>);

impl Ledger {
    /// The instance at `model`, which holds `holds`, is painted `paint`.
    fn painted(&mut self, model: usize, holds: Paint, paint: Paint, now: Stamp) {
        if let Some(entry) = self.0.iter_mut().find(|entry| entry.model == model) {
            if holds != entry.paint {
                // The game has given it others since, or the address is another instance's.
                entry.own = holds;
            }
            entry.paint = paint;
            entry.at = now;
            entry.plain_builds = 0;
            return;
        }
        self.0
            .retain(|entry| now.saturating_duration_since(entry.at) < FORGET_AFTER);
        if self.0.len() == MAX_PAINTED {
            self.0.remove(0);
        }
        self.0.push(Entry {
            model,
            own: holds,
            paint,
            at: now,
            plain_builds: 0,
        });
    }

    /// What to give back to the instance at `model`, which holds `holds` and whose lists are built without
    /// an outline, once it is time. It is not remembered after.
    fn built_plain(&mut self, model: usize, holds: Paint) -> Option<Paint> {
        let index = self.0.iter().position(|entry| entry.model == model)?;
        let entry = &mut self.0[index];
        if holds != entry.paint {
            // As above: what it holds is its own.
            self.0.remove(index);
            return None;
        }
        entry.plain_builds += 1;
        (entry.plain_builds >= RESTORE_AFTER_BUILDS).then(|| self.0.remove(index).own)
    }
}

const COLOUR: usize = RBIInfo::OUTLINE_COLOR as usize;
/// The entry and the component of the colours that hold the thickness.
const THICKNESS: (usize, usize) = (
    RBIInfo::OUTLINE_THICKNESS_COLOR as usize,
    RBIInfo::OUTLINE_THICKNESS_COMPONENT as usize,
);
/// How many builds without an outline an instance keeps its paint for. The frame before may still be being
/// drawn, with its outline, during the first, and each extra view builds the lists of a frame once more.
const RESTORE_AFTER_BUILDS: u32 = 4;
/// How long an instance the engine no longer passes is remembered. It has most likely gone.
const FORGET_AFTER: Duration = Duration::from_secs(30);
/// How many painted instances are remembered: several times what two hands reach at once.
const MAX_PAINTED: usize = 64;

static LEDGER: Mutex<Ledger> = Mutex::new(Ledger(Vec::new()));
static LEDGER_FILTER: ModelFilter = ModelFilter::new();

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: Paint = Paint {
        colour: [1, 2, 3, 4],
        thickness: 5,
    };

    #[test]
    fn an_outline_is_as_bright_in_the_picture_at_any_exposure() {
        let outline = Outline {
            model: 0,
            colour: [0.6, 0.3, 0.0],
            thickness: 0.2,
        };
        let shown = |exposure: f32| {
            let paint = Paint::exposed(&outline, exposure);
            assert_eq!(paint.thickness, 51);
            paint
                .colour
                .map(|byte| f32::from(byte) / 255.0 * RBIInfo::OUTLINE_GAIN * exposure)
        };
        for exposure in [0.25, 2.5] {
            let [r, g, b, _] = shown(exposure);
            assert!((r - 0.6).abs() < 0.02, "{r} at {exposure}");
            assert!((g - 0.3).abs() < 0.02, "{g} at {exposure}");
            assert_eq!(b, 0.0);
        }
    }

    #[test]
    fn an_outline_is_no_brighter_than_the_instance_can_hold() {
        let outline = Outline {
            model: 0,
            colour: [1.0, -1.0, 1.0],
            thickness: 2.0,
        };
        let paint = Paint::exposed(&outline, 0.0);
        assert_eq!(paint.colour, [255, 0, 255, 255]);
        assert_eq!(paint.thickness, 255);
    }

    #[test]
    fn a_faint_outline_in_the_dark_is_still_there_in_its_colour() {
        let outline = Outline {
            model: 0,
            colour: [0.02, 0.045, 0.0],
            thickness: 0.2,
        };
        assert_eq!(Paint::exposed(&outline, 20.0).colour, [0, 1, 0, 255]);
        let dark = Outline {
            colour: [0.0; 3],
            ..outline
        };
        assert_eq!(Paint::exposed(&dark, 20.0).colour, [0, 0, 0, 255]);
    }

    const GLOW: Paint = Paint {
        colour: [255; 4],
        thickness: 255,
    };

    /// How many builds without an outline it takes for the instance to get something back, and what.
    fn restored(ledger: &mut Ledger, model: usize, holds: Paint) -> Option<(u32, Paint)> {
        (1..=2 * RESTORE_AFTER_BUILDS)
            .find_map(|build| ledger.built_plain(model, holds).map(|own| (build, own)))
    }

    #[test]
    fn a_painted_instance_gets_what_it_had_back_once_no_frame_draws_its_outline() {
        let mut ledger = Ledger::default();
        let now = Stamp::now();
        ledger.painted(0x100, OWN, GLOW, now);
        ledger.painted(0x100, GLOW, GLOW, now);
        assert_eq!(ledger.built_plain(0x100, GLOW), None);
        // An outline again starts the count again.
        ledger.painted(0x100, GLOW, GLOW, now);
        let after = Some((RESTORE_AFTER_BUILDS, OWN));
        assert_eq!(restored(&mut ledger, 0x100, GLOW), after);
        assert!(ledger.0.is_empty());
    }

    #[test]
    fn what_the_game_or_another_instance_holds_meanwhile_is_left_alone() {
        let new = Paint {
            thickness: 9,
            ..OWN
        };
        let mut ledger = Ledger::default();
        let now = Stamp::now();
        ledger.painted(0x100, OWN, GLOW, now);
        assert_eq!(restored(&mut ledger, 0x100, new), None);
        assert!(ledger.0.is_empty());
        ledger.painted(0x100, OWN, GLOW, now);
        ledger.painted(0x100, new, GLOW, now);
        let after = Some((RESTORE_AFTER_BUILDS, new));
        assert_eq!(restored(&mut ledger, 0x100, GLOW), after);
    }

    #[test]
    fn instances_that_have_gone_are_forgotten() {
        let mut ledger = Ledger::default();
        let now = Stamp::now();
        for model in 1..=2 * MAX_PAINTED {
            ledger.painted(model, OWN, GLOW, now);
        }
        assert_eq!(ledger.0.len(), MAX_PAINTED);
        ledger.painted(0x1000, OWN, GLOW, now + FORGET_AFTER);
        assert_eq!(ledger.0.len(), 1);
    }
}
