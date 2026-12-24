//! The constant buffer the stippled shaders read ([`dxbc_stereo::StippleConstants`]): each eye's view
//! rays, the eyes' boundary, and the band as far as the draw's model takes it.
//!
//! The contents change only with the eye, the projection, the band, and how solid a model is held, so
//! each distinct set is one immutable buffer, kept and bound again. The player's own body adds the
//! hands kept whole, on a gun being aimed, whose places change every frame, and the set with them. A model easing between solid and
//! stippled does so in [`SOLID_STEPS`] steps, one for each of the pattern's thresholds, which bounds
//! the sets. The rays leave out the sub-pixel jitter, which would otherwise make a new set each frame
//! for less than a pixel's difference.

use std::{mem::size_of, ptr};

use dxbc_stereo::{
    EyeRays, EyeWindow, STIPPLE_CB_REGISTER, STIPPLE_CB_ROWS, SolidBall, SolidReach, StippleBand,
    StippleConstants,
};
use glam::{Mat4, Vec3};
use jc3gi::graphics_engine::graphics_engine::{GraphicsEngine, HContext_t};
use jc3vr_view::{
    hooks::graphics_engine::player_draw::{self, PlayerDraw, SolidHand},
    stereo::{
        draw_index, engine_context::EngineContext, layout::double_wide_active, per_eye_render_size,
    },
    vr::render_params,
};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BUFFER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_USAGE_IMMUTABLE,
    ID3D11Buffer, ID3D11Device,
};

use crate::tuning::RENDER;

/// Bind the constants of the player's `draw` on `ctx`. Whether the draw is to be stippled: not when
/// its model is held wholly solid, nor when the constants cannot be bound.
pub(super) fn bind(ctx: *mut HContext_t, draw: PlayerDraw) -> bool {
    let step = (draw.solid.clamp(0.0, 1.0) * SOLID_STEPS).round();
    if step >= SOLID_STEPS || !is_immediate(ctx) {
        return false;
    }
    let (eyes, boundary) = eyes();
    let rows = StippleConstants {
        eyes,
        boundary,
        band: band().eased_solid(step / SOLID_STEPS),
        balls: balls(draw),
        reach: reach(),
    }
    .rows();
    EngineContext::get().is_some_and(|context| {
        context.with_lock(|ctx| {
            // SAFETY: the live immediate context, whose device creates the buffer.
            let buffer = BUFFERS.lock().get(rows, || unsafe {
                let device = ctx.GetDevice()?;
                create(&device, &rows)
            });
            match buffer {
                Ok(buffer) => {
                    // SAFETY: the engine's immediate context, under its own lock.
                    unsafe { ctx.PSSetConstantBuffers(STIPPLE_CB_REGISTER, Some(&[Some(buffer)])) };
                    true
                }
                Err(error) => {
                    super::warn_once(
                        &super::BUILD_WARNED,
                        &format!("near stipple: creating a constant buffer: {error}"),
                    );
                    false
                }
            }
        })
    })
}

/// Drop the buffers.
pub(super) fn release() {
    BUFFERS.lock().entries.clear();
}

/// How many steps a model's solidity is taken in: the pattern has as many thresholds, so a finer step
/// changes no pixel at the closest distance.
const SOLID_STEPS: f32 = 16.0;

/// The most buffers kept: both eyes at every step of solidity, and as many again for a live edit of
/// the band.
const MAX_BUFFERS: usize = 64;

type Rows = [[f32; 4]; STIPPLE_CB_ROWS];

/// Whether `ctx` is the engine's immediate context, which [`EngineContext`] binds on.
fn is_immediate(ctx: *mut HContext_t) -> bool {
    // SAFETY: the engine singletons are stable once a draw runs; each pointer is null-checked.
    unsafe { GraphicsEngine::get().and_then(|engine| engine.m_Device.as_ref()) }
        .is_some_and(|device| ptr::eq(device.m_Context.cast::<HContext_t>(), ctx))
}

/// The band [`RENDER`] sets.
fn band() -> StippleBand {
    let tuning = &RENDER.get().near_stipple;
    StippleBand {
        opaque_from_m: tuning.opaque_from_m,
        stippled_within_m: tuning.stippled_within_m,
        min_coverage: tuning.min_coverage,
    }
}

/// How far around a hand kept whole the stipple is held back.
fn reach() -> SolidReach {
    let tuning = &RENDER.get().near_stipple;
    SolidReach {
        whole_m: tuning.hand_whole_m,
        none_m: tuning.hand_none_m,
    }
}

/// The hands kept whole in the view of each eye the dispatch draws, as [`eyes`] has the eyes. Only
/// the player's own body has hands: what they carry is held solid as a model.
fn balls(draw: PlayerDraw) -> [[SolidBall; 2]; 2] {
    let Some(hands) = draw
        .carried
        .is_none()
        .then(player_draw::solid_hands)
        .flatten()
    else {
        return [[SolidBall::NONE; 2]; 2];
    };
    let seen_by = |eye: usize| {
        let eye =
            render_params(eye).map_or(Mat4::IDENTITY, |params| params.resolve(Mat4::IDENTITY));
        ball_in(eye, hands)
    };
    if double_wide_active() {
        [seen_by(0), seen_by(1)]
    } else {
        [seen_by(draw_index()); 2]
    }
}

/// `hands`, placed from the render camera, in the view of the eye that is at `eye` from it.
fn ball_in(eye: Mat4, hands: [SolidHand; 2]) -> [SolidBall; 2] {
    let to_eye = eye.inverse();
    hands.map(|hand| {
        let [right, up, ahead] = hand.from_camera.to_array();
        let at = to_eye.transform_point3(Vec3::new(right, up, -ahead));
        SolidBall {
            centre: [at.x, at.y, -at.z],
            solid: hand.solid,
        }
    })
}

/// The view rays of the eyes the dispatch draws, and the first column of the right eye's half where
/// the target holds both.
fn eyes() -> ([EyeRays; 2], Option<f32>) {
    let Some((width, height)) = per_eye_render_size() else {
        return ([EyeRays::AXIAL; 2], None);
    };
    let (width, height) = (width as f32, height as f32);
    let rays = |eye: usize, left: f32| {
        render_params(eye).map_or(EyeRays::AXIAL, |params| {
            rays_of(
                params.unjittered_projection_reverse_z(),
                EyeWindow {
                    left,
                    top: 0.0,
                    width,
                    height,
                },
            )
        })
    };
    if double_wide_active() {
        ([rays(0, 0.0), rays(1, width)], Some(width))
    } else {
        ([rays(draw_index(), 0.0); 2], None)
    }
}

/// The rays of `projection` over `window`.
fn rays_of(projection: Mat4, window: EyeWindow) -> EyeRays {
    EyeRays::new(
        [projection.x_axis.x, projection.y_axis.y],
        [projection.z_axis.x, projection.z_axis.y],
        window,
    )
}

fn create(device: &ID3D11Device, rows: &Rows) -> windows::core::Result<ID3D11Buffer> {
    let mut buffer = None;
    // SAFETY: a valid description of an immutable buffer with its whole contents, which the runtime
    // copies.
    unsafe {
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Rows>() as u32,
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: rows.as_ptr().cast(),
                ..Default::default()
            }),
            Some(&mut buffer),
        )?
    };
    buffer.ok_or_else(windows::core::Error::empty)
}

/// The buffers made, by the bits of their contents.
struct Buffers {
    entries: Vec<([[u32; 4]; STIPPLE_CB_ROWS], ID3D11Buffer)>,
}

impl Buffers {
    /// The buffer that holds `rows`, made with `create` when there is none.
    fn get(
        &mut self,
        rows: Rows,
        create: impl FnOnce() -> windows::core::Result<ID3D11Buffer>,
    ) -> windows::core::Result<ID3D11Buffer> {
        let key = rows.map(|row| row.map(f32::to_bits));
        if let Some((_, buffer)) = self.entries.iter().find(|(held, _)| *held == key) {
            return Ok(buffer.clone());
        }
        let buffer = create()?;
        if self.entries.len() >= MAX_BUFFERS {
            self.entries.clear();
        }
        self.entries.push((key, buffer.clone()));
        Ok(buffer)
    }
}

static BUFFERS: Mutex<Buffers> = Mutex::new(Buffers {
    entries: Vec::new(),
});

#[cfg(test)]
mod tests {
    use glam::Vec4;
    use jc3vr_view::vr::projection::{Fov, OffAxisProjection};

    use super::*;

    /// A hand ahead of the camera is a little to the left in the right eye's view and to the right in
    /// the left eye's, at the same distance ahead.
    #[test]
    fn a_hand_is_placed_in_each_eyes_view() {
        let hands = [
            SolidHand {
                from_camera: Vec3::new(0.05, -0.1, 0.3),
                solid: 0.5,
            },
            SolidHand::default(),
        ];
        for side in [-1.0, 1.0] {
            let eye = Mat4::from_translation(Vec3::X * 0.032 * side);
            let [hand, none] = ball_in(eye, hands);
            assert!((hand.centre[0] - (0.05 - 0.032 * side)).abs() < 1e-6);
            assert_eq!([hand.centre[1], hand.centre[2]], [-0.1, 0.3]);
            assert_eq!([hand.solid, none.solid], [0.5, 0.0]);
        }
    }

    /// A still point's distance from the eye holds as the head turns to put it anywhere in the view,
    /// where its view depth does not: at the edge of a headset's view the depth of a point 25 cm away
    /// falls to where the band is half faded.
    #[test]
    fn the_distance_holds_across_a_headsets_view() {
        let fov = Fov {
            left: -52f32.to_radians(),
            right: 46f32.to_radians(),
            up: 50f32.to_radians(),
            down: -50f32.to_radians(),
        };
        let projection = Mat4::from(OffAxisProjection::new(fov, 0.02, 40_000.0).reverse_z);
        let window = EyeWindow {
            left: 2016.0,
            top: 0.0,
            width: 2016.0,
            height: 2240.0,
        };
        let rays = rays_of(projection, window);
        let mut depths = Vec::new();
        for (yaw, pitch) in [
            (0f32, 0f32),
            (-50.0, 0.0),
            (45.0, 0.0),
            (30.0, 40.0),
            (-40.0, -35.0),
        ] {
            let turn = glam::Quat::from_euler(
                glam::EulerRot::YXZ,
                -yaw.to_radians(),
                pitch.to_radians(),
                0.0,
            );
            let point = turn * Vec3::NEG_Z * 0.25;
            let clip: Vec4 = projection * point.extend(1.0);
            let x = window.left + (clip.x / clip.w * 0.5 + 0.5) * window.width;
            let y = (0.5 - clip.y / clip.w * 0.5) * window.height;
            let distance = rays.distance(x, y, clip.w);
            assert!((distance - 0.25).abs() < 1e-4, "{yaw} {pitch}: {distance}");
            depths.push(clip.w);
        }
        let nearest = depths.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(nearest < 0.17, "{nearest}");
    }
}
