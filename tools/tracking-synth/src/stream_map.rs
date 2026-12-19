//! Where a take's stream frames sit on the recording's clock.
//!
//! A stream frame's image is the game frame `frame_map.jsonl` names for it, which is not the game
//! frame in flight when the stream frame was written: the recorder reads each frame back a few
//! frames after the game drew it, and repeats the last image when the game was late. Placing a
//! stream frame by its index (the video's start plus `n / rate`) puts its image tens of
//! milliseconds ahead of the tracking it depicts. [`StreamMap`] names each stream frame's game
//! frame and that game frame's predicted display time, and [`GameClock`] turns the display time
//! into the recording's clock through the tracked frames, which carry both. [`ImageTimes`] goes the
//! other way, from a recording time to the stream frame the video shows then.

use serde::Deserialize;
use tracking_format::Frame;

use crate::rig_eval::VideoClock;

/// What one stream frame shows.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Shown {
    /// The game frame whose image the stream frame carries.
    pub game_frame: u64,
    /// Whether the stream repeated the image of the frame before it, because the game was late.
    pub repeat: bool,
}

/// The take's stream frames against its game frames, from `frame_map.jsonl`, `frames.jsonl`, and
/// `stream.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamMap {
    /// The stream's frame rate, frames per second.
    rate: f64,
    /// What each stream frame shows, by stream frame.
    shown: Vec<Shown>,
    /// Each game frame's predicted display time, nanoseconds, by game frame.
    display_ns: Vec<Option<i64>>,
}

impl StreamMap {
    /// Read the three sidecar files' text. The frame map may end in a line the crash cut short, and
    /// stops there. `None` when `stream.json` has no frame rate or the map holds no frame.
    pub fn parse(frame_map_jsonl: &str, frames_jsonl: &str, stream_json: &str) -> Option<Self> {
        let rate = frame_rate(stream_json)?;
        let shown: Vec<Shown> = frame_map_jsonl
            .lines()
            .map_while(|line| serde_json::from_str::<MapLine>(line).ok())
            .map(|line| Shown {
                game_frame: line.frame,
                repeat: line.repeat,
            })
            .collect();
        if shown.is_empty() {
            return None;
        }
        let mut display_ns: Vec<Option<i64>> = Vec::new();
        for line in frames_jsonl.lines() {
            let Ok(line) = serde_json::from_str::<FrameLine>(line) else {
                continue;
            };
            let Some(display) = line.predicted_display_time_ns else {
                continue;
            };
            let index = line.frame as usize;
            if display_ns.len() <= index {
                display_ns.resize(index + 1, None);
            }
            display_ns[index] = Some(display);
        }
        Some(Self {
            rate,
            shown,
            display_ns,
        })
    }

    /// The stream's frame rate, frames per second.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// How many stream frames the map covers.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    /// Whether the map covers no stream frame.
    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// What stream frame `stream_frame` shows, when the map covers it.
    pub fn shown(&self, stream_frame: usize) -> Option<Shown> {
        self.shown.get(stream_frame).copied()
    }

    /// The predicted display time of a game frame, nanoseconds, when the sidecar stamps one.
    pub fn display_ns(&self, game_frame: u64) -> Option<i64> {
        self.display_ns
            .get(usize::try_from(game_frame).ok()?)
            .copied()
            .flatten()
    }

    /// Where the image of stream frame `stream_frame` sits on the recording's clock.
    pub fn image(&self, stream_frame: usize, clock: &GameClock) -> Image {
        let Some(shown) = self.shown(stream_frame) else {
            return Image::Unmapped;
        };
        if shown.repeat {
            return Image::Repeat;
        }
        let Some(display_ns) = self.display_ns(shown.game_frame) else {
            return Image::Unmapped;
        };
        Image::Frame {
            game_frame: shown.game_frame,
            display_ns,
            recording_ns: clock.recording_ns(display_ns),
        }
    }
}

/// Where a stream frame's image sits on the recording's clock.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Image {
    /// A new game frame's image, with the game frame's display time and its recording time.
    Frame {
        game_frame: u64,
        display_ns: i64,
        recording_ns: i64,
    },
    /// The stream repeated the image before it, so the frame carries nothing new to place.
    Repeat,
    /// The map does not cover the stream frame, or the game frame has no display time.
    Unmapped,
}

/// The stream frame Rerun shows at a recording time: the latest frame placed at or before it.
#[derive(Debug, Copy, Clone, PartialEq, serde::Serialize)]
pub struct ShownAt {
    pub stream_frame: usize,
    /// The game frame its image depicts.
    pub game_frame: u64,
    /// The stream frame's place in the video, seconds: its index at the stream's rate.
    pub video_s: f64,
}

/// The stream frames placed on the recording's clock as the export places them, for looking up
/// what the video shows at a recording time: each frame that is not a repeat, at the recording
/// time of the game frame it shows, kept only where that time advances.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageTimes {
    rate: f64,
    /// `(recording_ns, stream_frame, game_frame)`, in time order.
    placed: Vec<(i64, usize, u64)>,
}

impl ImageTimes {
    pub fn new(map: &StreamMap, clock: &GameClock) -> Self {
        let mut placed: Vec<(i64, usize, u64)> = Vec::new();
        for stream_frame in 0..map.len() {
            let Image::Frame {
                game_frame,
                recording_ns,
                ..
            } = map.image(stream_frame, clock)
            else {
                continue;
            };
            if placed.last().is_none_or(|last| recording_ns > last.0) {
                placed.push((recording_ns, stream_frame, game_frame));
            }
        }
        Self {
            rate: map.rate(),
            placed,
        }
    }

    /// What the video shows at `recording_ns`, when a frame is placed at or before it.
    pub fn shown_at(&self, recording_ns: i64) -> Option<ShownAt> {
        let index = self
            .placed
            .partition_point(|placed| placed.0 <= recording_ns)
            .checked_sub(1)?;
        let (_, stream_frame, game_frame) = self.placed[index];
        Some(ShownAt {
            stream_frame,
            game_frame,
            video_s: stream_frame as f64 / self.rate,
        })
    }
}

/// The map from the runtime's predicted display time to the recording's clock, through the tracked
/// frames, each of which carries both. A game frame the recording did not track (the boot before
/// the player existed) runs at real time from the nearest tracked frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameClock {
    /// `(display_time_ns, time_ns)`, in display-time order with both strictly increasing.
    points: Vec<(i64, i64)>,
}

impl GameClock {
    /// The map for a recording's tracked frames.
    pub fn new(frames: &[Frame]) -> Self {
        Self::from_pairs(
            frames
                .iter()
                .filter_map(|frame| {
                    Some((frame.display_time_ns, i64::try_from(frame.time_ns).ok()?))
                })
                .collect(),
        )
    }

    /// The map for `(display_time_ns, time_ns)` pairs in any order.
    pub(crate) fn from_pairs(mut points: Vec<(i64, i64)>) -> Self {
        points.sort_by_key(|point| point.0);
        // A frame that repeats a display time, or that the recording clock puts before an earlier
        // one, would give the interpolation a zero or negative span.
        let mut kept: Vec<(i64, i64)> = Vec::with_capacity(points.len());
        for point in points {
            if kept
                .last()
                .is_none_or(|last| point.0 > last.0 && point.1 > last.1)
            {
                kept.push(point);
            }
        }
        Self { points: kept }
    }

    /// Whether the recording tracked no frame.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The recording time of a frame whose predicted display time is `display_ns`, nanoseconds:
    /// interpolated between the tracked frames, and at real time past either end. Zero for a
    /// recording that tracked nothing.
    pub fn recording_ns(&self, display_ns: i64) -> i64 {
        let index = self.points.partition_point(|point| point.0 < display_ns);
        if index > 0 && index < self.points.len() {
            let ((d0, t0), (d1, t1)) = (self.points[index - 1], self.points[index]);
            let fraction = (display_ns - d0) as f64 / (d1 - d0) as f64;
            return t0 + ((t1 - t0) as f64 * fraction).round() as i64;
        }
        let edge = if index == 0 {
            self.points.first()
        } else {
            self.points.last()
        };
        edge.map_or(0, |&(display, time)| time + (display_ns - display))
    }
}

/// Places a cut's frames, in video order, at the game frames they show.
///
/// A stream frame that repeats the image before it is not placed: the viewer keeps showing that
/// image until the next new one. A frame the map does not cover (the map lags the video by up to a
/// flush interval after a crash) follows the last placed frame at the stream's rate, so that no
/// frame is dropped for lack of a map entry. A frame is dropped too when it would not come after
/// the one before it.
#[derive(Debug)]
pub struct Placer<'a> {
    map: &'a StreamMap,
    game: GameClock,
    /// Maps a game frame's display time to the wall clock, for the frames' wall-clock stamps.
    clock: &'a VideoClock,
    last: Option<(usize, Placed)>,
}

/// Where a stream frame's image is placed.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Placed {
    /// The recording time, nanoseconds.
    pub recording_ns: i64,
    /// The wall-clock time, milliseconds since the Unix epoch.
    pub unix_ms: f64,
}

impl<'a> Placer<'a> {
    /// A placer for `map` over a recording's tracked `frames`, stamping the wall clock through
    /// `clock`.
    pub fn new(map: &'a StreamMap, frames: &[Frame], clock: &'a VideoClock) -> Self {
        Self {
            map,
            game: GameClock::new(frames),
            clock,
            last: None,
        }
    }

    /// Where the frame at `video_s` seconds into the video is placed, or `None` when it carries no
    /// new image to place.
    pub fn place(&mut self, video_s: f64) -> Option<Placed> {
        let stream_frame = (video_s * self.map.rate()).round().max(0.0) as usize;
        let placed = match self.map.image(stream_frame, &self.game) {
            Image::Repeat => return None,
            Image::Frame {
                display_ns,
                recording_ns,
                ..
            } => Placed {
                recording_ns,
                unix_ms: self.clock.unix_ms(display_ns).unwrap_or_else(|| {
                    self.clock.start_unix_ms() + stream_frame as f64 * 1000.0 / self.map.rate()
                }),
            },
            Image::Unmapped => {
                let (last_frame, last) = self.last?;
                let after_ms = (stream_frame as f64 - last_frame as f64) * 1000.0 / self.map.rate();
                Placed {
                    recording_ns: last.recording_ns + (after_ms * 1.0e6).round() as i64,
                    unix_ms: last.unix_ms + after_ms,
                }
            }
        };
        if self
            .last
            .is_some_and(|(_, last)| placed.recording_ns <= last.recording_ns)
        {
            return None;
        }
        self.last = Some((stream_frame, placed));
        Some(placed)
    }
}

/// The stream's frame rate from `stream.json`, frames per second.
pub(crate) fn frame_rate(stream_json: &str) -> Option<f64> {
    let stream: serde_json::Value = serde_json::from_str(stream_json).ok()?;
    let rate = stream.get("stream")?.get("frame_rate")?.as_f64()?;
    (rate.is_finite() && rate > 0.0).then_some(rate)
}

#[derive(Deserialize)]
struct MapLine {
    frame: u64,
    repeat: bool,
}

#[derive(Deserialize)]
struct FrameLine {
    frame: u64,
    predicted_display_time_ns: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAM: &str = r#"{"stream":{"frame_rate":75},"video_start_unix_ms":1000.0}"#;

    fn clock(points: &[(i64, i64)]) -> GameClock {
        GameClock {
            points: points.to_vec(),
        }
    }

    #[test]
    fn a_stream_frame_is_placed_at_the_game_frame_it_shows() {
        let map = "{\"stream_frame\":0,\"frame\":2,\"repeat\":false}\n\
                   {\"stream_frame\":1,\"frame\":2,\"repeat\":true}\n\
                   {\"stream_frame\":2,\"frame\":4,\"repeat\":false}\n\
                   {\"stream_frame\":3,\"frame\":5,\"re";
        let frames = "{\"frame\":0,\"unix_ms\":1,\"predicted_display_time_ns\":null}\n\
                      {\"frame\":2,\"unix_ms\":2,\"predicted_display_time_ns\":2000000}\n\
                      {\"frame\":3,\"marker\":{\"index\":1}}\n\
                      {\"frame\":4,\"unix_ms\":3,\"predicted_display_time_ns\":3500000}\n";
        let stream = StreamMap::parse(map, frames, STREAM).unwrap();
        // The line the crash cut short is not a frame.
        assert_eq!(stream.len(), 3);
        assert_eq!(stream.rate(), 75.0);
        let game = clock(&[(2_000_000, 10_000_000), (4_000_000, 14_000_000)]);
        assert_eq!(
            stream.image(0, &game),
            Image::Frame {
                game_frame: 2,
                display_ns: 2_000_000,
                recording_ns: 10_000_000,
            }
        );
        assert_eq!(stream.image(1, &game), Image::Repeat);
        assert_eq!(
            stream.image(2, &game),
            Image::Frame {
                game_frame: 4,
                display_ns: 3_500_000,
                recording_ns: 13_000_000,
            }
        );
        assert_eq!(stream.image(3, &game), Image::Unmapped);
    }

    #[test]
    fn a_game_frame_without_a_display_time_is_unmapped() {
        let map = "{\"stream_frame\":0,\"frame\":7,\"repeat\":false}\n";
        let frames = "{\"frame\":7,\"unix_ms\":2,\"predicted_display_time_ns\":null}\n";
        let stream = StreamMap::parse(map, frames, STREAM).unwrap();
        assert_eq!(stream.image(0, &GameClock::default()), Image::Unmapped);
    }

    #[test]
    fn a_map_needs_a_frame_and_a_rate() {
        let line = "{\"stream_frame\":0,\"frame\":7,\"repeat\":false}\n";
        assert_eq!(StreamMap::parse("", "", STREAM), None);
        assert_eq!(StreamMap::parse(line, "", "{\"stream\":{}}"), None);
        assert_eq!(StreamMap::parse(line, "", "not json"), None);
    }

    #[test]
    fn the_game_clock_runs_at_real_time_past_the_tracked_frames() {
        let game = clock(&[(1_000, 5_000), (3_000, 9_000)]);
        assert_eq!(game.recording_ns(2_000), 7_000);
        assert_eq!(game.recording_ns(1_000), 5_000);
        assert_eq!(game.recording_ns(400), 4_400);
        assert_eq!(game.recording_ns(3_500), 9_500);
        assert_eq!(GameClock::default().recording_ns(400), 0);
    }

    #[test]
    fn the_placer_skips_repeats_and_follows_the_last_frame_past_the_map() {
        // 100 fps, so that a frame is 10 ms.
        let stream = r#"{"stream":{"frame_rate":100}}"#;
        let map = "{\"stream_frame\":0,\"frame\":2,\"repeat\":false}\n\
                   {\"stream_frame\":1,\"frame\":2,\"repeat\":true}\n\
                   {\"stream_frame\":2,\"frame\":3,\"repeat\":false}\n";
        let frames = "{\"frame\":2,\"unix_ms\":6000,\"predicted_display_time_ns\":1000000000}\n\
                      {\"frame\":3,\"unix_ms\":6030,\"predicted_display_time_ns\":1030000000}\n";
        let wall = VideoClock::parse(frames, r#"{"video_start_unix_ms":5000.0}"#).unwrap();
        let stream = StreamMap::parse(map, frames, stream).unwrap();
        let mut placer = Placer {
            map: &stream,
            game: GameClock::from_pairs(vec![(1_000_000_000, 7_000_000_000)]),
            clock: &wall,
            last: None,
        };
        let at = |recording_ns, unix_ms| {
            Some(Placed {
                recording_ns,
                unix_ms,
            })
        };
        // Stream frame 0 shows game frame 2, 7 s into the recording.
        assert_eq!(placer.place(0.0), at(7_000_000_000, 6_000.0));
        assert_eq!(placer.place(0.01), None);
        // Game frame 3 was displayed 30 ms later, whatever the stream frame's own place in the video.
        assert_eq!(placer.place(0.02), at(7_030_000_000, 6_030.0));
        // Stream frames 3 and 4 are past the map: they follow the last frame at the stream's rate.
        assert_eq!(placer.place(0.03), at(7_040_000_000, 6_040.0));
        assert_eq!(placer.place(0.04), at(7_050_000_000, 6_050.0));
        // A frame that would not come after the one before it is dropped.
        assert_eq!(placer.place(0.04), None);
    }

    #[test]
    fn a_recording_time_shows_the_latest_frame_placed_at_or_before_it() {
        let map = "{\"stream_frame\":0,\"frame\":2,\"repeat\":false}\n\
                   {\"stream_frame\":1,\"frame\":2,\"repeat\":true}\n\
                   {\"stream_frame\":2,\"frame\":4,\"repeat\":false}\n\
                   {\"stream_frame\":3,\"frame\":5,\"repeat\":false}\n";
        let frames = "{\"frame\":2,\"unix_ms\":2,\"predicted_display_time_ns\":2000000}\n\
                      {\"frame\":4,\"unix_ms\":3,\"predicted_display_time_ns\":4000000}\n\
                      {\"frame\":5,\"unix_ms\":4,\"predicted_display_time_ns\":5000000}\n";
        let stream = StreamMap::parse(map, frames, STREAM).unwrap();
        let game = clock(&[(2_000_000, 10_000_000), (5_000_000, 13_000_000)]);
        let times = ImageTimes::new(&stream, &game);
        assert_eq!(times.shown_at(9_999_999), None);
        let shown = |recording_ns| {
            times
                .shown_at(recording_ns)
                .map(|at| (at.stream_frame, at.game_frame))
        };
        // Game frame 2's image, until game frame 4's is placed 2 ms later; the repeat is not.
        assert_eq!(shown(10_000_000), Some((0, 2)));
        assert_eq!(shown(11_999_999), Some((0, 2)));
        assert_eq!(shown(12_000_000), Some((2, 4)));
        assert_eq!(shown(20_000_000), Some((3, 5)));
        assert_eq!(times.shown_at(12_000_000).unwrap().video_s, 2.0 / 75.0);
    }

    #[test]
    fn the_game_clock_drops_frames_that_would_not_interpolate() {
        let game =
            GameClock::from_pairs(vec![(300, 30), (100, 10), (100, 11), (200, 5), (200, 20)]);
        assert_eq!(game.points, vec![(100, 10), (200, 20), (300, 30)]);
    }
}
