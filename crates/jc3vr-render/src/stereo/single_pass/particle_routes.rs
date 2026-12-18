//! Which passes and routes the effects' particles reach under the collapse, noted once each.
//!
//! An explosion's flames, smoke, dust, trails, and heat haze are drawn by several particle shader
//! families in several passes (the transparent models, the particle passes, the low-resolution
//! particle pass), and each takes whichever route the draw detours give its entry point: promoted to
//! two instances, re-issued per eye, or submitted as issued. A take that shows a particle in the wrong
//! place says nothing about which of these it went through, and the capture harness cannot stage an
//! explosion. Each particle submission in a particle-bearing pass is therefore logged the first time
//! its vertex shader, pass, entry point, and route combine, which costs one set lookup per such
//! submission afterwards.

use std::{collections::BTreeSet, sync::atomic::Ordering};

use jc3gi::graphics_engine::render_engine::RenderPassId;
use jc3vr_view::stereo::layout::collapse_active;
use parking_lot::Mutex;

use crate::{
    probes::{RawDrawKind, Route},
    stereo::single_pass::{BOUND_VS, current_pass_id, pass_name, vertex_shader_name},
};

/// Note a submission the draw path is about to make, if it is the first of its kind for a particle
/// vertex shader in a particle-bearing pass under the collapse.
pub(crate) fn note(entry: RawDrawKind, route: Route) {
    if !collapse_active() {
        return;
    }
    let pass = current_pass_id();
    if !PARTICLE_PASSES.iter().any(|&id| id as u8 == pass) {
        return;
    }
    let shader = BOUND_VS.load(Ordering::Relaxed);
    let route = route_label(route);
    if !SEEN_POINTERS
        .lock()
        .insert((shader, pass, entry as usize, route))
    {
        return;
    }
    let Some(name) = vertex_shader_name(shader).filter(|name| is_particle_vertex_shader(name))
    else {
        return;
    };
    if !SEEN_NAMES
        .lock()
        .insert((name.clone(), pass, entry as usize, route))
    {
        return;
    }
    tracing::info!(
        target: "single_pass",
        "particle draw: {name} (pass {} [{pass:#04x}], entry {}, route {route})",
        pass_name(pass),
        entry.name(),
    );
}

/// The passes the effect system's particles draw in.
const PARTICLE_PASSES: [RenderPassId; 9] = [
    RenderPassId::RP_MODELS_TRANSPARENT,
    RenderPassId::RP_BULLETS,
    RenderPassId::RP_CONTRAILS,
    RenderPassId::RP_GROUNDHAZE,
    RenderPassId::RP_PARTICLE_RIBBON,
    RenderPassId::RP_PARTICLE_LOWRES,
    RenderPassId::RP_PARTICLE_GENERAL,
    RenderPassId::RP_PARTICLE_DISTORT,
    RenderPassId::RP_PARTICLE_LOWRES_OVERLAY,
];

/// The vertex shaders noted: every `particleeffect` permutation, the other particle families, and
/// the trails.
fn is_particle_vertex_shader(name: &str) -> bool {
    name.starts_with("particleeffect")
        || matches!(
            name,
            "distortionparticle"
                | "meshparticle"
                | "bulletsmoke"
                | "fxmeshfire"
                | "trail"
                | "contrails"
        )
}

/// The route as the log names it, with the two eyes of a per-eye re-issue as one.
fn route_label(route: Route) -> &'static str {
    match route {
        Route::AsIssued => "as issued",
        Route::Promoted => "promoted",
        Route::PerEye(_) => "per-eye re-issue",
    }
}

/// The `(shader pointer, pass, entry, route)` combinations already looked at, so a combination
/// costs one name lookup however often it draws.
static SEEN_POINTERS: Mutex<BTreeSet<(usize, u8, usize, &'static str)>> =
    Mutex::new(BTreeSet::new());
/// The `(shader name, pass, entry, route)` combinations already logged, so a shader reload's new
/// pointers do not log them again.
static SEEN_NAMES: Mutex<BTreeSet<(String, u8, usize, &'static str)>> = Mutex::new(BTreeSet::new());

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    #[test_case("particleeffecttessblendnormal", true; "a tessellated sprite")]
    #[test_case("particleeffectrefraction", true; "the refraction sprite")]
    #[test_case("distortionparticle", true; "the distortion sprite")]
    #[test_case("trail", true; "the trails")]
    #[test_case("generalmkiii", false; "a model")]
    #[test_case("particle", false; "a prefix is not a family")]
    fn particle_vertex_shaders(name: &str, expected: bool) {
        assert_eq!(is_particle_vertex_shader(name), expected, "{name}");
    }

    #[test]
    fn a_per_eye_reissue_is_one_route_for_both_eyes() {
        assert_eq!(route_label(Route::PerEye(0)), route_label(Route::PerEye(1)));
        assert_ne!(route_label(Route::Promoted), route_label(Route::AsIssued));
    }
}
