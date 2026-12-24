//! The scene each view last showed, before it was toned, for what the next picture takes from it.

use glam::{Mat4, Vec3};
use jc3gi::graphics_engine::texture::Texture;
use jc3vr_view::views::{ViewCamera, ViewId};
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
    /// The camera that saw it.
    pub(super) camera: ViewCamera,
}

impl Shown {
    /// The X, Y, and W rows that take a place given from `position` to the scene's clip space.
    pub(super) fn rows(&self, position: Vec3) -> [[f32; 4]; 3] {
        rows(seen_from(&self.camera, position))
    }
}

/// The scene `id` last showed, unless that was too many frames before `frame` to still look like it.
pub(super) fn last(id: ViewId, frame: u32) -> Option<Shown> {
    let kept = KEPT.lock();
    let kept = kept.iter().find(|kept| kept.id == id)?;
    let age = frame.wrapping_sub(kept.frame);
    (age <= RENDER.get().views.history_frames).then(|| Shown {
        scene: kept.image.shader_view.clone(),
        camera: kept.camera,
    })
}

/// Keep the corner of `scene` that a view was drawn into as what `id` showed on `frame`, seen by `camera`.
///
/// # Safety
///
/// `ctx` is the caller-locked immediate context, with nothing drawing to `scene`, the engine's live lit
/// scene.
pub(super) unsafe fn keep(
    ctx: &ID3D11DeviceContext,
    scene: &Texture,
    id: ViewId,
    size: [u32; 2],
    camera: ViewCamera,
    frame: u32,
) -> anyhow::Result<()> {
    let desc = ImageDesc {
        size,
        format: DXGI_FORMAT_R11G11B10_FLOAT,
        levels: false,
    };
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
                camera,
                frame,
            });
            all.len() - 1
        }
    };
    let kept = &mut all[index];
    kept.camera = camera;
    kept.frame = frame;
    let corner = D3D11_BOX {
        right: size[0],
        bottom: size[1],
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

/// The transform of a place given from `position` to `camera`'s clip space. The difference of the two
/// positions is exact, where a transform of the world would round it away far from the origin.
fn seen_from(camera: &ViewCamera, position: Vec3) -> Mat4 {
    camera.offset_view_projection() * Mat4::from_translation(position - camera.pose.position)
}

/// The X, Y, and W rows of a transform to clip space.
pub(super) fn rows(transform: Mat4) -> [[f32; 4]; 3] {
    [0, 1, 3].map(|row| transform.row(row).to_array())
}

/// Release every kept scene, for eject.
pub(super) fn release() {
    KEPT.lock().clear();
}

struct Kept {
    id: ViewId,
    image: Image,
    camera: ViewCamera,
    frame: u32,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec4};
    use jc3vr_view::views::Pose;

    use super::*;

    /// A place seen from where the last picture was lies where that picture showed it, to a fraction of a
    /// pixel, however far from the world's origin the two are.
    #[test]
    fn a_place_is_found_in_the_last_picture_far_from_the_origin() {
        let last = ViewCamera {
            pose: Pose {
                position: Vec3::new(7586.867, 1514.683, -4081.876),
                orientation: Quat::from_rotation_y(0.7),
            },
            projection: Mat4::perspective_rh(5.0_f32.to_radians(), 1.0, 10_000.0, 0.1),
        };
        let position = last.pose.position + Vec3::new(0.0625, -0.03125, 0.125);
        let rows = rows(seen_from(&last, position)).map(Vec4::from_array);
        let offset = last.pose.orientation * Vec3::new(0.2, 0.1, -10.0);
        let expected = last.projection * Vec4::new(0.2, 0.1, -10.0, 1.0);
        let place = (offset - (position - last.pose.position)).extend(1.0);
        let [x, y, w] = rows.map(|row| row.dot(place));
        assert!((x / w - expected.x / expected.w).abs() < 1e-4);
        assert!((y / w - expected.y / expected.w).abs() < 1e-4);
    }
}
