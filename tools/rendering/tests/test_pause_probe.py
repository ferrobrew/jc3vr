"""The pause probe's log parsing, frame selection, and the centre-over-surround measure."""

import unittest
from datetime import datetime, timezone

import numpy as np

from tools.rendering.session.pause_probe import (
    FRAMES_AFTER,
    FRAMES_BEFORE,
    centre_ratio,
    frames_around,
    latch_times,
)

LOG = """\
2026-12-19T21:01:59.396193Z  INFO view: game state: changed from="E_GAME_LOAD" to=E_GAME_RUN
2026-12-19T21:02:10.000000Z  INFO hud: hud: the panel's placement changed from=Some(Follow) to=Latched position=[0.0, 0.0, 0.0]
2026-12-19T21:02:12.000000Z  INFO hud: hud: the panel's placement changed from=Some(Latched) to=Follow position=[0.0, 0.0, 0.0]
2026-12-19T21:02:20.500000Z  INFO hud: hud: the panel's placement changed from=Some(Follow) to=Latched position=[0.0, 0.0, 0.0]
"""


def ms(text):
    return datetime.fromisoformat(text).replace(tzinfo=timezone.utc).timestamp() * 1000.0


class PauseProbeTests(unittest.TestCase):
    def test_only_latches_after_the_press_are_read(self):
        self.assertEqual(latch_times(LOG, ms("2026-12-19T21:02:15")), [ms("2026-12-19T21:02:20.5")])
        self.assertEqual(len(latch_times(LOG, 0.0)), 2)

    def test_the_frames_around_the_latch_take_each_game_frame_once(self):
        frames = [{"frame": n, "unix_ms": 1000.0 + 10 * n} for n in range(40)]
        frame_map = [{"stream_frame": s, "frame": s // 2} for s in range(80)]
        kept = frames_around(frames, frame_map, 1000.0 + 10 * 20 - 3)
        self.assertEqual([game for game, _ in kept],
                         list(range(20 - FRAMES_BEFORE, 20 + FRAMES_AFTER + 1)))
        self.assertTrue(all(stream == 2 * game for game, stream in kept))
        self.assertEqual(frames_around(frames, frame_map, 1e9), [])

    def test_a_dark_centre_reads_below_one(self):
        eye = np.full((100, 100, 3), 200, dtype=np.uint8)
        self.assertAlmostEqual(centre_ratio(eye), 1.0)
        eye[30:70, 30:70] = 120
        self.assertLess(centre_ratio(eye), 0.7)


if __name__ == "__main__":
    unittest.main()
