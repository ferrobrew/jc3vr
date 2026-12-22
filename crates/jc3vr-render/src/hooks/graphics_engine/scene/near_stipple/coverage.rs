//! Whether the stipple reaches each model the player carries: one log line per model, saying that one of
//! its draws took a stippled pixel shader, or that none has.
//!
//! The ownership test takes a model by its render info, but a scope opens only inside the draws of the
//! render blocks the stipple hooks. A model drawn through another block is the player's and is never
//! stippled, which nothing in the image says until it fills the view, and neither is one whose shader the
//! stipple does not apply to. So a draw that takes a stippled shader marks its model ([`mark`]), and once a frame [`step`] reads the marks against the published models
//! and logs each model once: `a carried model stipples` at its first marked draw, or `no stipple has
//! opened for a carried model` once it has been shown for the tuning's
//! `diagnostics.stipple_unopened_s`, or was put away, without one. A model that was never in view has
//! no draws either; the block types the character hook logs for it tell the two apart.

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use jc3vr_view::hooks::graphics_engine::player_draw::{
    self, CARRIED_INFO_SLOTS, CarriedModel, PlayerDraw,
};
use parking_lot::Mutex;

use crate::tuning::RENDER;

/// Note that a draw of the player's with render info `info` takes a stippled pixel shader.
#[inline]
pub(super) fn mark(draw: PlayerDraw, info: usize) {
    // The published list may change between the lookup and the store, so the mark is the render info
    // itself; a stale place only loses one frame's mark.
    if let Some(index) = draw.carried
        && MARKS[index].load(Ordering::Relaxed) != info
    {
        MARKS[index].store(info, Ordering::Relaxed);
    }
}

/// Read the frame's marks and log what they settle. Called once a frame, on the draw thread, with the
/// stipple on.
pub(super) fn step() {
    let marked: Vec<usize> = MARKS
        .iter()
        .map(|mark| mark.swap(0, Ordering::Relaxed))
        .filter(|&info| info != 0)
        .collect();
    let patience = Duration::from_secs_f32(RENDER.get().diagnostics.stipple_unopened_s);
    let models = player_draw::carried_models();
    let settled = WATCH
        .lock()
        .step(&models, &marked, Instant::now(), patience);
    for (model, settled) in settled {
        let (source, hash) = (model.source.label(), format!("{:#010x}", model.model));
        match settled {
            Settled::Opened { after } => tracing::info!(
                source,
                model = hash,
                after_s = after.as_secs_f32(),
                "near stipple: a carried model stipples"
            ),
            Settled::Unopened { shown, put_away } => tracing::info!(
                source,
                model = hash,
                shown_s = shown.as_secs_f32(),
                put_away,
                "near stipple: no stipple has opened for a carried model: it was not in view, or \
                 is drawn through a render block the stipple does not hook"
            ),
        }
    }
}

/// The render info of the last draw marked for each published model, zero for none.
static MARKS: [AtomicUsize; CARRIED_INFO_SLOTS] =
    [const { AtomicUsize::new(0) }; CARRIED_INFO_SLOTS];

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

/// What was settled for a model.
#[derive(Debug, Copy, Clone, PartialEq)]
enum Settled {
    /// One of its draws took a stippled shader, this long after the model was first carried.
    Opened { after: Duration },
    /// None has, though the model has been set to be drawn for this long, or was put away.
    Unopened { shown: Duration, put_away: bool },
}

/// The models carried now, each until it is put away.
#[derive(Debug)]
struct Watch {
    models: Vec<Watched>,
    last_step: Option<Instant>,
}

#[derive(Debug)]
struct Watched {
    model: CarriedModel,
    since: Instant,
    /// How long the model has been set to be drawn.
    shown: Duration,
    opened: bool,
    /// Whether it has been logged that it has not stippled.
    reported: bool,
}

impl Watch {
    const fn new() -> Self {
        Self {
            models: Vec::new(),
            last_step: None,
        }
    }

    /// Take the `models` carried at `now` and the render infos `marked` since the last step, and return
    /// what is settled by them. A model that moves between sources (a weapon leaving its slot for the
    /// carry set) is the same model.
    fn step(
        &mut self,
        models: &[CarriedModel],
        marked: &[usize],
        now: Instant,
        patience: Duration,
    ) -> Vec<(CarriedModel, Settled)> {
        let dt = self
            .last_step
            .replace(now)
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        let mut settled = Vec::new();
        let same = |a: &CarriedModel, b: &CarriedModel| (a.info, a.model) == (b.info, b.model);
        self.models.retain(|watched| {
            let kept = models.iter().any(|model| same(model, &watched.model));
            if !kept && !watched.opened && !watched.reported && watched.shown > Duration::ZERO {
                settled.push((
                    watched.model,
                    Settled::Unopened {
                        shown: watched.shown,
                        put_away: true,
                    },
                ));
            }
            kept
        });
        for model in models {
            let index = match self
                .models
                .iter()
                .position(|watched| same(&watched.model, model))
            {
                Some(index) => {
                    let watched = &mut self.models[index];
                    if watched.model.shown {
                        watched.shown += dt;
                    }
                    watched.model = *model;
                    index
                }
                None => {
                    self.models.push(Watched {
                        model: *model,
                        since: now,
                        shown: Duration::ZERO,
                        opened: false,
                        reported: false,
                    });
                    self.models.len() - 1
                }
            };
            let watched = &mut self.models[index];
            if watched.opened {
                continue;
            }
            if marked.contains(&model.info) {
                watched.opened = true;
                let after = now.saturating_duration_since(watched.since);
                settled.push((*model, Settled::Opened { after }));
            } else if !watched.reported && watched.shown >= patience {
                watched.reported = true;
                settled.push((
                    *model,
                    Settled::Unopened {
                        shown: watched.shown,
                        put_away: false,
                    },
                ));
            }
        }
        settled
    }
}

#[cfg(test)]
mod tests {
    use jc3vr_view::hooks::graphics_engine::player_draw::CarriedSource;
    use pretty_assertions::assert_eq;

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(20);

    fn model(info: usize, source: CarriedSource, shown: bool) -> CarriedModel {
        CarriedModel {
            info,
            source,
            model: 7,
            shown,
            solid: 0.0,
        }
    }

    /// Step `watch` once a second from `from` for `seconds`, gathering what is settled.
    fn run(
        watch: &mut Watch,
        start: Instant,
        seconds: std::ops::Range<u64>,
        models: &[CarriedModel],
        marked: &[usize],
    ) -> Vec<(CarriedModel, Settled)> {
        seconds
            .flat_map(|s| watch.step(models, marked, start + Duration::from_secs(s), PATIENCE))
            .collect()
    }

    #[test]
    fn a_drawn_model_is_logged_once_and_a_missed_one_after_the_wait() {
        let start = Instant::now();
        let mut watch = Watch::new();
        let membrane = model(0x10, CarriedSource::Wingsuit, true);
        let gun = model(0x20, CarriedSource::KeptWeapon, true);
        let settled = run(&mut watch, start, 0..60, &[membrane, gun], &[0x10]);
        assert_eq!(
            settled,
            [
                (
                    membrane,
                    Settled::Opened {
                        after: Duration::ZERO
                    }
                ),
                (
                    gun,
                    Settled::Unopened {
                        shown: PATIENCE,
                        put_away: false
                    }
                ),
            ]
        );
        // It comes into view after all.
        let settled = run(&mut watch, start, 60..90, &[membrane, gun], &[0x10, 0x20]);
        assert_eq!(
            settled,
            [(
                gun,
                Settled::Opened {
                    after: Duration::from_secs(60)
                }
            )]
        );
    }

    #[test]
    fn a_hidden_model_waits_and_a_model_put_away_is_settled() {
        let start = Instant::now();
        let mut watch = Watch::new();
        let hidden = model(0x10, CarriedSource::Parachute, false);
        let brief = model(0x20, CarriedSource::SlotWeapon, true);
        assert_eq!(run(&mut watch, start, 0..5, &[hidden, brief], &[]), []);
        assert_eq!(
            run(&mut watch, start, 5..100, &[hidden], &[]),
            [(
                brief,
                Settled::Unopened {
                    shown: Duration::from_secs(4),
                    put_away: true
                }
            )]
        );
        assert_eq!(run(&mut watch, start, 100..101, &[], &[]), []);
    }

    /// A weapon that leaves its slot for the carry set keeps its model instance, and is not logged
    /// again.
    #[test]
    fn a_model_that_changes_source_is_the_same_model() {
        let start = Instant::now();
        let mut watch = Watch::new();
        let slot = model(0x10, CarriedSource::SlotWeapon, true);
        assert_eq!(run(&mut watch, start, 0..2, &[slot], &[0x10]).len(), 1);
        let kept = model(0x10, CarriedSource::KeptWeapon, true);
        assert_eq!(run(&mut watch, start, 2..60, &[kept], &[0x10]), []);
    }
}
