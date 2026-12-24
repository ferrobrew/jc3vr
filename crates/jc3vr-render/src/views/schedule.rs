//! Which of the views asked for is drawn on a frame: one at most, so a frame's cost is bounded by the
//! dearest view and not by their sum.

/// A view asked for on this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub(super) priority: i32,
    /// The view is drawn at most once every this many frames.
    pub(super) rate: u32,
    /// The frames since it was last drawn, or `None` when it never was.
    pub(super) age: Option<u32>,
}

/// The place in `candidates` of the view to draw, if one is due.
///
/// A view past `max_age` frames goes before every one that is not, so a low priority slows a view
/// down without stopping it. Otherwise the highest priority goes first, and among equals the one that
/// has waited longest, then the first in order.
pub(super) fn next(candidates: &[Option<Candidate>], max_age: u32) -> Option<usize> {
    let rank = |candidate: &Candidate| {
        let age = candidate.age.unwrap_or(u32::MAX);
        // A view its own rate holds back this long is not late.
        let overdue = age >= max_age.max(candidate.rate);
        (overdue, if overdue { 0 } else { candidate.priority }, age)
    };
    candidates
        .iter()
        .enumerate()
        // The last of equals is kept.
        .rev()
        .filter_map(|(index, candidate)| Some((index, candidate.as_ref()?)))
        .filter(|(_, candidate)| candidate.age.is_none_or(|age| age >= candidate.rate))
        .max_by_key(|(_, candidate)| rank(candidate))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_AGE: u32 = 6;

    fn view(priority: i32, rate: u32, age: u32) -> Option<Candidate> {
        Some(Candidate {
            priority,
            rate,
            age: Some(age),
        })
    }

    #[test]
    fn the_highest_priority_goes_first_and_equals_take_turns() {
        assert_eq!(next(&[view(0, 1, 3), view(5, 1, 1)], MAX_AGE), Some(1));
        assert_eq!(next(&[view(1, 1, 1), view(1, 1, 2)], MAX_AGE), Some(1));
        assert_eq!(next(&[view(1, 1, 1), view(1, 1, 1)], MAX_AGE), Some(0));
        assert_eq!(next(&[None, view(0, 1, 1), None], MAX_AGE), Some(1));
        assert_eq!(next(&[None, None], MAX_AGE), None);
    }

    #[test]
    fn a_view_waits_for_its_rate() {
        assert_eq!(next(&[view(0, 3, 2)], MAX_AGE), None);
        assert_eq!(next(&[view(0, 3, 3)], MAX_AGE), Some(0));
        assert_eq!(next(&[view(9, 3, 1), view(0, 1, 1)], MAX_AGE), Some(1));
    }

    #[test]
    fn a_view_never_drawn_is_due() {
        let new = Some(Candidate {
            priority: 0,
            rate: 4,
            age: None,
        });
        assert_eq!(next(&[view(9, 1, 1), new], MAX_AGE), Some(1));
    }

    /// A low-priority view beside one asked for every frame is drawn every `MAX_AGE` frames, and the
    /// other takes the rest.
    #[test]
    fn a_low_priority_view_still_updates() {
        let mut ages = [1, 1];
        let mut drawn = [0, 0];
        for _ in 0..70 {
            let chosen = next(&[view(9, 1, ages[0]), view(0, 1, ages[1])], MAX_AGE).unwrap();
            drawn[chosen] += 1;
            for (index, age) in ages.iter_mut().enumerate() {
                *age = if index == chosen { 1 } else { *age + 1 };
            }
        }
        assert!((8..=12).contains(&drawn[1]), "{drawn:?}");
    }
}
