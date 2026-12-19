//! Where the hints sit: toward the lower corners of the field both eyes see (`field`), each on the
//! side of the body its place is on, at the floating panel's distance and turned with the panel, so
//! a hint shows at the edge of the view while a hand is at a slot, out of the way of the hands'
//! resting place in front of the body, and the player can look at it to read it.

use glam::{Vec3, Vec4};
use jc3vr_input::frame::Hand;
use jc3vr_weapons::controllers::{
    loadout::Socket,
    weapons::hud_feed::grab_hint::{Hint, Place},
};

use crate::hud::{
    anchored::place::facing_corners,
    grab_hint::{field::VisibleField, paint::ICON_ROW_TEXELS},
    tuning::WORLD_MARKERS,
};

/// The panel's plane, from its world corners.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PanelFrame {
    pub centre: Vec3,
    /// Unit vectors along the panel's width and height.
    pub right: Vec3,
    pub up: Vec3,
    /// The panel's height, metres.
    pub height: f32,
}

/// The panel's plane from its corners (top left, top right, bottom left, bottom right, as the quad
/// pass takes them), or `None` for a degenerate panel.
pub(crate) fn panel_frame(corners: &[Vec4; 4]) -> Option<PanelFrame> {
    let [tl, tr, bl, br] = corners.map(|c| c.truncate());
    let centre = (tl + tr + bl + br) * 0.25;
    let up = tl - bl;
    let height = up.length();
    let frame = PanelFrame {
        centre,
        right: (tr - tl).try_normalize()?,
        up: up.try_normalize()?,
        height,
    };
    (height > 0.0 && centre.is_finite()).then_some(frame)
}

/// The side of the view a hint goes to: the side of the body its place is on, and for a pouch,
/// which has no side of its own here, the side of the hand reaching for it.
pub(crate) fn side(hint: Hint, hand: Hand) -> Hand {
    let (Hint::Take { place, .. } | Hint::Swap { place, .. }) = hint;
    match place {
        Place::Socket(Socket::Hip(side) | Socket::Shoulder(side)) => side,
        Place::GrenadePouch | Place::C4Pouch | Place::MagazinePouch => hand,
    }
}

/// One hint to place: its texture's size in texels and the side of the view it goes to.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Placing {
    pub size: (u32, u32),
    pub side: Hand,
}

/// The view the hints are placed in: the head, the panel's plane (whose turn they share), and the
/// field both eyes see.
pub(crate) struct View<'a> {
    pub head: Vec3,
    pub panel: &'a PanelFrame,
    pub field: &'a VisibleField,
}

/// The corners of each hand's hint, by hand index, by the tuning's `grab_hint` section. Each hint's
/// icons' row is centred on the direction toward the field's lower corner on its side
/// ([`VisibleField::lower_corner`] at `field_share`), at the panel's distance, facing the head, the
/// label rising above it; a second hint on the same side stands above the first, `gap` apart, the
/// hand on that side keeping the corner. The icons' row of every hint is `height` of the panel's
/// height tall, so the textures share one scale. `None` for a hand without a hint, or when the view
/// leaves no place for it.
pub(crate) fn hint_corners(view: &View, hints: [Option<Placing>; 2]) -> [Option<[Vec4; 4]>; 2] {
    let tuning = &WORLD_MARKERS.get().grab_hint;
    let mut corners = [None; 2];
    let to_panel = view.panel.centre - view.head;
    let distance = to_panel.length();
    let Some(forward) = to_panel.try_normalize() else {
        return corners;
    };
    let (right, up) = (view.panel.right, view.panel.up);
    // The head's space as the panel is turned: +X along the panel's width, +Y up its height, and -Z
    // toward it.
    let to_world = |d: Vec3| right * d.x + up * d.y - forward * d.z;
    let texel = view.panel.height * tuning.height / ICON_ROW_TEXELS as f32;
    let icon_row = view.panel.height * tuning.height;
    let gap = view.panel.height * tuning.gap;
    for side in Hand::BOTH {
        let Some(corner) = view.field.lower_corner(side, tuning.field_share) else {
            continue;
        };
        let anchor = view.head + to_world(corner) * distance;
        // The side's hints share one plane, facing the head from the corner.
        let Some([tl, tr, bl, _]) = facing_corners(anchor, view.head, up, 1.0, 1.0) else {
            continue;
        };
        let (across, upward) = (tr - tl, tl - bl);
        // The hand on this side keeps the corner; the other stands above it.
        let mut below: Option<(Vec3, f32)> = None;
        for hand in [side, side.other()] {
            let Some(placing) = hints[hand.index()].filter(|p| p.side == side) else {
                continue;
            };
            let (w, h) = placing.size;
            if w == 0 || h == 0 {
                continue;
            }
            let (width, height) = (w as f32 * texel, h as f32 * texel);
            let centre = match below {
                // The icons' row stays on the corner; whatever the texture has above it rises.
                None => anchor + upward * ((height - icon_row) * 0.5),
                Some((centre, below_height)) => {
                    centre + upward * ((below_height + height) * 0.5 + gap)
                }
            };
            let (r, u) = (across * (width * 0.5), upward * (height * 0.5));
            corners[hand.index()] = Some(
                [
                    centre - r + u,
                    centre + r + u,
                    centre - r - u,
                    centre + r - u,
                ]
                .map(|c| c.extend(1.0)),
            );
            below = Some((centre, height));
        }
    }
    corners
}

#[cfg(test)]
mod tests {
    use glam::Quat;
    use jc3vr_weapons::controllers::weapons::hud_feed::IconId;

    use super::*;
    use crate::hud::{
        grab_hint::field::{EyeField, direction},
        tuning::GrabHintTuning,
    };

    fn tuning() -> &'static GrabHintTuning {
        &WORLD_MARKERS.get().grab_hint
    }

    fn frame() -> PanelFrame {
        // A panel 2 m tall, 3 m in front, facing the origin.
        panel_frame(&[
            Vec4::new(-1.5, 1.0, -3.0, 1.0),
            Vec4::new(1.5, 1.0, -3.0, 1.0),
            Vec4::new(-1.5, -1.0, -3.0, 1.0),
            Vec4::new(1.5, -1.0, -3.0, 1.0),
        ])
        .unwrap()
    }

    /// Two parallel eyes seeing 45 degrees each way.
    fn field() -> VisibleField {
        let half = 45_f32.to_radians();
        let eye = || EyeField::new([-half, half, half, -half], Quat::IDENTITY, &[], &[]);
        VisibleField {
            eyes: [eye(), eye()],
        }
    }

    fn centre(corners: &[Vec4; 4]) -> Vec3 {
        corners.iter().map(|c| c.truncate()).sum::<Vec3>() * 0.25
    }

    /// A texture whose icons' row is `aspect` times as wide as it is tall, with `label` texels
    /// above it.
    fn size(aspect: f32, label: u32) -> (u32, u32) {
        (
            (aspect * ICON_ROW_TEXELS as f32).round() as u32,
            ICON_ROW_TEXELS + label,
        )
    }

    fn placing(side: Hand) -> Option<Placing> {
        Some(Placing {
            size: size(2.0, 0),
            side,
        })
    }

    fn corners(hints: [Option<Placing>; 2]) -> [Option<[Vec4; 4]>; 2] {
        let (frame, field) = (frame(), field());
        hint_corners(
            &View {
                head: Vec3::ZERO,
                panel: &frame,
                field: &field,
            },
            hints,
        )
    }

    #[test]
    fn the_panel_frame_reads_the_corners() {
        let frame = frame();
        assert_eq!(frame.centre, Vec3::new(0.0, 0.0, -3.0));
        assert_eq!(frame.right, Vec3::X);
        assert_eq!(frame.up, Vec3::Y);
        assert_eq!(frame.height, 2.0);
        assert!(panel_frame(&[Vec4::ZERO; 4]).is_none());
    }

    /// A lone hint sits on its side's lower corner of the field, at the panel's distance, facing
    /// the head, its icons' row the tuned share of the panel's height.
    #[test]
    fn a_lone_hint_sits_toward_its_sides_lower_corner() {
        let share = tuning().field_share;
        for (side, sign) in [(Hand::Left, -1.0), (Hand::Right, 1.0)] {
            let [left, right] = corners([placing(side), None]);
            assert!(right.is_none());
            let quad = left.unwrap();
            let c = centre(&quad);
            assert!((c.length() - 3.0).abs() < 1e-4, "{c}");
            let expected = direction(
                sign * 45_f32.to_radians() * share.x,
                -45_f32.to_radians() * share.y,
            ) * 3.0;
            assert!(c.abs_diff_eq(expected, 2e-3), "{c} {expected}");
            let height = (quad[0] - quad[2]).length();
            let width = (quad[1] - quad[0]).length();
            assert!((height - 2.0 * tuning().height).abs() < 1e-5);
            assert!((width - 2.0 * height).abs() < 1e-2);
            // Facing the head.
            let [tl, tr, bl, _] = quad.map(|c| c.truncate());
            let normal = (tr - tl).cross(tl - bl).normalize();
            assert!(normal.abs_diff_eq(-c.normalize(), 1e-4), "{normal}");
        }
    }

    /// A label above the icons makes the quad taller upward: the icons' row keeps its place.
    #[test]
    fn a_label_rises_above_the_icons_row() {
        let plain = corners([placing(Hand::Left), None])[0].unwrap();
        let labelled = corners([
            Some(Placing {
                size: size(2.0, ICON_ROW_TEXELS / 2),
                side: Hand::Left,
            }),
            None,
        ])[0]
            .unwrap();
        assert!(plain[2].abs_diff_eq(labelled[2], 1e-4));
        let rise = (labelled[0] - labelled[2]).length() - (plain[0] - plain[2]).length();
        assert!((rise - tuning().height).abs() < 1e-4, "{rise}");
    }

    #[test]
    fn two_hints_on_their_own_sides_sit_in_their_own_corners() {
        let [left, right] = corners([placing(Hand::Left), placing(Hand::Right)]);
        let (left, right) = (centre(&left.unwrap()), centre(&right.unwrap()));
        assert!(left.x < 0.0 && right.x > 0.0);
        assert!((left.x + right.x).abs() < 1e-4);
        assert!((left.y - right.y).abs() < 1e-4);
    }

    /// Both hands at slots on one side: the hand on that side keeps the corner, the other's hint
    /// stands above it with the gap between.
    #[test]
    fn two_hints_on_one_side_stack() {
        let [left, right] = corners([placing(Hand::Left), placing(Hand::Left)]);
        let (left, right) = (left.unwrap(), right.unwrap());
        let alone = corners([placing(Hand::Left), None])[0].unwrap();
        assert!(centre(&left).abs_diff_eq(centre(&alone), 1e-5));
        assert!(centre(&right).y > centre(&left).y);
        // The upper hint's bottom edge is the gap above the lower's top edge, in their plane.
        let upward = (left[0] - left[2]).truncate().normalize();
        let gap = (right[2] - left[0]).truncate();
        assert!(gap.abs_diff_eq(upward * 2.0 * tuning().gap, 1e-4), "{gap}");
    }

    #[test]
    fn a_hint_goes_to_its_places_side() {
        let take = |place| Hint::Take {
            icon: IconId(1),
            place,
        };
        assert_eq!(
            side(take(Place::Socket(Socket::Hip(Hand::Left))), Hand::Right),
            Hand::Left
        );
        assert_eq!(
            side(
                take(Place::Socket(Socket::Shoulder(Hand::Right))),
                Hand::Left
            ),
            Hand::Right
        );
        assert_eq!(side(take(Place::GrenadePouch), Hand::Left), Hand::Left);
        assert_eq!(side(take(Place::MagazinePouch), Hand::Right), Hand::Right);
    }

    #[test]
    fn no_hint_or_no_room_has_no_corners() {
        assert_eq!(corners([None, None]), [None, None]);
        assert_eq!(
            corners([
                Some(Placing {
                    size: (0, 10),
                    side: Hand::Left
                }),
                None
            ]),
            [None, None]
        );
        let (frame, field) = (frame(), field());
        let at_panel = View {
            head: frame.centre,
            panel: &frame,
            field: &field,
        };
        assert_eq!(
            hint_corners(&at_panel, [placing(Hand::Left), None]),
            [None, None]
        );
    }
}
