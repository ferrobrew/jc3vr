//! A client that looks from between the eyes through a narrow field, straight ahead unless the tuning
//! turns it, for checking the facility without anything in the world to show its image.
//!
//! It is off by default (`views.test` in the settings file, and the debug UI's Rendering page). While
//! on, the walk's costs and what its filter kept are logged every `diagnostics.views_interval_s`
//! ([`crate::views`]), and the capture harness's `view` plane holds the image.

use glam::{Mat4, Quat, Vec3};
use jc3vr_view::{
    stereo::center_transform,
    views::{
        Exclude, Pose, ViewClient, ViewExposure, ViewId, ViewQuality, ViewRequest, WorldPick,
        register,
    },
};

use crate::{tuning::RENDER, views::config::VIEWS_CONFIG};

/// Register the client. At startup, before the hooks install.
pub(super) fn install() {
    register(ViewClient {
        id: ViewId::new("test"),
        name: "test view",
        request,
        refine: |request| {
            Some(ViewRequest {
                pose: ahead(),
                ..request
            })
        },
    });
}

fn request() -> Option<ViewRequest> {
    let test = VIEWS_CONFIG.query(|config| config.test.enabled.then(|| config.test.clone()))?;
    let tuning = &RENDER.get().views;
    Some(ViewRequest {
        pose: ahead(),
        fov_y: tuning.test_fov_deg.to_radians(),
        size: [tuning.test_size_px; 2],
        near: None,
        exclude: Exclude {
            player: test.exclude_player,
            model: None,
        },
        zoom: 1.0,
        margin: 0.0,
        rate: 1,
        priority: 0,
        quality: ViewQuality {
            decals: test.decals,
            water: test.water,
            transparents: test.transparents,
            effects: test.effects,
        },
        exposure: ViewExposure::Eyes,
        world: test.world.then(WorldPick::default),
    })
}

/// The eyes' centre camera as the thread calling last saw it rendered, turned about the world's up axis
/// by the tuning's yaw and moved by its offset.
fn ahead() -> Pose {
    let Some(center) = center_transform() else {
        return Pose::IDENTITY;
    };
    let (_, orientation, position) = Mat4::from(center).to_scale_rotation_translation();
    let tuning = &RENDER.get().views;
    let orientation = Quat::from_rotation_y(tuning.test_yaw_deg.to_radians()) * orientation;
    Pose {
        position: position + orientation * Vec3::from_array(tuning.test_offset_m),
        orientation,
    }
}
