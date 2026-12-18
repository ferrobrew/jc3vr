//! The tree impostors' pushed-back depth, written in each eye's depth under the collapse.
//!
//! The impostor permutations that write depth push each pixel back from its card along the view
//! direction and project the result through the view-projection in their own constant buffer, which
//! is the render camera's. Under the collapse the card itself is drawn through each eye's
//! projection, so the pushed-back depth disagrees with the card's: toward a canted eye's inner edge
//! it lies farther than the eye's, behind the terrain the tree stands on, and the depth test drops
//! the tree. The distant forests thin out toward each eye's inner edge, and the slopes under them read
//! lighter and flatter than in multipass.
//!
//! [`dxbc_stereo::localize_impostor_depth`] scales the pushed-back depth by the ratio of the card's
//! depth in the eye to its depth through the shader's matrix, which is one wherever the two are the
//! same camera, so the rewrite needs no per-eye constants and changes nothing outside the collapse.

use std::sync::atomic::{AtomicUsize, Ordering};

use dxbc_stereo::{DxbcError, localize_impostor_depth};

/// A pixel shader's bytecode rewritten to write the depth it pushes back from an impostor card in the
/// eye's depth, or `None` when `enabled` is off or the shader writes no such depth. Called for every
/// fragment program the engine creates, after the projected screen-door rewrite, whose output it
/// takes when there is one.
pub(crate) fn rewrite_fragment_program(code: &[u8], enabled: bool) -> Option<Vec<u8>> {
    if !enabled {
        return None;
    }
    match localize_impostor_depth(code) {
        Ok(rewritten) => {
            if REWRITTEN.fetch_add(1, Ordering::Relaxed) == 0 {
                tracing::info!(
                    target: "single_pass",
                    "impostor depth: the tree impostors push their depth back in each eye's depth",
                );
            }
            Some(rewritten)
        }
        Err(DxbcError::NoImpostorDepth) => None,
        Err(error) => {
            DECLINED.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                target: "single_pass",
                "impostor depth: a tree impostor pixel shader writing depth was left unrewritten: \
                 {error}",
            );
            None
        }
    }
}

/// How many impostor pixel shaders have had their depth rewritten since injection, and how many were
/// declined.
pub fn counts() -> (usize, usize) {
    (
        REWRITTEN.load(Ordering::Relaxed),
        DECLINED.load(Ordering::Relaxed),
    )
}

static REWRITTEN: AtomicUsize = AtomicUsize::new(0);
static DECLINED: AtomicUsize = AtomicUsize::new(0);
