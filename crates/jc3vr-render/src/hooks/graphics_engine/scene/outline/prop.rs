//! The outline of a prop's render block ([`RenderBlockProp`]): the red fuel barrel of the bases and the
//! checkpoints, and the large cargo boxes.
//!
//! The engine has no outline program for the kind, and draws it in the outline passes as in any other,
//! neither grown nor in the outline's colour. Its vertices are laid out as those of a general block are,
//! though, whose type has one ([`RenderBlockTypeGeneral::m_VertexShaderOutline`]), so the detour draws it
//! with that, and with the constants a general block sets for it. The engine flags no such model itself, so
//! these are only ever ours.

use detours_macro::detour;
use glam::{Mat4, Vec3};
use jc3gi::graphics_engine::{
    draw::{
        DrawIndexed, PrimitiveType, SetFragmentProgram, SetFragmentProgramConstants,
        SetVertexProgram, SetVertexProgramConstants,
    },
    graphics_engine::RenderContext,
    render_block::{RBIInfo, RenderBlockProp, RenderBlockTypeGeneral},
    render_engine::RenderPassId,
    render_pass::RenderBlock,
};
use re_utilities::hook_library::HookLibrary;

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&RENDER_BLOCK_PROP_DRAW_BINDER)
}

#[detour(address = jc3gi::graphics_engine::render_block::RenderBlockProp::Draw_ADDRESS)]
fn render_block_prop_draw(
    this: *const RenderBlockProp,
    rc: *mut RenderContext,
    info: *const RBIInfo,
) {
    // SAFETY: the engine passes a live block, context, and info, on the thread that draws them.
    if let (Some(block), Some(context), Some(instance)) =
        unsafe { (this.as_ref(), rc.as_ref(), info.as_ref()) }
        && is_outline_effect(context.m_ActiveRenderPass)
    {
        // SAFETY: as above, and the pass has run the block's own setup, which binds its vertices.
        unsafe { draw(block, context, instance) };
        return;
    }
    RENDER_BLOCK_PROP_DRAW.get().unwrap().call(this, rc, info);
}

/// Draw `block` grown and in its outline's colour, or not at all without the programs for it: as itself, it
/// would leave its own picture in the target of the outlines.
///
/// # Safety
///
/// The arguments of a [`RenderBlockProp::Draw`] the engine has just called.
unsafe fn draw(block: &RenderBlockProp, rc: &RenderContext, info: &RBIInfo) {
    // SAFETY: per this function's contract; the type is made at startup and lives for the process.
    unsafe {
        let Some(general) = RenderBlockTypeGeneral::get() else {
            return;
        };
        let (vertex, fragment) = (
            general.m_VertexShaderOutline,
            general.m_FragmentShaderOutline,
        );
        if vertex.is_null() || fragment.is_null() || block.m_Indices.is_null() {
            return;
        }
        let mut transform = Default::default();
        info.GetMatrix(&mut transform, rc.m_RenderFrameIndex as i32);
        let world = world(Mat4::from(transform), block.m_Scale).to_cols_array();
        let paint = Constants::of(info, rc.m_TimeOfDayEmissiveScale);
        let context = rc.m_Context;
        SetVertexProgram(context, vertex);
        SetFragmentProgram(context, fragment);
        SetVertexProgramConstants(context, INSTANCE_BUFFER, 0, world.as_ptr(), 4);
        SetVertexProgramConstants(context, INSTANCE_BUFFER, 4, paint.growth.as_ptr(), 1);
        SetFragmentProgramConstants(context, INSTANCE_BUFFER, 0, paint.colour.as_ptr(), 1);
        let base = &*std::ptr::from_ref(block).cast::<RenderBlock>();
        let triangles = (base.GetIndexCount(context) / 3).min(block.m_DrawPrimitiveRange);
        DrawIndexed(
            context,
            PrimitiveType::PRIMTYPE_TRIANGLES,
            0,
            triangles as i32,
            block.m_Vertices,
            block.m_Indices,
        );
    }
}

fn is_outline_effect(pass: i32) -> bool {
    pass == RenderPassId::RP_OUTLINE_EFFECT as i32
        || pass == RenderPassId::RP_OUTLINE_EFFECT_NO_DEPTH as i32
}

/// The world matrix of a block whose packed positions are `scale` times too small, on an instance at
/// `transform`.
fn world(transform: Mat4, scale: f32) -> Mat4 {
    transform * Mat4::from_scale(Vec3::splat(scale))
}

/// What the outline program is told of one instance.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Constants {
    /// The thickness is the second. The others are of a pulse that the pixel shader does not read.
    growth: [f32; 4],
    colour: [f32; 4],
}

impl Constants {
    /// As a general block reads them from `info`, in a scene with `emissive` of its night-time light.
    fn of(info: &RBIInfo, emissive: f32) -> Self {
        let share = |byte: u8| f32::from(byte) / 255.0;
        let thickness = info.m_aColor[RBIInfo::OUTLINE_THICKNESS_COLOR as usize]
            [RBIInfo::OUTLINE_THICKNESS_COMPONENT as usize];
        let gain = RBIInfo::OUTLINE_GAIN * (1.0 - emissive).max(0.5);
        Self {
            growth: [
                0.0,
                share(thickness) * RenderBlockTypeGeneral::OUTLINE_REACH,
                0.0,
                0.0,
            ],
            colour: info.m_aColor[RBIInfo::OUTLINE_COLOR as usize].map(|byte| share(byte) * gain),
        }
    }
}

/// The constant buffer that holds what differs from instance to instance.
const INSTANCE_BUFFER: i32 = 1;

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    #[test]
    fn the_scale_is_of_the_block_and_not_of_where_it_stands() {
        let at = Vec3::new(10.0, 20.0, 30.0);
        let turned = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let world = world(Mat4::from_rotation_translation(turned, at), 2.0);
        assert!((world.transform_point3(Vec3::ZERO) - at).length() < 1e-4);
        let corner = world.transform_point3(Vec3::X);
        assert!(
            (corner - at - turned * Vec3::X * 2.0).length() < 1e-4,
            "{corner}"
        );
    }

    #[test]
    fn only_the_two_effect_passes_draw_an_outline() {
        assert!(is_outline_effect(RenderPassId::RP_OUTLINE_EFFECT as i32));
        assert!(is_outline_effect(
            RenderPassId::RP_OUTLINE_EFFECT_NO_DEPTH as i32
        ));
        for other in [
            RenderPassId::RP_OUTLINE_MASK,
            RenderPassId::RP_OUTLINE_EFFECT_BLUR,
            RenderPassId::RP_MODELS_DYNAMIC,
        ] {
            assert!(!is_outline_effect(other as i32));
        }
    }
}
