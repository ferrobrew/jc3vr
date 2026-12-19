//! The grab hint: while a hand is within reach of a slot on the body, what its grip would take,
//! shown as the game's own icon toward a lower corner of the view at the HUD's distance, so it reads
//! while the hand reaches over the shoulder or to the hip, where neither the slot nor the hand is in
//! view, and stays out of the way of the hands, which rest near the slots in front of the body.
//!
//! A take shows the item's icon: the weapon docked on a socket, the grenade or the C4 charge from
//! its pouch, or the gun a magazine from the belt pouch is for. Letting a held weapon go over a
//! taken socket on the back swaps it for the one docked there, which shows the weapon going in, an
//! arrow, and the weapon coming out, dimmed (`paint`). Above the middle of either, a small label
//! names the socket or pouch. The hint has no backing, only a soft dark halo. Each hand has its
//! own hint, in the lower corner on the side of the body its slot is on (a pouch's on its hand's
//! side), a share of the way to the edge of the field both eyes see as the runtime reports it
//! (`field`, `layout`); two on one side stack.
//!
//! The weapon handling's input tick publishes each hand's hint
//! ([`jc3vr_weapons::controllers::weapons::hud_feed::grab_hint`]), with the icons named by weapon
//! id. The draw reads the icons from the archives ([`crate::hud::game_icons`]), paints a texture
//! per hand when its hint changes, and draws it at the panel's distance, turned with the panel,
//! after the panel, with a short fade. A hint whose icons are not all loaded is not drawn: it never
//! falls back to text.

mod field;
mod layout;
mod paint;

use std::{sync::Arc, time::Instant};

use anyhow::Context as _;
use glam::{Vec3, Vec4};
use jc3gi::graphics_engine::{device::Device, texture::Texture};
use jc3vr_body::controllers::scheme;
use jc3vr_input::frame::Hand;
use jc3vr_view::vr::{MaskStatus, capture_views, render_params, visibility_mask_status};
use jc3vr_weapons::controllers::weapons::hud_feed::{grab_hint as feed, grab_hint::Hint};
pub(crate) use paint::{
    MARKER_TEXELS, TAG_TEXELS, marker as paint_marker, tag as paint_tag, tag_fits,
};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext;

use crate::{
    controllers::summary::glance::fade,
    hud::{
        config::HUD_CONFIG,
        game_icons,
        game_icons::{Image, Lookup},
        gameplay_hints_active,
        grab_hint::{
            field::{EyeField, VisibleField},
            layout::{Placing, View, hint_corners, panel_frame, side},
            paint::{SWAP_TEXELS, TAKE_TEXELS},
        },
        log_once::LogOnce,
        quad::HudQuad,
        target::{HudTarget, KeyedTexture},
        tuning::WORLD_MARKERS,
        world_quads_active,
    },
};

/// Draw the hints for `eye` over `target`, at the distance of the panel drawn this frame and turned
/// with it (`panel`, its corners). Called from the HUD's draw after the panel, with the engine
/// context mutex held.
pub(crate) fn draw(
    context: &ID3D11DeviceContext,
    device: &Device,
    target: &Texture,
    eye: usize,
    panel: Option<[Vec4; 4]>,
) {
    let mut state = STATE.lock();
    if jc3vr_view::stereo::dispatch::first_ui_eye(eye) {
        let cfg = *HUD_CONFIG.lock();
        let active =
            world_quads_active(&cfg) && gameplay_hints_active() && scheme::is_controllers();
        if !active {
            feed::clear();
        }
        state.prepare(context, device, active.then_some(panel).flatten());
    }
    state.draw(context, device, target);
}

static STATE: Mutex<State> = Mutex::new(State::new());

struct State {
    last_prepare: Option<Instant>,
    hands: [HandHint; 2],
    /// The corners' directions last logged, in whole degrees, to log a placement once per change.
    logged: Option<[i32; 4]>,
    gpu: Option<Gpu>,
}

/// One hand's hint as drawn: the hint painted (kept through the fade-out), its opacity, and its
/// corners this frame.
#[derive(Copy, Clone)]
struct HandHint {
    shown: Option<Hint>,
    alpha: f32,
    corners: Option<[Vec4; 4]>,
}

impl HandHint {
    const fn new() -> Self {
        Self {
            shown: None,
            alpha: 0.0,
            corners: None,
        }
    }
}

/// The quad pass and each hand's take and swap textures, created on the first active frame.
struct Gpu {
    quad: HudQuad,
    textures: [HintTextures; 2],
}

impl Gpu {
    fn new(device: &Device) -> anyhow::Result<Self> {
        Ok(Self {
            quad: HudQuad::new(device)?,
            textures: [HintTextures::new(device)?, HintTextures::new(device)?],
        })
    }
}

/// A hand's textures: one sized for a take and one for a swap, each holding the last hint of its
/// kind painted into it.
struct HintTextures {
    take: KeyedTexture<Hint>,
    swap: KeyedTexture<Hint>,
}

impl HintTextures {
    fn new(device: &Device) -> anyhow::Result<Self> {
        Ok(Self {
            take: KeyedTexture::new(device, TAKE_TEXELS)
                .context("creating a grab hint's take texture")?,
            swap: KeyedTexture::new(device, SWAP_TEXELS)
                .context("creating a grab hint's swap texture")?,
        })
    }

    /// The texture `hint` is drawn from.
    fn target(&self, hint: Hint) -> &HudTarget {
        match hint {
            Hint::Take { .. } => self.take.target(),
            Hint::Swap { .. } => self.swap.target(),
        }
    }

    /// Paint `hint` from its loaded `icons`, if its texture does not show it already.
    fn paint(&mut self, context: &ID3D11DeviceContext, hint: Hint, icons: &[Arc<Image>]) {
        match (hint, icons) {
            (Hint::Take { .. }, [icon]) => self
                .take
                .update(context, hint, |_| paint::take(icon, hint.label())),
            (Hint::Swap { .. }, [incoming, outgoing]) => self.swap.update(context, hint, |_| {
                paint::swap(incoming, outgoing, hint.label())
            }),
            _ => {}
        }
    }
}

impl State {
    const fn new() -> Self {
        Self {
            last_prepare: None,
            hands: [HandHint::new(); 2],
            logged: None,
            gpu: None,
        }
    }

    /// Eye 0: advance each hand's hint and fade, repaint what changed, and place the quads toward
    /// the view's lower corners at the panel's distance (`panel`; `None` while the hints are not
    /// drawn).
    fn prepare(
        &mut self,
        context: &ID3D11DeviceContext,
        device: &Device,
        panel: Option<[Vec4; 4]>,
    ) {
        let now = Instant::now();
        let dt = self
            .last_prepare
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
        self.last_prepare = Some(now);
        let Some(frame) = panel.as_ref().and_then(panel_frame) else {
            self.hands = [HandHint::new(); 2];
            return;
        };
        let wanted = feed::fresh(now, WORLD_MARKERS.get().grab_hint.stale());
        if wanted.iter().all(Option::is_none) && self.hands.iter().all(|h| h.alpha <= 0.0) {
            self.hands = [HandHint::new(); 2];
            return;
        }
        if self.gpu.is_none() {
            match Gpu::new(device) {
                Ok(gpu) => self.gpu = Some(gpu),
                Err(e) => {
                    FAILURES.error(&e);
                    return;
                }
            }
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        for hand in Hand::BOTH {
            let state = &mut self.hands[hand.index()];
            // A hint is drawn once all its icons are loaded; until then, or for a missing icon, the
            // hand shows nothing new.
            let ready = wanted[hand.index()].and_then(|hint| {
                let icons: Option<Vec<_>> = hint
                    .icons()
                    .map(|icon| match game_icons::lookup(icon) {
                        Lookup::Ready(image) => Some(image),
                        Lookup::Pending | Lookup::Missing => None,
                    })
                    .collect();
                Some((hint, icons?))
            });
            if let Some((hint, icons)) = &ready {
                gpu.textures[hand.index()].paint(context, *hint, icons);
                state.shown = Some(*hint);
            }
            state.alpha = fade(
                state.alpha,
                ready.is_some(),
                dt,
                WORLD_MARKERS.get().grab_hint.fade_s,
            );
            if state.alpha <= 0.0 {
                state.shown = None;
            }
        }
        let placings = Hand::BOTH.map(|hand| {
            self.hands[hand.index()].shown.map(|hint| Placing {
                size: match hint {
                    Hint::Take { .. } => TAKE_TEXELS,
                    Hint::Swap { .. } => SWAP_TEXELS,
                },
                side: side(hint, hand),
            })
        });
        let head = jc3vr_view::hud::render_camera_pose().map(|(position, _)| position);
        let (Some(head), Some(field)) = (head, visible_field()) else {
            for state in &mut self.hands {
                state.corners = None;
            }
            return;
        };
        self.log_placement(&field);
        let view = View {
            head,
            panel: &frame,
            field: &field,
        };
        let corners = hint_corners(&view, placings);
        for (state, corners) in self.hands.iter_mut().zip(corners) {
            state.corners = corners;
        }
    }

    /// Log where the corners are, in degrees from straight ahead, when they move by a degree or
    /// more: the first hint of a session, or the runtime's field changing.
    fn log_placement(&mut self, field: &VisibleField) {
        let share = WORLD_MARKERS.get().grab_hint.field_share;
        let degrees = |side: Hand| {
            field.lower_corner(side, share).map_or([0, 0], |d: Vec3| {
                [
                    d.x.atan2(-d.z).to_degrees().round() as i32,
                    d.y.clamp(-1.0, 1.0).asin().to_degrees().round() as i32,
                ]
            })
        };
        let ([left_azimuth, left_elevation], [right_azimuth, right_elevation]) =
            (degrees(Hand::Left), degrees(Hand::Right));
        let key = [left_azimuth, left_elevation, right_azimuth, right_elevation];
        if self.logged == Some(key) {
            return;
        }
        self.logged = Some(key);
        tracing::info!(
            target: "hud",
            left_azimuth_deg = left_azimuth,
            left_elevation_deg = left_elevation,
            right_azimuth_deg = right_azimuth,
            right_elevation_deg = right_elevation,
            share_x = share.x,
            share_y = share.y,
            hidden_triangles = field.eyes.iter().map(|eye| eye.hidden.len()).sum::<usize>(),
            "grab hint: the hints sit toward the lower corners of the view both eyes see, in \
             degrees right of and above straight ahead",
        );
    }

    fn draw(&self, context: &ID3D11DeviceContext, device: &Device, target: &Texture) {
        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        for (state, textures) in self.hands.iter().zip(&gpu.textures) {
            let (Some(hint), Some(corners)) = (state.shown, state.corners) else {
                continue;
            };
            if state.alpha > 0.0 {
                gpu.quad.draw_faded(
                    context,
                    device,
                    target,
                    textures.target(hint).color_srv(),
                    &corners,
                    state.alpha,
                );
            }
        }
    }
}

/// The field both eyes see this frame: each eye's located field of view, its turn from the head,
/// and the runtime's hidden-area mesh when it offers one. `None` without a VR frame.
fn visible_field() -> Option<VisibleField> {
    let views = capture_views()?;
    let masks = match visibility_mask_status() {
        MaskStatus::Fetched(masks) => Some(masks),
        _ => None,
    };
    let eye = |index: usize| {
        let turn = render_params(index)?.orientation_delta;
        let (vertices, indices) = masks.as_ref().map_or((&[][..], &[][..]), |masks| {
            (&masks[index].vertices[..], &masks[index].indices[..])
        });
        Some(EyeField::new(
            views.eyes[index].fov,
            turn,
            vertices,
            indices,
        ))
    };
    Some(VisibleField {
        eyes: [eye(0)?, eye(1)?],
    })
}

static FAILURES: LogOnce = LogOnce::new("hud grab hint");

#[cfg(test)]
mod tests {
    use jc3vr_weapons::controllers::{loadout::Socket, weapons::hud_feed::grab_hint::Place};

    use super::*;
    use crate::hud::label;

    /// Every place's name fits across a take's texture, the narrower of the two, with room for its
    /// halo.
    #[test]
    fn every_place_name_fits_its_texture() {
        let places = Socket::ALL.map(Place::Socket).into_iter().chain([
            Place::GrenadePouch,
            Place::C4Pouch,
            Place::MagazinePouch,
        ]);
        for place in places {
            let name = place.name();
            assert!(name.starts_with(|c: char| c.is_uppercase()), "{name}");
            let width = label::rasterise(name, paint::LABEL_PX).width;
            assert!(width + 16 <= TAKE_TEXELS.0, "{name}: {width}");
        }
    }
}
