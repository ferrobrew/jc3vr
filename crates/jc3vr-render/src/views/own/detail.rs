//! Which level of detail a view shows a model at, and how faded: the choice the engine makes for the
//! eyes in [`ModelInstanceManager::ShowUpdate`], made for another camera and without storing it, since
//! what is stored is the eyes'.
//!
//! [`ModelInstanceManager::ShowUpdate`]: jc3gi::graphics_engine::model_instance::ModelInstanceManager::ShowUpdate

use jc3gi::graphics_engine::model_instance::{ModelInstance, ModelInstanceFlags};

/// A model instance as far as its level of detail goes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shown {
    pub(super) flags: ModelInstanceFlags,
    pub(super) lod_state: u16,
    /// The instance's fade, 255 for fully shown.
    pub(super) alpha: u8,
}

/// A level of detail, and how far the instance is through it towards the next, 255 for all the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Level {
    pub(super) index: u8,
    pub(super) fraction: u8,
    /// Whether it is the last level the instance has before it is clipped.
    pub(super) last: bool,
}

/// The level `instance` shows at `sq_distance`, scaled so that `distances` are the squared distances its
/// levels end at, or `None` when it is too far to be drawn.
pub(super) fn level(instance: Shown, sq_distance: f32, distances: &[f32; 5]) -> Option<Level> {
    let field = |shift: u16| (instance.lod_state >> shift & ModelInstance::LOD_MASK) as u8;
    let count = field(ModelInstance::LOD_COUNT_SHIFT).min(distances.len() as u8);
    let last = count.checked_sub(1)?;
    let clipped = instance
        .flags
        .contains(ModelInstanceFlags::FLAG_CLIPONDISTANCE);
    if clipped && sq_distance > distances[usize::from(last)] {
        return None;
    }
    let (index, fraction) = if instance.flags.contains(ModelInstanceFlags::FLAG_UPDATELOD) {
        let band = distances.iter().take_while(|&&end| sq_distance >= end);
        let index = band.count() as u8;
        if index > last {
            (last, 0)
        } else {
            let start = index
                .checked_sub(1)
                .map_or(0.0, |before| distances[usize::from(before)]);
            let end = distances[usize::from(index)];
            let through = (sq_distance - start) / (end - start);
            (index, (through * 255.0) as u8)
        }
    } else {
        (
            field(ModelInstance::LOD_SHIFT),
            instance.lod_state.to_le_bytes()[0],
        )
    };
    Some(Level {
        index,
        fraction,
        last: clipped && index == last,
    })
}

/// The fade to give `instance` for a view that shows it at `level`, or `None` to leave it as it is.
/// `ends` is whether nothing is shown past the level.
///
/// The fade is one for every camera. The eyes' distance decides it, and leaves a model they see last at
/// the edge of its range almost gone, so a view that sees the model from nearer raises it. A view never
/// lowers it, and never touches a fade that is not the distance's.
pub(super) fn raised_alpha(instance: Shown, level: Level, ends: bool) -> Option<u8> {
    let by_distance = instance
        .flags
        .contains(ModelInstanceFlags::CURRENTLY_LODFADING)
        && !instance
            .flags
            .intersects(ModelInstanceFlags::CLIP_OUT_LOD | ModelInstanceFlags::CURRENTLY_FADING);
    if !by_distance {
        return None;
    }
    let shown = if ends {
        (2.0 - f32::from(level.fraction) / 127.5).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let alpha = (shown * 255.0) as u8;
    (alpha > instance.alpha).then_some(alpha)
}

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    const DISTANCES: [f32; 5] = [100.0, 625.0, 2_500.0, 10_000.0, 250_000.0];

    fn shown(count: u16, flags: ModelInstanceFlags) -> Shown {
        Shown {
            flags,
            lod_state: count << ModelInstance::LOD_COUNT_SHIFT
                | 1 << ModelInstance::LOD_SHIFT
                | 0x40,
            alpha: 255,
        }
    }

    const UPDATED: ModelInstanceFlags = ModelInstanceFlags::FLAG_UPDATELOD;
    const CLIPPED: ModelInstanceFlags = ModelInstanceFlags::FLAG_CLIPONDISTANCE;

    #[test_case(0.0, 0, 0; "at the camera")]
    #[test_case(50.0, 0, 127; "half through the first")]
    #[test_case(100.0, 1, 0; "where the second starts")]
    #[test_case(5_000.0, 3, 85; "a third through the fourth")]
    #[test_case(300_000.0, 4, 0; "past the last")]
    fn the_level_follows_the_distance(sq_distance: f32, index: u8, fraction: u8) {
        let level = level(shown(5, UPDATED), sq_distance, &DISTANCES).unwrap();
        assert_eq!((level.index, level.fraction), (index, fraction));
    }

    #[test]
    fn a_model_has_no_level_past_its_last() {
        let two = level(shown(2, UPDATED), 5_000.0, &DISTANCES).unwrap();
        assert_eq!((two.index, two.last), (1, false));
        assert_eq!(level(shown(2, UPDATED | CLIPPED), 700.0, &DISTANCES), None);
        assert!(
            level(shown(2, UPDATED | CLIPPED), 600.0, &DISTANCES)
                .unwrap()
                .last
        );
        assert_eq!(level(shown(0, UPDATED), 1.0, &DISTANCES), None);
    }

    #[test]
    fn a_level_the_game_holds_is_kept() {
        let held = level(shown(5, CLIPPED), 5_000.0, &DISTANCES).unwrap();
        assert_eq!((held.index, held.fraction), (1, 0x40));
    }

    #[test]
    fn a_view_raises_only_the_distances_own_fade() {
        let faded = |flags, alpha| Shown {
            alpha,
            ..shown(2, flags)
        };
        let fading = UPDATED | CLIPPED | ModelInstanceFlags::CURRENTLY_LODFADING;
        let near = level(faded(fading, 5), 150.0, &DISTANCES).unwrap();
        assert_eq!(raised_alpha(faded(fading, 5), near, true), Some(255));
        let far = level(faded(fading, 200), 600.0, &DISTANCES).unwrap();
        assert_eq!(raised_alpha(faded(fading, 200), far, true), None);
        assert_eq!(raised_alpha(faded(fading, 200), far, false), Some(255));
        assert_eq!(raised_alpha(faded(UPDATED, 5), near, true), None);
        let queued = fading | ModelInstanceFlags::CURRENTLY_FADING;
        assert_eq!(raised_alpha(faded(queued, 5), near, true), None);
    }
}
