"""The car-shadow metric's geometry: the sun's travel, the cast, the hull, the shading, and the
shift that best lays a cast over a drawn shadow."""

import unittest

import numpy as np

from tools.rendering.comparison.car_shadow import (
    best_shift,
    cast,
    convex_hull,
    inside,
    light_travel,
    shading,
    world_points,
)


class CarShadowTests(unittest.TestCase):
    def test_the_sun_travels_down_whichever_sign_it_is_given_in(self):
        np.testing.assert_allclose(light_travel([0.0, 2.0, 0.0]), [0.0, -1.0, 0.0])
        np.testing.assert_allclose(light_travel([0.0, -2.0, 0.0]), [0.0, -1.0, 0.0])

    def test_a_point_casts_along_the_sun_onto_the_ground_below_it(self):
        travel = light_travel([1.0, -1.0, 0.0])
        landed = cast(np.array([[0.0, 2.0, 0.0]]), np.array([2.0]), travel)
        np.testing.assert_allclose(landed, [[2.0, 0.0]], atol=1e-9)

    def test_the_hull_contains_its_points_and_nothing_outside(self):
        square = np.array([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.5, 0.5]])
        hull = convex_hull(square)
        self.assertEqual(len(hull), 4)
        self.assertTrue(inside(hull, np.array([[0.5, 0.5], [0.1, 0.9]])).all())
        self.assertFalse(inside(hull, np.array([[1.5, 0.5], [-0.1, 0.5]])).any())

    def test_the_best_shift_recovers_a_displaced_shadow(self):
        cast_mask = np.zeros((40, 40), dtype=bool)
        cast_mask[10:16, 10:20] = True
        drawn = np.roll(np.roll(cast_mask, 7, axis=0), -3, axis=1)
        seen = np.ones_like(cast_mask)
        (dy, dx, score), unshifted = best_shift(cast_mask, drawn, seen, 12)
        self.assertEqual((dy, dx), (7, -3))
        self.assertEqual(score, 1.0)
        self.assertLess(unshifted, 0.2)

    def test_shading_divides_out_the_albedo(self):
        resolved = np.array([[[0.5, 0.5, 0.5], [0.1, 0.1, 0.1], [1.0, 1.0, 1.0]]])
        albedo = np.array([[[255.0, 255.0, 255.0], [255.0, 255.0, 255.0], [0.0, 0.0, 0.0]]])
        shade = shading(resolved, albedo)
        np.testing.assert_allclose(shade[0, :2], [0.5, 0.1], rtol=1e-6)
        self.assertTrue(np.isnan(shade[0, 2]), "a black albedo leaves the shading unknown")

    def test_a_pixel_at_the_centre_lands_ahead_of_the_camera_at_its_distance(self):
        projection = np.zeros(16)
        projection[0], projection[5], projection[11], projection[14] = 1.0, 1.0, -1.0, 0.02
        depth = np.zeros((2, 2))
        depth[:] = 0.02 / 10.0
        camera = {"position": [1.0, 2.0, 3.0], "orientation": [0.0, 0.0, 0.0, 1.0]}
        eye = {"projection_reverse_z": projection.tolist(), "orientation_delta": [0.0, 0.0, 0.0, 1.0],
               "offset": [0.0, 0.0, 0.0]}
        points = world_points(depth, camera, eye)
        np.testing.assert_allclose(points[..., 2], -7.0)
        np.testing.assert_allclose(np.abs(points[..., 0] - 1.0), 5.0)
        self.assertTrue(np.isnan(world_points(np.zeros((1, 1)), camera, eye)).all())


if __name__ == "__main__":
    unittest.main()
