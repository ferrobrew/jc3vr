//! An extra view's draw lists: each pass's own list, less the models the view leaves out and the ones
//! its camera cannot see.
//!
//! The lists hold what the eyes see, in an order that serves any camera near theirs. For one pass's
//! walk the pass is pointed at a shorter copy, and at its own list again after, so nothing the
//! engine keeps is changed. An entry is dropped only for a known reason: whatever has no usable bounds
//! is drawn, and so is a batch of hardware instances, whose one entry stands for them all.

use std::{cell::RefCell, mem::offset_of};

use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::AnimatedModel,
    graphics_engine::{
        graphics_engine::RenderContext,
        model_instance::{AABox, ModelInstance},
        render_block::RBIInfo as BlockInfo,
        render_engine::RenderPassId,
        render_pass::{RBILists, RenderInstance, RenderPass},
    },
    types::math::{Matrix4, Vector3},
};
use jc3vr_view::{hooks::graphics_engine::player_draw::player_draw, views::Exclude};

use crate::views::cone::{PlacedBox, ViewCone};

/// What decides the entries a view keeps.
#[derive(Clone, Copy)]
pub(super) struct Filter {
    pub(super) cone: ViewCone,
    pub(super) exclude: Exclude,
    /// How far beyond its box a model may reach, metres.
    pub(super) bounds_margin_m: f32,
}

/// What a pass's list held for a view, and what of it was drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PassCount {
    pub(super) pass: i16,
    /// The entries in the pass's own list.
    pub(super) entries: u32,
    /// The ones whose bounds touch the view's field.
    pub(super) inside: u32,
    /// The ones without bounds to test.
    pub(super) unbounded: u32,
    /// The ones left out as the player's or by the client.
    pub(super) excluded: u32,
    pub(super) drawn: u32,
}

/// Filter this thread's walk with `filter` until the returned guard drops, or draw the lists whole
/// for `None`, counting either way.
#[must_use = "the filter ends when the guard is dropped"]
pub(super) fn begin(filter: Option<Filter>) -> Filtering {
    WALK.with_borrow_mut(|walk| {
        walk.filter = filter;
        walk.counts.clear();
    });
    Filtering(())
}

/// The scope [`begin`] opens.
pub(super) struct Filtering(());

impl Filtering {
    /// What each pass drawn so far held, in order.
    pub(super) fn counts(&self) -> Vec<PassCount> {
        WALK.with_borrow(|walk| walk.counts.clone())
    }
}

impl Drop for Filtering {
    fn drop(&mut self) {
        WALK.with_borrow_mut(|walk| walk.filter = None);
    }
}

/// Run `walk`, the engine's walk of `pass`'s draw list, over what the view keeps of the list.
///
/// # Safety
///
/// `pass` and `rc` are the live pass and render context `walk` draws, on the draw thread, once
/// nothing sorts the list any more.
pub(super) unsafe fn walk_filtered<R>(
    pass: *mut RenderPass,
    rc: *const RenderContext,
    walk: impl FnOnce() -> R,
) -> R {
    // SAFETY: per this function's contract.
    let Some((live, context)) = (unsafe { pass.as_mut().zip(rc.as_ref()) }) else {
        return walk();
    };
    let own = live.m_CurrentDrawList;
    // SAFETY: a pass's draw list is its own for the process, and complete before a dispatch draws it.
    let Some(list) = (unsafe { own.as_ref() }) else {
        return walk();
    };
    let entries = if list.m_List.is_null() {
        &[]
    } else {
        // SAFETY: the engine draws exactly this prefix of the list.
        unsafe {
            std::slice::from_raw_parts(
                list.m_List,
                list.m_NumElements.min(u32::from(list.m_ListSize)) as usize,
            )
        }
    };
    let (filter, mut kept) =
        WALK.with_borrow_mut(|walk| (walk.filter, std::mem::take(&mut walk.kept)));
    let mut count = PassCount {
        pass: live.m_Index,
        entries: entries.len() as u32,
        ..PassCount::default()
    };
    kept.clear();
    let models = draws_models(live.m_Index);
    match filter {
        Some(filter) => {
            for entry in entries {
                // SAFETY: the list's entries point at live blocks and infos until the next rotation.
                let verdict = unsafe { judge(&filter, entry, context.m_RenderFrameIndex, models) };
                match verdict {
                    Verdict::Excluded => count.excluded += 1,
                    Verdict::Outside => continue,
                    Verdict::Inside => count.inside += 1,
                    Verdict::Unbounded => count.unbounded += 1,
                }
                if verdict != Verdict::Excluded {
                    kept.push(*entry);
                }
            }
            count.drawn = kept.len() as u32;
        }
        None => count.drawn = count.entries,
    }
    let result = if count.drawn == count.entries {
        walk()
    } else {
        // SAFETY: the list head is plain data; the copy differs only in the entries it points at.
        let mut shorter = unsafe { std::ptr::read(list) };
        shorter.m_List = kept.as_mut_ptr();
        shorter.m_NumElements = count.drawn;
        live.m_CurrentDrawList = &raw mut shorter;
        let _own = OwnList { pass, own };
        walk()
    };
    WALK.with_borrow_mut(|walk| {
        walk.kept = kept;
        if count.entries > 0 {
            walk.counts.push(count);
        }
    });
    result
}

/// Points a pass back at its own draw list when dropped.
struct OwnList {
    pass: *mut RenderPass,
    own: *mut RBILists,
}

impl Drop for OwnList {
    fn drop(&mut self) {
        // SAFETY: the pass is live for the walk that holds this guard.
        if let Some(pass) = unsafe { self.pass.as_mut() } {
            pass.m_CurrentDrawList = self.own;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Excluded,
    Outside,
    Inside,
    Unbounded,
}

/// # Safety
///
/// `entry` is a live entry of a draw list being drawn, and `frame` the slot of its transforms. `model`
/// must be set only for a pass whose entries are model instances' blocks ([`draws_models`]).
unsafe fn judge(filter: &Filter, entry: &RenderInstance, frame: u32, model: bool) -> Verdict {
    let info = entry.m_Info as usize;
    if (filter.exclude.player && player_draw(info).is_some())
        || filter.exclude.model.is_some_and(|excluded| excluded(info))
    {
        return Verdict::Excluded;
    }
    // SAFETY: per this function's contract.
    let bounds = unsafe {
        placed_box(entry, frame, filter.bounds_margin_m).or_else(|| {
            model
                .then(|| instance_box(entry, frame, filter.bounds_margin_m))
                .flatten()
        })
    };
    match bounds {
        None => Verdict::Unbounded,
        Some(bounds) if filter.cone.touches(&bounds) => Verdict::Inside,
        Some(_) => Verdict::Outside,
    }
}

/// The block's box placed by its info's transform, which is how the engine places it to test it
/// against the eyes' view.
///
/// # Safety
///
/// As for [`judge`].
unsafe fn placed_box(entry: &RenderInstance, frame: u32, margin: f32) -> Option<PlacedBox> {
    let (mut min, mut max) = (Vector3::default(), Vector3::default());
    let mut world = Matrix4::default();
    // SAFETY: per this function's contract; the out-pointers are live locals.
    unsafe {
        if !entry
            .m_RenderBlock
            .as_mut()?
            .GetBoundingBox(&mut min, &mut max)
        {
            return None;
        }
        entry
            .m_Info
            .cast::<BlockInfo>()
            .as_ref()?
            .GetMatrix(&mut world, frame as i32);
    }
    PlacedBox::new(Vec3::from(min), Vec3::from(max), Mat4::from(world), margin)
}

/// The box of the model instance the entry's info is part of. The characters', the cars', and the
/// windows' blocks have none of their own.
///
/// `None` also for an info that is not a model instance's, which a batch of hardware instances and the
/// odd effect have among the models: what stands where the instance's box would is then either unset or
/// nowhere near where the info places the block. Such an info can start its allocation, so an instance
/// whose box would lie on the page before the info's is not read: the few models that is true of are
/// drawn.
///
/// # Safety
///
/// As for [`judge`], in a pass that draws models.
unsafe fn instance_box(entry: &RenderInstance, frame: u32, margin: f32) -> Option<PlacedBox> {
    let mut world = Matrix4::default();
    let info_at = entry.m_Info as usize;
    let instance_at = info_at.wrapping_sub(AnimatedModel::MODEL_INSTANCE_RBI_INFO_OFFSET as usize);
    let box_at = instance_at.wrapping_add(offset_of!(ModelInstance, m_BoundingBox));
    if box_at / PAGE_BYTES != info_at / PAGE_BYTES {
        return None;
    }
    // SAFETY: per this function's contract; the box lies on the page of the info, which is live.
    let bounds = unsafe {
        let info = entry.m_Info.cast::<BlockInfo>().as_ref()?;
        info.GetMatrix(&mut world, frame as i32);
        (box_at as *const AABox).read()
    };
    PlacedBox::around(
        Vec3::from(bounds.min),
        Vec3::from(bounds.max),
        Mat4::from(world).w_axis.truncate(),
        margin,
    )
}

/// The size of a page, the unit memory is readable in.
const PAGE_BYTES: usize = 4096;

/// Whether `pass` draws the blocks of model instances.
fn draws_models(pass: i16) -> bool {
    MODEL_PASSES.iter().any(|&id| id as i16 == pass)
}

const MODEL_PASSES: [RenderPassId; 6] = [
    RenderPassId::RP_Z_COARSE_PASS,
    RenderPassId::RP_Z_PASS,
    RenderPassId::RP_MODELS_DYNAMIC,
    RenderPassId::RP_MODELS_STATIC,
    RenderPassId::RP_MODELS_TRANSPARENT,
    RenderPassId::RP_MODELS_REFRACT,
];

struct Walk {
    filter: Option<Filter>,
    /// The shorter list of the pass being drawn, kept for its allocation.
    kept: Vec<RenderInstance>,
    counts: Vec<PassCount>,
}

thread_local! {
    static WALK: RefCell<Walk> = const {
        RefCell::new(Walk {
            filter: None,
            kept: Vec::new(),
            counts: Vec::new(),
        })
    };
}
