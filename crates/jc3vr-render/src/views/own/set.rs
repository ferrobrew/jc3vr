//! The draw lists of a view's own models, and the passes that stand in for the engine's while they are
//! filled.
//!
//! The engine adds an entry to a pass's current list and reads nothing else of the pass but the opaque
//! one's index, so a pass that is all zeroes but for those two collects the entries of whatever is
//! added to it. That it is not the engine's own pass also keeps its blocks out of the eyes' hardware
//! instancing, which goes by the pass's address.

use jc3gi::graphics_engine::{
    model_instance::{
        AddToRenderContext, InstanceBlockMI, ModelInstanceManager, get_instance_blocks,
    },
    render_engine::{RenderEngine, RenderPassId},
    render_pass::{RBILists, RenderInstance, RenderPass},
};

use crate::views::own::seen::Seen;

/// The passes a view's own models are added to.
#[derive(Clone, Copy, Debug)]
pub(super) enum OwnPass {
    CoarseZ,
    Z,
    RoadJunction,
    RoadJunctionOpaque,
    Static,
    Dynamic,
    Refract,
    Transparent,
}

const OWN_PASSES: usize = OwnPass::Transparent as usize + 1;

/// How many entries each list holds. No block is added to a pass twice, so a set takes this many blocks
/// ([`ModelSet::CAPACITY`]) without any list overflowing, which would spill into the eyes' lists.
const LIST_CAPACITY: u16 = 16384;

/// The models one view shows on one frame, as the entries of each pass.
pub(crate) struct ModelSet {
    /// Which build filled the set.
    pub(super) id: u64,
    lists: [PassList; OWN_PASSES],
    /// The render infos of the models that have entries, sorted.
    infos: Vec<usize>,
    /// The models the eyes' lists were given, or `None` when they were too many to note.
    seen: Option<&'static Seen>,
}

// SAFETY: the pointers are the engine's, which the game thread writes and the draw thread reads one
// after the other; the lock around the set holds them apart.
unsafe impl Send for ModelSet {}

impl ModelSet {
    /// How many blocks a set takes.
    pub(super) const CAPACITY: u32 = LIST_CAPACITY as u32;

    pub(super) fn new() -> Self {
        Self {
            id: 0,
            lists: std::array::from_fn(|_| PassList::new()),
            infos: Vec::new(),
            seen: None,
        }
    }

    /// Empty the set and stand its passes in for the live ones.
    ///
    /// # Safety
    ///
    /// `renderer` and `manager` are the live singletons, whose passes last for the process.
    pub(super) unsafe fn begin(
        &mut self,
        id: u64,
        renderer: &RenderEngine,
        manager: &ModelInstanceManager,
    ) {
        self.id = id;
        self.infos.clear();
        let live = [
            renderer.m_CoarseZPass,
            renderer.m_ZPass,
            renderer.m_RoadJunctionPass,
            renderer.m_RoadJunctionOpaquePass,
            manager.StaticModelOpaquePass,
            manager.DynamicModelOpaquePass,
            manager.ModelRefractPass,
            manager.ModelTransparentPass,
        ];
        for (list, live) in self.lists.iter_mut().zip(live) {
            // SAFETY: per this function's contract.
            let index =
                unsafe { live.as_ref() }.map_or(RenderPassId::RP_NONE as i16, |pass| pass.m_Index);
            list.begin(index);
        }
    }

    /// The context that adds a model to the set, for the static or the dynamic world. The depth
    /// pre-pass and the camera are the caller's to set.
    pub(super) fn context(&mut self, dynamic: bool) -> AddToRenderContext {
        let opaque = if dynamic {
            OwnPass::Dynamic
        } else {
            OwnPass::Static
        };
        AddToRenderContext {
            m_CoarseZPass: self.stand_in(OwnPass::CoarseZ),
            m_ZPass: std::ptr::null_mut(),
            // A view keeps no history, so it has no use for the velocities.
            m_VelocityPass: std::ptr::null_mut(),
            m_RoadJunction: self.stand_in(OwnPass::RoadJunction),
            m_RoadJunctionOpaque: self.stand_in(OwnPass::RoadJunctionOpaque),
            m_OpaquePass: self.stand_in(opaque),
            m_RefractPass: self.stand_in(OwnPass::Refract),
            m_TransparentPass: self.stand_in(OwnPass::Transparent),
            m_Camera: std::ptr::null(),
        }
    }

    pub(super) fn stand_in(&mut self, pass: OwnPass) -> *mut RenderPass {
        self.lists[pass as usize].pass
    }

    /// Note which models the set has entries of, once they are all in, and `seen`, the ones the eyes' lists
    /// have.
    pub(super) fn finish(&mut self, seen: Option<&'static Seen>) {
        self.seen = seen;
        let Self { lists, infos, .. } = self;
        infos.extend(
            lists
                .iter()
                .flat_map(|list| list.entries())
                .map(|entry| entry.m_Info as usize),
        );
        infos.sort_unstable();
        infos.dedup();
    }

    /// The render infos of the models that have entries.
    pub(super) fn infos(&self) -> &[usize] {
        &self.infos
    }

    /// The entries of the pass whose index is `pass`.
    pub(crate) fn entries(&self, pass: i16) -> &[RenderInstance] {
        self.lists
            .iter()
            .find(|list| list.index() == pass)
            .map_or(&[], PassList::entries)
    }

    /// Whether the set stands in for the eyes' entry with `info`: it is of a model the eyes' cull found,
    /// which the view has entries of, at its own level of detail, if it sees it; or it is a batch the
    /// engine built of such models. Where the eyes' models are not known, only the ones the view has
    /// entries of are told.
    ///
    /// # Safety
    ///
    /// The engine is up.
    pub(crate) unsafe fn replaces(&self, info: usize) -> bool {
        let found = match self.seen {
            Some(seen) => seen.contains(info),
            None => self.infos.binary_search(&info).is_ok(),
        };
        // SAFETY: per this function's contract.
        found || unsafe { is_batch(info) }
    }
}

/// Whether `pass` draws models from the lists the engine builds with the cull, which a [`ModelSet`]
/// replaces entries of. Two passes have none of their own: the velocities, and the vehicles the damage
/// effect leaves out, which a view draws with the other dynamic models.
pub(crate) fn takes_models(pass: i16) -> bool {
    TAKES_MODELS.iter().any(|&id| id as i16 == pass)
}

const TAKES_MODELS: [RenderPassId; 10] = [
    RenderPassId::RP_Z_COARSE_PASS,
    RenderPassId::RP_Z_PASS,
    RenderPassId::RP_Z_AND_VELOCITY_PASS,
    RenderPassId::RP_MODELS_DYNAMIC,
    RenderPassId::RP_MODELS_DYNAMIC_MASK_DAMAGE_POST_EFFECT,
    RenderPassId::RP_MODELS_STATIC,
    RenderPassId::RP_ROAD_JUNCTION,
    RenderPassId::RP_ROAD_JUNCTION_OPAQUE,
    RenderPassId::RP_MODELS_TRANSPARENT,
    RenderPassId::RP_MODELS_REFRACT,
];

/// Whether `info` is a batch of hardware instances.
///
/// # Safety
///
/// The engine is up.
pub(crate) unsafe fn is_batch(info: usize) -> bool {
    // SAFETY: per this function's contract; the arrays are made once, at startup.
    let blocks = unsafe { get_instance_blocks() };
    let bytes = size_of::<InstanceBlockMI>() * InstanceBlockMI::MAX_BATCHES as usize;
    blocks
        .iter()
        .any(|&block| !block.is_null() && (block as usize..block as usize + bytes).contains(&info))
}

/// One pass's entries, and the pass that collects them. The three point at one another and the engine
/// writes through them, so they are held by address.
struct PassList {
    pass: *mut RenderPass,
    list: *mut RBILists,
    entries: *mut [RenderInstance],
}

impl PassList {
    fn new() -> Self {
        // SAFETY: a pass, a list head, and an entry are plain data that zeroes are a value of: null
        // pointers, clear flags, and the first sort method.
        let (mut pass, mut list, mut entries) = unsafe {
            (
                Box::<RenderPass>::new_zeroed().assume_init(),
                Box::<RBILists>::new_zeroed().assume_init(),
                Box::<[RenderInstance]>::new_zeroed_slice(usize::from(LIST_CAPACITY)).assume_init(),
            )
        };
        list.m_List = entries.as_mut_ptr();
        list.m_ListSize = LIST_CAPACITY;
        let list = Box::into_raw(list);
        pass.m_CurrentAddList = list;
        Self {
            pass: Box::into_raw(pass),
            list,
            entries: Box::into_raw(entries),
        }
    }

    fn begin(&mut self, index: i16) {
        // SAFETY: the set owns both, and no cull is adding to it between builds.
        unsafe {
            (*self.pass).m_Index = index;
            (*self.list).m_NumElements = 0;
        }
    }

    fn index(&self) -> i16 {
        // SAFETY: the set owns the pass.
        unsafe { (*self.pass).m_Index }
    }

    fn entries(&self) -> &[RenderInstance] {
        // SAFETY: the set owns both, and the engine has written as many entries as it counted, up to
        // the capacity.
        unsafe {
            let count = (*self.list).m_NumElements.min(u32::from(LIST_CAPACITY));
            std::slice::from_raw_parts(self.entries.cast_const().cast(), count as usize)
        }
    }
}

impl Drop for PassList {
    fn drop(&mut self) {
        // SAFETY: `new` made all three from boxes, and nothing else frees them.
        unsafe {
            drop(Box::from_raw(self.pass));
            drop(Box::from_raw(self.list));
            drop(Box::from_raw(self.entries));
        }
    }
}
