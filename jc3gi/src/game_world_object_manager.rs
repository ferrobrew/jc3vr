#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The game world object manager, which holds the objects waiting to be removed. Only some members are
/// mapped.
pub struct GameWorldObjectManager {
    /// The recursive critical section that guards [`m_RemoveQueue`](crate::game_world_object_manager::GameWorldObjectManager::m_RemoveQueue).
    pub m_RemoveQueueLock: *mut ::std::ffi::c_void,
    /// Objects waiting for delayed removal, each with its countdown.
    pub m_RemoveQueue: crate::types::std_vector::Vector<
        crate::game_world_object_manager::PendingRemove,
    >,
}
fn _GameWorldObjectManager_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x28], GameWorldObjectManager>([0u8; 0x28]);
    }
    unreachable!()
}
impl GameWorldObjectManager {
    pub const UpdateRemoveQueue_ADDRESS: usize = 0x1409FD0F0;
    /// Decrements every pending object's countdown by `dt`, fades an object through its last
    /// second, and compacts out the entries whose countdown reached zero. The caller holds
    /// [`m_RemoveQueueLock`](crate::game_world_object_manager::GameWorldObjectManager::m_RemoveQueueLock).
    pub unsafe fn UpdateRemoveQueue(&mut self, dt: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, dt: f32) = ::std::mem::transmute(
                Self::UpdateRemoveQueue_ADDRESS,
            );
            f(self as *mut Self as _, dt)
        }
    }
}
impl std::convert::AsRef<GameWorldObjectManager> for GameWorldObjectManager {
    fn as_ref(&self) -> &GameWorldObjectManager {
        self
    }
}
impl std::convert::AsMut<GameWorldObjectManager> for GameWorldObjectManager {
    fn as_mut(&mut self) -> &mut GameWorldObjectManager {
        self
    }
}
#[repr(C, align(8))]
/// One object in [`GameWorldObjectManager::m_RemoveQueue`](crate::game_world_object_manager::GameWorldObjectManager::m_RemoveQueue): the object, its remaining countdown,
/// and whether it fades out over its last second.
pub struct PendingRemove {
    /// The object scheduled for removal.
    pub m_Object: crate::types::shared_ptr::SharedPtr<crate::game::GameObject>,
    /// Seconds left before the entry is compacted out of the queue, seconds.
    pub m_TimeLeft: f32,
    /// Whether the object fades out while its countdown is at most one second.
    pub m_Fade: bool,
    _field_15: [u8; 3],
}
fn _PendingRemove_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], PendingRemove>([0u8; 0x18]);
    }
    unreachable!()
}
impl PendingRemove {}
impl std::convert::AsRef<PendingRemove> for PendingRemove {
    fn as_ref(&self) -> &PendingRemove {
        self
    }
}
impl std::convert::AsMut<PendingRemove> for PendingRemove {
    fn as_mut(&mut self) -> &mut PendingRemove {
        self
    }
}
