//! A larger handle table for the game's resource cache.
//!
//! Every reference to a texture, a model, or another resource takes a handle from a table that
//! [`ResourceCacheCreate`](jc3gi::game::ResourceCacheCreate) allocates once. Loading a distant place
//! holds the old place's handles beside the new one's, which comes within a few thousand of filling the
//! table and at times fills it. The game then crashes on a texture it could not get a handle for (see
//! [`ResourceCache`]). The detour asks for a larger table before the game allocates it. The engine
//! numbers the handles in 32 bits, so nothing else depends on how many there are.
//!
//! The game creates its cache in its constructor, so the table is larger only when the payload is loaded
//! before the game starts to run, as the launcher does. A game that already runs keeps its own.

use detours_macro::detour;
use jc3gi::game::{ResourceCache, ResourceCacheCreateParams};
use re_utilities::hook_library::HookLibrary;

use crate::tuning::RENDER;

pub fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&RESOURCE_CACHE_CREATE_BINDER)
}

#[detour(address = jc3gi::game::ResourceCacheCreate_ADDRESS)]
fn resource_cache_create(params: *const ResourceCacheCreateParams) -> *mut ResourceCache {
    let original = RESOURCE_CACHE_CREATE.get().unwrap();
    // SAFETY: the game passes its own live parameters, which the call only reads.
    let Some(&asked) = (unsafe { params.as_ref() }) else {
        return original.call(params);
    };
    let handles = asked
        .m_MaxNumHandles
        .max(RENDER.get().resource_cache.min_handles);
    let mut raised = asked;
    raised.m_MaxNumHandles = handles;
    tracing::info!(
        engine_handles = asked.m_MaxNumHandles,
        handles,
        resources = asked.m_MaxNumResources,
        "resource cache: the game creates its cache"
    );
    original.call(&raised)
}
