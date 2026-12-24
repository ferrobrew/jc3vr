//! The scene each view last showed, before it was toned, for what the next picture takes from it.

use glam::Mat4;
use jc3gi::graphics_engine::texture::Texture;
use jc3vr_view::{stereo::extra_view::ExtraView, views::ViewId};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{D3D11_BOX, ID3D11DeviceContext, ID3D11ShaderResourceView},
    Dxgi::Common::DXGI_FORMAT_R11G11B10_FLOAT,
};

use crate::{
    tuning::RENDER,
    views::gpu::{Image, ImageDesc},
};

/// A view's last scene.
#[derive(Clone)]
pub(super) struct Shown {
    /// The lit scene, at the view's size.
    pub(super) scene: ID3D11ShaderResourceView,
    /// The world to clip space transform it was drawn with.
    pub(super) view_projection: Mat4,
}

/// The scene `id` last showed, unless that was too many frames before `frame` to still look like it.
pub(super) fn last(id: ViewId, frame: u32) -> Option<Shown> {
    let kept = KEPT.lock();
    let kept = kept.iter().find(|kept| kept.id == id)?;
    let age = frame.wrapping_sub(kept.frame);
    (age <= RENDER.get().views.history_frames).then(|| Shown {
        scene: kept.image.shader_view.clone(),
        view_projection: kept.view_projection,
    })
}

/// Keep the corner of `scene` that `view` was drawn into as what `id` showed on `frame`.
///
/// # Safety
///
/// `ctx` is the caller-locked immediate context, with nothing drawing to `scene`, the engine's live lit
/// scene.
pub(super) unsafe fn keep(
    ctx: &ID3D11DeviceContext,
    scene: &Texture,
    id: ViewId,
    view: &ExtraView,
    frame: u32,
) -> anyhow::Result<()> {
    let desc = ImageDesc {
        size: view.size,
        format: DXGI_FORMAT_R11G11B10_FLOAT,
        levels: false,
    };
    let view_projection = view.projection * view.world.inverse();
    let mut all = KEPT.lock();
    let index = match all.iter().position(|kept| kept.id == id) {
        Some(index) if all[index].image.desc == desc => index,
        held => {
            // SAFETY: the context belongs to the live device.
            let image = Image::new(&unsafe { ctx.GetDevice() }?, desc)?;
            if let Some(index) = held {
                all.swap_remove(index);
            }
            all.push(Kept {
                id,
                image,
                view_projection,
                frame,
            });
            all.len() - 1
        }
    };
    let kept = &mut all[index];
    kept.view_projection = view_projection;
    kept.frame = frame;
    let corner = D3D11_BOX {
        right: view.size[0],
        bottom: view.size[1],
        back: 1,
        ..Default::default()
    };
    // SAFETY: per this function's contract; the image has the scene's format, and the corner lies on both.
    unsafe {
        ctx.CopySubresourceRegion(
            &kept.image.texture,
            0,
            0,
            0,
            0,
            &scene.m_Texture,
            0,
            Some(&corner),
        );
    }
    Ok(())
}

/// Release every kept scene, for eject.
pub(super) fn release() {
    KEPT.lock().clear();
}

struct Kept {
    id: ViewId,
    image: Image,
    view_projection: Mat4,
    frame: u32,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
