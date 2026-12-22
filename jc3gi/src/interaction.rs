#![cfg_attr(any(), rustfmt::skip)]
/// [`InteractionUserProxy::m_GraphUserState`](crate::interaction::InteractionUserProxy::m_GraphUserState): the user plays an entry, such as climbing into a
/// vehicle.
pub const GRAPH_USER_ENTERING: i32 = 2;
/// [`InteractionUserProxy::m_GraphUserState`](crate::interaction::InteractionUserProxy::m_GraphUserState): the user plays an exit.
pub const GRAPH_USER_EXITING: i32 = 3;
/// [`InteractionUserProxy::m_GraphUserState`](crate::interaction::InteractionUserProxy::m_GraphUserState): the user is in no state of its graph. The exit of
/// each graph state (a node, an entry, an exit, or a transition) sets it, and the proxy's update
/// then removes a user that no other state took from its graph, which frees the node it was on.
pub const GRAPH_USER_INACTIVE: i32 = 0;
/// [`InteractionUserProxy::m_GraphUserState`](crate::interaction::InteractionUserProxy::m_GraphUserState): the user moves from one node to another, such as
/// from a vehicle's passenger seat to its driver's.
pub const GRAPH_USER_IN_TRANSITION: i32 = 4;
/// [`InteractionUserProxy::m_GraphUserState`](crate::interaction::InteractionUserProxy::m_GraphUserState): the user is on a node, such as a vehicle's seat.
pub const GRAPH_USER_ON_NODE: i32 = 1;
/// The use tag of a vehicle entry a grapple reel ends at beside the vehicle, at its door side
/// ([`InteractionGraphEntry::m_UseTagHash`](crate::interaction::InteractionGraphEntry::m_UseTagHash)). The tag's source name is not known.
pub const INTERACTION_USE_TAG_REEL_IN_DOOR_SIDE: u32 = 3418744081;
/// The use tag of a vehicle entry a grapple reel ends at in the vehicle's stunt hang
/// ([`InteractionGraphEntry::m_UseTagHash`](crate::interaction::InteractionGraphEntry::m_UseTagHash)): the hash of `reel_in_hang`.
pub const INTERACTION_USE_TAG_REEL_IN_HANG: u32 = 1772512023;
#[repr(C, align(8))]
/// One interaction (`CInteraction`): conditions on its user and up to sixteen components that act
/// on the user. Its layout is unmapped.
pub struct Interaction {}
impl Interaction {
    pub const DoInteraction_ADDRESS: usize = 0x140A46030;
    /// Runs the interaction on `user`: it activates the components, and when the conditions pass
    /// for `user`, executes each component that allows the user, in order; then it deactivates the
    /// components. Returns whether the conditions passed. The main menu's scene
    /// ([`MissionManager::SetupFrontendScene`](crate::mission::MissionManager::SetupFrontendScene)), the
    /// context action rules, the character rules, and the interaction triggers call it.
    pub unsafe fn DoInteraction(
        &mut self,
        user: *mut crate::interaction::InteractionUserProxy,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                user: *mut crate::interaction::InteractionUserProxy,
            ) -> bool = ::std::mem::transmute(Self::DoInteraction_ADDRESS);
            f(self as *mut Self as _, user)
        }
    }
}
impl std::convert::AsRef<Interaction> for Interaction {
    fn as_ref(&self) -> &Interaction {
        self
    }
}
impl std::convert::AsMut<Interaction> for Interaction {
    fn as_mut(&mut self) -> &mut Interaction {
        self
    }
}
#[repr(C, align(8))]
/// The game object that holds a set of interaction graphs (`CInteractionContext`). Only some
/// members are mapped.
pub struct InteractionContext {
    _field_0: [u8; 112],
    /// The game object the context belongs to (`CGameObject::m_Parent`), such as the weapon whose
    /// pickup interaction the context carries.
    pub m_Parent: crate::types::shared_ptr::WeakPtrGameObject,
    _field_80: [u8; 136],
    /// The context's interaction graphs; a vehicle's graph of seats and entries is the first.
    pub m_InteractionGraphs: [crate::types::shared_ptr::SharedPtr<
        crate::interaction::InteractionGraph,
    >; 16],
    _field_208: [u8; 376],
    /// The context's state bits, including the `m_Enabled` bit its
    /// [`GameObject::Enable`](crate::game::GameObject::Enable) override reads and writes.
    pub m_Flags: crate::interaction::InteractionContextFlags,
    _field_381: [u8; 7],
}
fn _InteractionContext_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x388], InteractionContext>([0u8; 0x388]);
    }
    unreachable!()
}
impl InteractionContext {}
impl std::convert::AsRef<InteractionContext> for InteractionContext {
    fn as_ref(&self) -> &InteractionContext {
        self
    }
}
impl std::convert::AsMut<InteractionContext> for InteractionContext {
    fn as_mut(&mut self) -> &mut InteractionContext {
        self
    }
}
crate::__bitflags! {
    #[doc =
    " The state bits of an interaction context (`CInteractionContext::m_Enabled` and its neighbours)."]
    pub struct InteractionContextFlags : u8 { const ENABLED = 1usize as _; }
}
fn _InteractionContextFlags_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1], InteractionContextFlags>([0u8; 0x1]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// A graph of interaction nodes (`CInteractionGraph`), owned by an interaction context. Only some
/// members are mapped.
pub struct InteractionGraph {
    _field_0: [u8; 96],
    /// The context that owns the graph.
    pub m_Context: *mut crate::interaction::InteractionContext,
    _field_68: [u8; 24],
    /// How many entries the graph has.
    pub m_NofEntries: u32,
    _field_84: [u8; 44],
    /// The graph's entries, [`InteractionGraph::m_NofEntries`](crate::interaction::InteractionGraph::m_NofEntries) of them.
    pub m_Entries: *mut crate::interaction::InteractionGraphEntry,
}
fn _InteractionGraph_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xB8], InteractionGraph>([0u8; 0xB8]);
    }
    unreachable!()
}
impl InteractionGraph {
    pub const RemoveUser_ADDRESS: usize = 0x140A49660;
    /// Removes `user` from the graph: the character stops being attached to the graph's object.
    /// With the user's motion state turned back on, its graph state set inactive, and the physics
    /// input's game-controlled velocity cleared, it is what the stunting movement task does when a
    /// character walks off a vehicle's stunt area. The disassembler mislabels it
    /// `ClearVelocities`.
    pub unsafe fn RemoveUser(
        &mut self,
        user: *mut crate::interaction::InteractionUserProxy,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                user: *mut crate::interaction::InteractionUserProxy,
            ) -> bool = ::std::mem::transmute(Self::RemoveUser_ADDRESS);
            f(self as *mut Self as _, user)
        }
    }
    pub const GetNodeByIndex_ADDRESS: usize = 0x140A37D60;
    /// The graph's node at `index`, or null when the index is past the graph's last node.
    pub unsafe fn GetNodeByIndex(
        &mut self,
        index: u64,
    ) -> *mut crate::interaction::InteractionGraphNode {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                index: u64,
            ) -> *mut crate::interaction::InteractionGraphNode = ::std::mem::transmute(
                Self::GetNodeByIndex_ADDRESS,
            );
            f(self as *mut Self as _, index)
        }
    }
    pub const GetEntryByIndex_ADDRESS: usize = 0x140A37E20;
    /// The graph's entry at `index`, or null when the index is past the graph's last entry.
    pub unsafe fn GetEntryByIndex(
        &mut self,
        index: i32,
    ) -> *mut crate::interaction::InteractionGraphEntry {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                index: i32,
            ) -> *mut crate::interaction::InteractionGraphEntry = ::std::mem::transmute(
                Self::GetEntryByIndex_ADDRESS,
            );
            f(self as *mut Self as _, index)
        }
    }
    pub const GetWorldTransform_ADDRESS: usize = 0x140A42220;
    /// Writes the graph's world transform into `result` and returns it: the graph's local
    /// transform composed with its context's world transform.
    pub unsafe fn GetWorldTransform(
        &self,
        result: *mut crate::types::math::Matrix4,
    ) -> *mut crate::types::math::Matrix4 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                result: *mut crate::types::math::Matrix4,
            ) -> *mut crate::types::math::Matrix4 = ::std::mem::transmute(
                Self::GetWorldTransform_ADDRESS,
            );
            f(self as *const Self as _, result)
        }
    }
}
impl std::convert::AsRef<InteractionGraph> for InteractionGraph {
    fn as_ref(&self) -> &InteractionGraph {
        self
    }
}
impl std::convert::AsMut<InteractionGraph> for InteractionGraph {
    fn as_mut(&mut self) -> &mut InteractionGraph {
        self
    }
}
#[repr(C, align(16))]
/// One way into an interaction graph (`CInteractionGraphEntry`). Only some members are mapped.
pub struct InteractionGraphEntry {
    _field_0: [u8; 8],
    /// The index of the graph node the entry leads to, for
    /// [`InteractionGraph::GetNodeByIndex`](crate::interaction::InteractionGraph::GetNodeByIndex).
    pub m_EntryNodeIndex: u64,
    _field_10: [u8; 16],
    /// The act the entry queues on the character to take it.
    pub m_EventId: i32,
    /// The animation state the entry's act leads to.
    pub m_StateId: u32,
    _field_28: [u8; 16],
    /// The hash of the entry's use tag, which says what the entry is for: among others
    /// [`INTERACTION_USE_TAG_REEL_IN_DOOR_SIDE`](crate::interaction::INTERACTION_USE_TAG_REEL_IN_DOOR_SIDE) and [`INTERACTION_USE_TAG_REEL_IN_HANG`](crate::interaction::INTERACTION_USE_TAG_REEL_IN_HANG), the
    /// two a grapple reel onto a vehicle chooses between.
    pub m_UseTagHash: u32,
    _field_3c: [u8; 20],
    /// Whether the entry is offered.
    pub m_Enabled: bool,
    _field_51: [u8; 15],
    /// The graph the entry belongs to.
    pub m_Graph: *mut crate::interaction::InteractionGraph,
    _field_68: [u8; 8],
}
fn _InteractionGraphEntry_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x70], InteractionGraphEntry>([0u8; 0x70]);
    }
    unreachable!()
}
impl InteractionGraphEntry {}
impl std::convert::AsRef<InteractionGraphEntry> for InteractionGraphEntry {
    fn as_ref(&self) -> &InteractionGraphEntry {
        self
    }
}
impl std::convert::AsMut<InteractionGraphEntry> for InteractionGraphEntry {
    fn as_mut(&mut self) -> &mut InteractionGraphEntry {
        self
    }
}
#[repr(C, align(8))]
/// A `TArray<CInteractionGraphEntry *>`: the start and the end of its element array.
pub struct InteractionGraphEntryArray {
    pub m_Begin: *mut *mut crate::interaction::InteractionGraphEntry,
    pub m_End: *mut *mut crate::interaction::InteractionGraphEntry,
}
fn _InteractionGraphEntryArray_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x10], InteractionGraphEntryArray>([0u8; 0x10]);
    }
    unreachable!()
}
impl InteractionGraphEntryArray {}
impl std::convert::AsRef<InteractionGraphEntryArray> for InteractionGraphEntryArray {
    fn as_ref(&self) -> &InteractionGraphEntryArray {
        self
    }
}
impl std::convert::AsMut<InteractionGraphEntryArray> for InteractionGraphEntryArray {
    fn as_mut(&mut self) -> &mut InteractionGraphEntryArray {
        self
    }
}
#[repr(C, align(16))]
/// One node of an interaction graph (`CInteractionGraphNode`). Only some members are mapped.
pub struct InteractionGraphNode {
    _field_0: [u8; 80],
    /// The game object the node stands for, such as the weapon placement rule of a weapon rack's
    /// pickup, or null.
    pub m_GameObject: crate::types::shared_ptr::WeakPtrGameObject,
    _field_60: [u8; 16],
}
fn _InteractionGraphNode_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x70], InteractionGraphNode>([0u8; 0x70]);
    }
    unreachable!()
}
impl InteractionGraphNode {}
impl std::convert::AsRef<InteractionGraphNode> for InteractionGraphNode {
    fn as_ref(&self) -> &InteractionGraphNode {
        self
    }
}
impl std::convert::AsMut<InteractionGraphNode> for InteractionGraphNode {
    fn as_mut(&mut self) -> &mut InteractionGraphNode {
        self
    }
}
#[repr(C, align(1))]
/// The interaction graph entry condition `CInteractionGraphParentWeaponNotInInventory`, one of the
/// pickup conditions: a pickup graph that uses it is not offered to a character that already
/// carries a weapon of the same kind in the offered weapon's slot. Only its evaluation is mapped.
pub struct InteractionGraphParentWeaponNotInInventory {
    _field_0: [u8; 8],
}
fn _InteractionGraphParentWeaponNotInInventory_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x8],
            InteractionGraphParentWeaponNotInInventory,
        >([0u8; 0x8]);
    }
    unreachable!()
}
impl InteractionGraphParentWeaponNotInInventory {
    pub const Evaluate_ADDRESS: usize = 0x140A5B6C0;
    /// Evaluates the condition for `user`. It reads the user's entries
    /// ([`InteractionUserProxy::m_PotentialEntries`](crate::interaction::InteractionUserProxy::m_PotentialEntries) while
    /// [`InteractionUserProxy::m_IsValidatingEntry`](crate::interaction::InteractionUserProxy::m_IsValidatingEntry) is set, otherwise
    /// [`InteractionUserProxy::m_ValidEntries`](crate::interaction::InteractionUserProxy::m_ValidEntries)) and takes the weapon the first entry offers, found
    /// as the weapon readout finds it: the entry's graph's context's parent when that is a weapon,
    /// or the weapon spawned by the weapon placement rule the entry's node stands for. It fails
    /// only when the user's character
    /// ([`InteractionUserProxy::m_Character`](crate::interaction::InteractionUserProxy::m_Character)) holds a weapon in that weapon's slot
    /// ([`WeaponBase::m_EquipSlot`](crate::equipment::weapon::WeaponBase::m_EquipSlot)) with the same
    /// [`WeaponBase::m_WeaponId`](crate::equipment::weapon::WeaponBase::m_WeaponId); with no entries, no
    /// weapon found, or an empty slot, it passes. A non-zero `evaluation_type` logs a warning that
    /// the condition is meant for entries alone.
    pub unsafe fn Evaluate(
        &mut self,
        user: *mut crate::interaction::InteractionUserProxy,
        evaluation_type: u32,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                user: *mut crate::interaction::InteractionUserProxy,
                evaluation_type: u32,
            ) -> bool = ::std::mem::transmute(Self::Evaluate_ADDRESS);
            f(self as *mut Self as _, user, evaluation_type)
        }
    }
}
impl std::convert::AsRef<InteractionGraphParentWeaponNotInInventory>
for InteractionGraphParentWeaponNotInInventory {
    fn as_ref(&self) -> &InteractionGraphParentWeaponNotInInventory {
        self
    }
}
impl std::convert::AsMut<InteractionGraphParentWeaponNotInInventory>
for InteractionGraphParentWeaponNotInInventory {
    fn as_mut(&mut self) -> &mut InteractionGraphParentWeaponNotInInventory {
        self
    }
}
#[repr(C, align(8))]
/// A character's user side of the interaction system (`CInteractionUserProxy`), embedded in the
/// character ([`Character::m_InteractionUserProxy`](crate::character::character::Character::m_InteractionUserProxy)).
/// It tracks the interaction graphs near the character and which of their entries the character
/// could take. Only some members are mapped.
pub struct InteractionUserProxy {
    _field_0: [u8; 8],
    /// The character the proxy belongs to.
    pub m_Character: *mut crate::character::character::Character,
    /// The interaction graph the character is a user of, or null.
    pub m_Graph: *mut crate::interaction::InteractionGraph,
    _field_18: [u8; 44],
    /// Whether the character's own motion state runs, rather than the graph's: an attached
    /// character's is off, and stepping off a vehicle's stunt area turns it back on.
    pub m_MotionStateEnabled: bool,
    _field_45: [u8; 339],
    /// The entries being validated on this update, which
    /// [`ProcessPotentialEntries`](crate::interaction::InteractionUserProxy::ProcessPotentialEntries) works through and empties. An
    /// entry whose graph's conditions pass becomes one of
    /// [`m_ValidEntries`](crate::interaction::InteractionUserProxy::m_ValidEntries).
    pub m_PotentialEntries: crate::interaction::InteractionGraphEntryArray,
    _field_1a8: [u8; 112],
    /// The entries of nearby interaction graphs that the character could enter now: those whose
    /// conditions passed, such as
    /// [`InteractionGraphParentWeaponNotInInventory`](crate::interaction::InteractionGraphParentWeaponNotInInventory)
    /// on a weapon pickup. The player's weapon readout and a swimming character's weapon pickup
    /// ([`Inventory::UpdateWeaponHandling`](crate::character::inventory::Inventory::UpdateWeaponHandling))
    /// walk it for the weapon the first entry offers.
    pub m_ValidEntries: crate::interaction::InteractionGraphEntryArray,
    _field_228: [u8; 16],
    /// The user's state in its graph (`EIGraphUserState`): [`GRAPH_USER_INACTIVE`](crate::interaction::GRAPH_USER_INACTIVE) and its
    /// neighbours. [`SetGraphUserState`](crate::interaction::InteractionUserProxy::SetGraphUserState) writes it.
    pub m_GraphUserState: i32,
    /// Set while [`ProcessPotentialEntries`](crate::interaction::InteractionUserProxy::ProcessPotentialEntries) runs, so that a
    /// condition evaluated meanwhile reads [`m_PotentialEntries`](crate::interaction::InteractionUserProxy::m_PotentialEntries) rather
    /// than [`m_ValidEntries`](crate::interaction::InteractionUserProxy::m_ValidEntries).
    pub m_IsValidatingEntry: bool,
    _field_23d: [u8; 3],
}
fn _InteractionUserProxy_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x240], InteractionUserProxy>([0u8; 0x240]);
    }
    unreachable!()
}
impl InteractionUserProxy {
    pub const SetGraphUserState_ADDRESS: usize = 0x140A38400;
    /// Sets the user's state in its graph ([`m_GraphUserState`](crate::interaction::InteractionUserProxy::m_GraphUserState)).
    pub unsafe fn SetGraphUserState(&mut self, state: i32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, state: i32) = ::std::mem::transmute(
                Self::SetGraphUserState_ADDRESS,
            );
            f(self as *mut Self as _, state)
        }
    }
    pub const ProcessPotentialEntries_ADDRESS: usize = 0x140A671F0;
    /// Works through [`m_PotentialEntries`](crate::interaction::InteractionUserProxy::m_PotentialEntries) with
    /// [`m_IsValidatingEntry`](crate::interaction::InteractionUserProxy::m_IsValidatingEntry) set, and empties it: an entry whose
    /// interaction's act the character's animated model can take moves to
    /// [`m_ValidEntries`](crate::interaction::InteractionUserProxy::m_ValidEntries), and any other has its interaction's components
    /// deactivated. Returns whether an entry was moved.
    pub unsafe fn ProcessPotentialEntries(&mut self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) -> bool = ::std::mem::transmute(
                Self::ProcessPotentialEntries_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<InteractionUserProxy> for InteractionUserProxy {
    fn as_ref(&self) -> &InteractionUserProxy {
        self
    }
}
impl std::convert::AsMut<InteractionUserProxy> for InteractionUserProxy {
    fn as_mut(&mut self) -> &mut InteractionUserProxy {
        self
    }
}
