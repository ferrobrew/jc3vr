"""Hand rehearsals: their files, the request they make, and the check of what came of them."""

import tomllib
import unittest

from tools.rendering.hands.cli import SCRIPTS, find, split_names
from tools.rendering.hands.rehearsal import Event, Rehearsal, RehearsalRequest, read_events
from tools.rendering.protocol.base import ProtocolError


class RehearsalTest(unittest.TestCase):
    def test_every_shipped_script_loads_and_expects_something(self):
        rehearsals = find([])
        self.assertEqual({r.name for r in rehearsals}, {p.stem for p in SCRIPTS.glob("*.toml")})
        for rehearsal in rehearsals:
            with self.subTest(name=rehearsal.name):
                self.assertTrue(rehearsal.expect)

    def test_the_names_come_before_the_session_options(self):
        self.assertEqual(split_names(["holster", "a.toml", "--gpu", "10de:2b85"]),
                         (["holster", "a.toml"], ["--gpu", "10de:2b85"]))
        self.assertEqual(split_names([]), ([], []))

    def test_a_request_carries_the_stage_unchanged(self):
        for rehearsal in find([]):
            with self.subTest(name=rehearsal.name):
                request = tomllib.loads(RehearsalRequest("hands_1", rehearsal.stage).to_toml())
                self.assertEqual(request, {"command": "visual_stage", "id": "hands_1",
                                           "stage": rehearsal.stage})

    def test_the_expected_lines_come_in_order(self):
        events = [Event(1.0, "left hand holds: a"), Event(2.0, "left hand holds: nothing"),
                  Event(3.0, "left hand holds: a")]
        good = Rehearsal("r", {}, ("holds: a", "nothing", "holds: a"))
        self.assertEqual(good.check(events), [])
        self.assertEqual(Rehearsal("r", {}, ("nothing", "nothing")).check(events),
                         ["expected from 2.00 s: nothing"])
        # Two things of one tick may be expected either way round.
        together = [Event(1.0, "x"), Event(1.0, "y")]
        self.assertEqual(Rehearsal("r", {}, ("y", "x")).check(together), [])
        self.assertEqual(Rehearsal("r", {}, ("x", "x")).check(together), ["expected from 1.00 s: x"])
        self.assertEqual(Rehearsal("r", {}, (), ("nothing",)).check(events),
                         ["must not happen, at 2.00 s: left hand holds: nothing"])

    def test_a_report_that_is_missing_or_cut_short_is_refused(self):
        self.assertEqual(read_events({"hands": {"events": [{"at_s": 1, "what": "x"}], "dropped": 0}}),
                         [Event(1.0, "x")])
        for result in ({}, {"hands": {"events": [], "dropped": 3}}):
            with self.subTest(result=result), self.assertRaises(ProtocolError):
                read_events(result)


if __name__ == "__main__":
    unittest.main()
