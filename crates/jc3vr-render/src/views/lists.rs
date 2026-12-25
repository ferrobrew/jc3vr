//! An extra view's draw lists: for the passes that draw models the ones the view found itself
//! ([`crate::views::own`]) with what the eyes' lists hold besides, for the rest the eyes', and all of them
//! less the models the view leaves out and the ones its camera cannot see.
//!
//! The eyes' lists hold what the eyes see. For one pass's draw the pass is pointed at another list, and
//! at its own again after, so nothing the engine keeps is changed. This takes two steps: [`draw_pass`]
//! puts the view's models in before the pass looks whether it has anything to draw, and [`walk_filtered`]
//! drops entries as it walks them. An entry is dropped only for a known reason: whatever has no usable
//! bounds is drawn, and so is a batch of hardware instances, whose one entry stands for them all, unless
//! the view has the models themselves.
//!
//! The engine sorts a list once, for the eyes, before the draw task reads it. A list with models of the
//! view's own is marked unsorted for the draw, and the engine sorts it for the view's camera.

use std::{
    cell::RefCell,
    mem::offset_of,
    time::{Duration, Instant},
};

use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::AnimatedModel,
    graphics_engine::{
        graphics_engine::RenderContext,
        model_instance::{AABox, ModelInstance},
        render_block::RBIInfo as BlockInfo,
        render_engine::RenderPassId,
        render_pass::{RBILists, RenderInstance, RenderPass, RenderPassSortState},
    },
    types::math::{Matrix4, Vector3},
};
use jc3vr_view::{hooks::graphics_engine::player_draw::player_draw, views::Exclude};
use parking_lot::MutexGuard;

use crate::views::{
    cone::{PlacedBox, ViewCone},
    own::{ModelSet, is_batch, takes_models},
};

/// What decides the entries a view keeps.
#[derive(Clone, Copy)]
pub(super) struct Filter {
    pub(super) cone: ViewCone,
    pub(super) exclude: Exclude,
    /// How far beyond its box a model may reach, metres.
    pub(super) bounds_margin_m: f32,
    /// The closed space the view's camera is in, whose walls hide the rest.
    pub(super) space: Option<Space>,
}

/// A closed space as the models in it are told by it.
#[derive(Clone, Copy)]
pub(super) struct Space {
    pub(super) bounds: PlacedBox,
    /// Whether the client draws the walls itself, so that only the player's own models are in there.
    pub(super) own_walls: bool,
}

impl Space {
    /// Whether the model drawn with `info`, which is not the player's, is in the space, where `bounds` tells
    /// how far it reaches. A batch of hardware instances stands for copies all over the scene.
    ///
    /// # Safety
    ///
    /// `info` is the render info of a live entry of a draw list being drawn.
    pub(super) unsafe fn has(
        &self,
        info: usize,
        bounds: impl FnOnce() -> Option<PlacedBox>,
    ) -> bool {
        !self.own_walls
            // SAFETY: per this function's contract.
            && !unsafe { is_batch(info) }
            && bounds().is_none_or(|bounds| self.bounds.meets(&bounds))
    }
}

/// What a pass's list held for a view, and what of it was drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PassCount {
    pub(super) pass: i16,
    /// The entries in the list the pass was drawn from: its own, or the one the view's models are in.
    pub(super) entries: u32,
    /// The ones whose bounds touch the view's field.
    pub(super) inside: u32,
    /// The ones without bounds to test.
    pub(super) unbounded: u32,
    /// The ones left out as the player's or by the client.
    pub(super) excluded: u32,
    pub(super) drawn: u32,
}

/// The view's own models, held for its walk.
pub(super) type OwnModels = MutexGuard<'static, Option<ModelSet>>;

/// Draw this thread's walk with `own`, the models the view found itself, in place of the eyes', and
/// filter it with `filter`, until the returned guard drops. Without a filter the lists are drawn whole,
/// and without models of its own the view draws the eyes'. The walk is counted either way.
#[must_use = "the filter ends when the guard is dropped"]
pub(super) fn begin(filter: Option<Filter>, own: Option<OwnModels>) -> Filtering {
    WALK.with_borrow_mut(|walk| {
        walk.filter = filter;
        walk.own = own;
        walk.elapsed = Duration::ZERO;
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

    /// The time spent on the lists so far, without the draws themselves.
    pub(super) fn elapsed(&self) -> Duration {
        WALK.with_borrow(|walk| walk.elapsed)
    }
}

impl Drop for Filtering {
    fn drop(&mut self) {
        WALK.with_borrow_mut(|walk| {
            walk.filter = None;
            walk.own = None;
        });
    }
}

/// Run `draw`, the engine's draw of `pass`, with the view's own models in the pass's list in place of the
/// eyes'. What the eyes' list holds besides them, which the engine adds without its cull, stays.
///
/// # Safety
///
/// `pass` is the live pass `draw` draws, on the draw thread, once nothing sorts its list any more.
pub(super) unsafe fn draw_pass<R>(pass: *mut RenderPass, draw: impl FnOnce() -> R) -> R {
    // SAFETY: per this function's contract.
    let Some(live) = (unsafe { pass.as_mut() }) else {
        return draw();
    };
    // SAFETY: a pass's draw list is its own for the process, and complete before a dispatch draws it.
    let Some(list) = (unsafe { live.m_CurrentDrawList.as_ref() }) else {
        return draw();
    };
    let merged = WALK.with_borrow_mut(|walk| {
        let own = walk.own.as_ref()?.as_ref()?;
        takes_models(live.m_Index).then(|| {
            let started = Instant::now();
            let mut merged = std::mem::take(&mut walk.merged);
            merged.clear();
            merged.extend_from_slice(own.entries(live.m_Index));
            walk.own_entries = merged.len();
            // SAFETY: the engine draws exactly this prefix of the list, and is up.
            unsafe {
                merged.extend(
                    entries_of(list)
                        .iter()
                        .filter(|entry| !own.replaces(entry.m_Info as usize)),
                );
            }
            merged.truncate(usize::from(u16::MAX));
            walk.elapsed += started.elapsed();
            merged
        })
    });
    let Some(mut merged) = merged else {
        return draw();
    };
    // SAFETY: the list head is plain data; the copy differs only in the entries it points at.
    let mut head = unsafe { std::ptr::read(list) };
    head.m_List = merged.as_mut_ptr();
    head.m_ListSize = merged.len() as u16;
    head.m_NumElements = merged.len() as u32;
    let result = {
        let _own = OwnList {
            pass,
            own: live.m_CurrentDrawList,
            sorted: live
                .m_SortStateFlags
                .contains(RenderPassSortState::m_Sorted),
        };
        live.m_CurrentDrawList = &raw mut head;
        live.m_SortStateFlags.remove(RenderPassSortState::m_Sorted);
        draw()
    };
    WALK.with_borrow_mut(|walk| {
        walk.merged = merged;
        walk.own_entries = 0;
    });
    result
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
    // SAFETY: a pass's draw list is its own for the process, and complete before a dispatch draws it.
    let Some(list) = (unsafe { live.m_CurrentDrawList.as_ref() }) else {
        return walk();
    };
    // SAFETY: the engine draws exactly this prefix of the list.
    let entries = unsafe { entries_of(list) };
    let started = Instant::now();
    let (filter, own_entries, mut kept) = WALK.with_borrow_mut(|walk| {
        (
            walk.filter,
            walk.own_entries,
            std::mem::take(&mut walk.kept),
        )
    });
    let mut count = PassCount {
        pass: live.m_Index,
        entries: entries.len() as u32,
        ..PassCount::default()
    };
    kept.clear();
    let models = draws_models(live.m_Index);
    match filter {
        Some(filter) => {
            for (index, entry) in entries.iter().enumerate() {
                let placed = if index < own_entries {
                    Placed::Own
                } else {
                    Placed::Eyes {
                        frame: context.m_RenderFrameIndex,
                        model: models,
                    }
                };
                // SAFETY: the list's entries point at live blocks and infos until the next rotation, and
                // `draw_pass` puts the view's own first.
                let verdict = unsafe { judge(&filter, entry, placed) };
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
    let elapsed = started.elapsed();
    let result = if count.drawn == count.entries {
        walk()
    } else {
        // SAFETY: `list` is the pass's own, and `kept` lives past the walk.
        unsafe { walk_shorter(pass, list, &mut kept, walk) }
    };
    WALK.with_borrow_mut(|walk| {
        walk.kept = kept;
        walk.elapsed += elapsed;
        if count.entries > 0 {
            walk.counts.push(count);
        }
    });
    result
}

/// Run `walk`, the engine's walk of `pass`'s draw list for the eyes, over the entries `keep` takes, which
/// is asked with the slot of their transforms.
///
/// # Safety
///
/// As for [`walk_filtered`].
pub(super) unsafe fn walk_kept<R>(
    pass: *mut RenderPass,
    rc: *const RenderContext,
    keep: impl Fn(&RenderInstance, u32) -> bool,
    walk: impl FnOnce() -> R,
) -> R {
    // SAFETY: per this function's contract; a pass's draw list is its own for the process.
    let Some((live, context)) = (unsafe { pass.as_mut().zip(rc.as_ref()) }) else {
        return walk();
    };
    // SAFETY: as above.
    let Some(list) = (unsafe { live.m_CurrentDrawList.as_ref() }) else {
        return walk();
    };
    let mut kept = WALK.with_borrow_mut(|walk| std::mem::take(&mut walk.kept));
    kept.clear();
    // SAFETY: the engine draws exactly this prefix of the list.
    let entries = unsafe { entries_of(list) };
    let frame = context.m_RenderFrameIndex;
    kept.extend(entries.iter().filter(|entry| keep(entry, frame)));
    // SAFETY: `list` is the pass's own, and `kept` lives past the walk.
    let result = unsafe { walk_shorter(pass, list, &mut kept, walk) };
    WALK.with_borrow_mut(|walk| walk.kept = kept);
    result
}

/// Run `walk` with `pass` pointed at the entries `kept` of `list`, its own.
///
/// # Safety
///
/// `pass` is the live pass `walk` draws, on the draw thread.
unsafe fn walk_shorter<R>(
    pass: *mut RenderPass,
    list: &RBILists,
    kept: &mut [RenderInstance],
    walk: impl FnOnce() -> R,
) -> R {
    // SAFETY: per this function's contract; the list head is plain data, and the copy differs only in the
    // entries it points at.
    unsafe {
        let mut shorter = std::ptr::read(list);
        shorter.m_List = kept.as_mut_ptr();
        shorter.m_NumElements = kept.len() as u32;
        let _own = OwnList {
            pass,
            own: (*pass).m_CurrentDrawList,
            sorted: (*pass)
                .m_SortStateFlags
                .contains(RenderPassSortState::m_Sorted),
        };
        (*pass).m_CurrentDrawList = &raw mut shorter;
        walk()
    }
}

/// Where an entry of a pass that draws models reaches, as far as its block or its model tells.
///
/// # Safety
///
/// `entry` is a live entry of a draw list being drawn, whose transforms are in the slot `frame`.
pub(super) unsafe fn bounds(entry: &RenderInstance, frame: u32, margin: f32) -> Option<PlacedBox> {
    // SAFETY: per this function's contract.
    unsafe { placed_box(entry, frame, margin).or_else(|| instance_box(entry, frame, margin)) }
}

/// The entries of `list` the engine draws.
///
/// # Safety
///
/// `list` is a live list, complete and not written to while the slice is used.
unsafe fn entries_of(list: &RBILists) -> &[RenderInstance] {
    if list.m_List.is_null() {
        return &[];
    }
    let count = list.m_NumElements.min(u32::from(list.m_ListSize));
    // SAFETY: per this function's contract.
    unsafe { std::slice::from_raw_parts(list.m_List, count as usize) }
}

/// Points a pass back at its own draw list when dropped, with the mark of whether that is sorted.
struct OwnList {
    pass: *mut RenderPass,
    own: *mut RBILists,
    sorted: bool,
}

impl Drop for OwnList {
    fn drop(&mut self) {
        // SAFETY: the pass is live for the walk that holds this guard.
        if let Some(pass) = unsafe { self.pass.as_mut() } {
            pass.m_CurrentDrawList = self.own;
            pass.m_SortStateFlags
                .set(RenderPassSortState::m_Sorted, self.sorted);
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

/// Where an entry comes from, which says how its bounds are found.
#[derive(Clone, Copy)]
enum Placed {
    /// The view's own build, which adds only model instances' blocks, and tested each block.
    Own,
    /// The eyes' lists.
    Eyes {
        /// The slot of its transforms.
        frame: u32,
        /// Whether it may be a model instance's block, by its pass ([`draws_models`]).
        model: bool,
    },
}

/// # Safety
///
/// `entry` is a live entry of a draw list being drawn, from where `placed` says.
unsafe fn judge(filter: &Filter, entry: &RenderInstance, placed: Placed) -> Verdict {
    let info = entry.m_Info as usize;
    if (filter.exclude.player && player_draw(info).is_some())
        || filter.exclude.model.is_some_and(|excluded| excluded(info))
    {
        return Verdict::Excluded;
    }
    let margin = filter.bounds_margin_m;
    // SAFETY: per this function's contract; an instance's info is a member of it.
    let bounds = unsafe {
        match placed {
            Placed::Own => {
                let instance = info - offset_of!(ModelInstance, m_RBIInfo);
                let bounds = (*(instance as *const ModelInstance)).m_BoundingBox;
                Some(PlacedBox::of_model(
                    Vec3::from(bounds.min),
                    Vec3::from(bounds.max),
                    margin,
                ))
            }
            Placed::Eyes { frame, model } => placed_box(entry, frame, margin)
                .or_else(|| model.then(|| instance_box(entry, frame, margin)).flatten()),
        }
    };
    // SAFETY: per this function's contract.
    let hidden = filter
        .space
        .is_some_and(|space| unsafe { player_draw(info).is_none() && !space.has(info, || bounds) });
    match bounds {
        _ if hidden => Verdict::Outside,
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
    /// The models the view found itself.
    own: Option<OwnModels>,
    /// The pass's list with those in it, kept for its allocation, and how many at its start are the
    /// view's own while the pass is drawn.
    merged: Vec<RenderInstance>,
    own_entries: usize,
    /// The shorter list of the pass being drawn, kept for its allocation.
    kept: Vec<RenderInstance>,
    counts: Vec<PassCount>,
    /// The time spent on the lists.
    elapsed: Duration,
}

thread_local! {
    static WALK: RefCell<Walk> = const {
        RefCell::new(Walk {
            filter: None,
            own: None,
            merged: Vec::new(),
            own_entries: 0,
            kept: Vec::new(),
            counts: Vec::new(),
            elapsed: Duration::ZERO,
        })
    };
}
