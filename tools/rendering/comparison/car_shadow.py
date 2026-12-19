"""How far parked cars' sun shadows sit from where the sun puts them.

Reads a run of a scene that parks cars in the sun (`experiments/car_shadow_viaduct.toml`): for each
capture and eye it rebuilds every pixel's world position from the geometry depth and the capture's
camera, finds each car as the points that rise above the ground around its spawn, and casts the
car's points along the sun's direction onto the ground. That cast is where the car's shadow
belongs. The shadow that was drawn is the ground whose shading (the lighting resolve's colour over
the G-buffer's albedo, so a dark surface is not taken for a shadow) is well below the lit ground's
around it. The report gives,
per car, the shift that best lays the cast over the drawn shadow, split along the sun's
horizontal direction (positive: the shadow sits farther from the car than the sun puts it) and
across it, the overlap at that shift and at none, and the share of the cast the drawn shadow
covers. See docs/mod/testing/car-shadow.md.

Usage: python3 -m tools.rendering car-shadow RUN_DIR --config SCENE.toml [--json OUT]
"""

import argparse
import json
import sys
import tomllib
from dataclasses import asdict, dataclass
from pathlib import Path

import numpy as np

from tools.rendering.comparison.stages import Source, decode_raw

# The ground within this height of the fitted plane counts as ground, metres.
GROUND_BAND_M = 0.12
# A car is what rises this far above the ground within its radius, metres.
CAR_MIN_HEIGHT_M = 0.15
CAR_MAX_HEIGHT_M = 2.6
CAR_RADIUS_M = 3.5
# The ring the ground plane is fitted in, metres from the car.
PLANE_RING_M = (4.0, 12.0)
# A ground pixel whose shading is below this share of the lit ground's is in shadow.
SHADOW_RATIO = 0.6
# The albedo below which a pixel's shading is not trusted.
MIN_ALBEDO = 0.01
# The grid the cast and the drawn shadow are compared on, metres, and the shifts searched.
CELL_M = 0.1
MAX_SHIFT_M = 4.0
# The fewest points a car or a plane is trusted from.
MIN_POINTS = 40


@dataclass(frozen=True)
class CarResult:
    capture: str
    mode: str
    eye: int
    car: int
    distance_m: float
    found: bool
    car_points: int = 0
    shadow_points: int = 0
    cast_points: int = 0
    along_m: float = float("nan")
    across_m: float = float("nan")
    overlap_at_best: float = float("nan")
    overlap_unshifted: float = float("nan")
    cast_covered: float = float("nan")
    centroid_along_m: float = float("nan")


def light_travel(direction) -> np.ndarray:
    """The direction sunlight travels, unit, from the engine's light direction of either sign."""
    d = np.asarray(direction, dtype=np.float64)
    d = d / np.linalg.norm(d)
    return -d if d[1] > 0 else d


def quat_matrix(q) -> np.ndarray:
    x, y, z, w = q
    return np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])


def world_points(depth: np.ndarray, camera: dict, eye: dict) -> np.ndarray:
    """Every pixel's world position from reverse-Z depth, through the eye's located view. Pixels
    with no geometry (depth zero) are NaN."""
    h, w = depth.shape
    p = np.asarray(eye["projection_reverse_z"], dtype=np.float64)
    p00, p11, p02, p12, near = p[0], p[5], p[8], p[9], p[14]
    with np.errstate(divide="ignore", invalid="ignore"):
        distance = np.where(depth > 0, near / depth, np.nan)
    cols = (np.arange(w) + 0.5) / w * 2 - 1
    rows = 1 - (np.arange(h) + 0.5) / h * 2
    x_ndc, y_ndc = np.meshgrid(cols, rows)
    view = np.stack([(x_ndc + p02) * distance / p00, (y_ndc + p12) * distance / p11, -distance],
                    axis=-1)
    rotation = quat_matrix(camera["orientation"]) @ quat_matrix(eye["orientation_delta"])
    origin = np.asarray(camera["position"]) + quat_matrix(camera["orientation"]) @ np.asarray(
        eye["offset"])
    return view @ rotation.T + origin


def fit_plane(points: np.ndarray):
    """A robust least-squares plane `y = a x + b z + c` through `points`, or `None`."""
    keep = np.ones(len(points), dtype=bool)
    coef = None
    for _ in range(4):
        if keep.sum() < MIN_POINTS:
            return None
        a = np.c_[points[keep, 0], points[keep, 2], np.ones(keep.sum())]
        coef, *_ = np.linalg.lstsq(a, points[keep, 1], rcond=None)
        residual = points[:, 1] - np.c_[points[:, 0], points[:, 2], np.ones(len(points))] @ coef
        spread = max(np.median(np.abs(residual[keep])) * 3, 0.05)
        keep = np.abs(residual) < spread
    return coef


def height_above(points: np.ndarray, coef) -> np.ndarray:
    a, b, c = coef
    normal = np.array([-a, 1.0, -b]) / np.sqrt(a * a + b * b + 1)
    return (points[:, 1] - (a * points[:, 0] + b * points[:, 2] + c)) * normal[1]


def cast(points: np.ndarray, heights: np.ndarray, travel: np.ndarray) -> np.ndarray:
    """Where each point's shadow lands on the ground below it, along `travel` (XZ, metres)."""
    steps = heights / -travel[1]
    landed = points + travel[None, :] * steps[:, None]
    return landed[:, [0, 2]]


def cross2(a, b):
    """The z component of the cross product of 2D vectors (or arrays of them)."""
    return a[..., 0] * b[..., 1] - a[..., 1] * b[..., 0]


def convex_hull(points: np.ndarray) -> np.ndarray:
    """The convex hull of 2D `points`, counter-clockwise (Andrew's monotone chain)."""
    pts = np.unique(points, axis=0)
    if len(pts) < 3:
        return pts
    pts = pts[np.lexsort((pts[:, 1], pts[:, 0]))]

    def half(seq):
        out = []
        for p in seq:
            while len(out) >= 2 and cross2(out[-1] - out[-2], p - out[-2]) <= 0:
                out.pop()
            out.append(p)
        return out

    lower, upper = half(pts), half(pts[::-1])
    return np.array(lower[:-1] + upper[:-1])


def inside(polygon: np.ndarray, points: np.ndarray) -> np.ndarray:
    """Whether each 2D point lies inside the counter-clockwise convex `polygon`."""
    if len(polygon) < 3:
        return np.zeros(len(points), dtype=bool)
    result = np.ones(len(points), dtype=bool)
    for a, b in zip(polygon, np.roll(polygon, -1, axis=0)):
        result &= cross2(b - a, points - a) >= 0
    return result


def best_shift(cast_mask, shadow_mask, seen_mask, max_cells: int):
    """The integer cell shift of `cast_mask` that best overlaps `shadow_mask` within `seen_mask`,
    its overlap (intersection over union), and the overlap unshifted."""

    def overlap(dy, dx):
        moved = np.roll(np.roll(cast_mask, dy, axis=0), dx, axis=1) & seen_mask
        union = (moved | shadow_mask).sum()
        return (moved & shadow_mask).sum() / union if union else 0.0

    best = (0, 0, overlap(0, 0))
    unshifted = best[2]
    for step in (4, 1):
        cy, cx, _ = best
        span = max_cells if step > 1 else 4
        for dy in range(cy - span, cy + span + 1, step):
            for dx in range(cx - span, cx + span + 1, step):
                score = overlap(dy, dx)
                if score > best[2]:
                    best = (dy, dx, score)
    return best, unshifted


def shading(resolved: np.ndarray, albedo: np.ndarray) -> np.ndarray:
    """The lighting resolve's luminance over the albedo's, per pixel; NaN where the albedo is too
    dark to divide by. `albedo` is the G-buffer's sRGB-encoded 8-bit colour."""
    weights = np.array([0.2126, 0.7152, 0.0722])
    lit = resolved[..., :3] @ weights
    base = ((albedo[..., :3] / 255.0) ** 2.2) @ weights
    with np.errstate(divide="ignore", invalid="ignore"):
        return np.where(base > MIN_ALBEDO, lit / base, np.nan)


def measure_car(points, shade, centre_xz, travel, *, capture, mode, eye, car, camera):
    """One car's shadow offset in one eye's image, from each pixel's world position and shading."""
    flat = points.reshape(-1, 3)
    lum = shade.reshape(-1)
    valid = np.isfinite(flat).all(axis=1) & np.isfinite(lum)
    flat, lum = flat[valid], lum[valid]
    centre = np.asarray(centre_xz, dtype=np.float64)
    distance = float(np.linalg.norm(centre - np.asarray(camera["position"])[[0, 2]]))
    base = dict(capture=capture, mode=mode, eye=eye, car=car, distance_m=distance)
    for _ in range(3):
        radial = np.linalg.norm(flat[:, [0, 2]] - centre, axis=1)
        ring = flat[(radial > PLANE_RING_M[0]) & (radial < PLANE_RING_M[1])]
        coef = fit_plane(ring)
        if coef is None:
            return CarResult(found=False, **base)
        heights = height_above(flat, coef)
        body = (radial < CAR_RADIUS_M) & (heights > CAR_MIN_HEIGHT_M) & (heights < CAR_MAX_HEIGHT_M)
        if body.sum() < MIN_POINTS:
            return CarResult(found=False, **base)
        centre = flat[body][:, [0, 2]].mean(axis=0)
    landed = cast(flat[body], heights[body], travel)
    footprint = flat[body & (heights < 0.6)][:, [0, 2]]
    hull = convex_hull(np.vstack([landed, footprint]))
    reach = np.max(np.linalg.norm(hull - centre, axis=1)) + 2.0
    radial = np.linalg.norm(flat[:, [0, 2]] - centre, axis=1)
    ground = (np.abs(heights) < GROUND_BAND_M) & (radial < reach)
    ground_xz, ground_lum = flat[ground][:, [0, 2]], lum[ground]
    in_cast = inside(hull, ground_xz)
    grown = inside(hull, centre + (ground_xz - centre) * 0.8)
    lit = ground_lum[~in_cast & ~grown] if (~in_cast).sum() > MIN_POINTS else ground_lum
    shadowed = ground_lum < SHADOW_RATIO * np.median(lit)
    if in_cast.sum() < MIN_POINTS or shadowed.sum() < MIN_POINTS // 4:
        return CarResult(found=True, car_points=int(body.sum()), **base)

    sun = travel[[0, 2]] / np.linalg.norm(travel[[0, 2]])
    side = np.array([-sun[1], sun[0]])
    size = int(np.ceil(2 * reach / CELL_M)) + 1
    cells = np.clip(((ground_xz - centre + reach) / CELL_M).astype(int), 0, size - 1)
    seen = np.zeros((size, size), dtype=bool)
    drawn = np.zeros((size, size), dtype=bool)
    seen[cells[:, 1], cells[:, 0]] = True
    drawn[cells[shadowed, 1], cells[shadowed, 0]] = True
    centres = np.stack(np.meshgrid(np.arange(size), np.arange(size)), -1).reshape(-1, 2) + 0.5
    cast_cells = inside(hull, centres * CELL_M - reach + centre).reshape(size, size)
    (dy, dx, score), unshifted = best_shift(cast_cells, drawn & seen, seen,
                                            int(MAX_SHIFT_M / CELL_M))
    shift = np.array([dx, dy]) * CELL_M
    centroid = ground_xz[shadowed].mean(axis=0) - ground_xz[in_cast].mean(axis=0)
    return CarResult(
        found=True,
        car_points=int(body.sum()),
        shadow_points=int(shadowed.sum()),
        cast_points=int(in_cast.sum()),
        along_m=float(shift @ sun),
        across_m=float(shift @ side),
        overlap_at_best=float(score),
        overlap_unshifted=float(unshifted),
        cast_covered=float((shadowed & in_cast).sum() / in_cast.sum()),
        centroid_along_m=float(centroid @ sun),
        **base,
    )


def stage_values(metadata_path: Path, metadata: dict, stage: str, eye: int, packed: bool):
    record_eye = 0 if packed else eye
    (record,) = [r for r in metadata["stages"]
                 if r.get("stage") == stage and r.get("eye") == record_eye]
    source = Source.from_wire(record["source"])
    path = metadata_path.parent / Path(record["raw"].replace("\\", "/")).name
    _, values, _ = decode_raw(path.read_bytes(), source)
    if packed:
        half = values.shape[1] // 2
        values = values[:, eye * half:(eye + 1) * half]
    return values


def measure_capture(metadata_path: Path, cars, mode: str):
    metadata = json.loads(metadata_path.read_text())
    inputs = metadata["comparison_inputs"]
    sun = inputs.get("sun")
    if sun is None:
        raise ValueError(f"{metadata_path}: the capture records no sun; rebuild the payload")
    travel = light_travel(sun["light_direction"])
    packed = mode == "single_pass"
    results = []
    for eye in (0, 1):
        depth = stage_values(metadata_path, metadata, "geometry_depth", eye, packed)[..., 0]
        resolved = stage_values(metadata_path, metadata, "post_resolve", eye, packed)
        albedo = stage_values(metadata_path, metadata, "gbuffer0", eye, packed)
        shade = shading(resolved, albedo)
        points = world_points(depth, inputs["camera"], inputs["eyes"][eye])
        for index, centre in enumerate(cars):
            results.append(measure_car(points, shade, centre, travel,
                                       capture=metadata["id"], mode=mode, eye=eye, car=index,
                                       camera=inputs["camera"]))
    return results


def scene_cars(config: Path):
    scene = tomllib.loads(config.read_text())["scene"]
    return [(spawn["position"][0], spawn["position"][2])
            for spawn in scene["stage"].get("spawn", []) if "car" in spawn["tags"].split(",")]


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog="python3 -m tools.rendering car-shadow")
    parser.add_argument("run", type=Path, help="the experiment's output folder")
    parser.add_argument("--config", type=Path, required=True, help="the scene the run staged")
    parser.add_argument("--json", type=Path, help="write every result here")
    args = parser.parse_args(argv)
    cars = scene_cars(args.config)
    manifest = json.loads((args.run / "manifest.json").read_text())
    results = []
    for case in manifest["cases"]:
        for mode, samples in case["modes"].items():
            for sample in samples:
                results.extend(measure_capture((args.run / sample["metadata"]).resolve(), cars,
                                               mode))
    print(f"{'mode':<12}{'eye':>4}{'car':>4}{'dist':>7}{'along':>8}{'across':>8}"
          f"{'iou@best':>10}{'iou@0':>8}{'covered':>9}{'centroid':>10}")
    for r in results:
        if not r.found or np.isnan(r.along_m):
            print(f"{r.mode:<12}{r.eye:>4}{r.car:>4}{r.distance_m:>7.1f}  "
                  f"{'no car' if not r.found else 'no shadow'}")
            continue
        print(f"{r.mode:<12}{r.eye:>4}{r.car:>4}{r.distance_m:>7.1f}{r.along_m:>8.2f}"
              f"{r.across_m:>8.2f}{r.overlap_at_best:>10.2f}{r.overlap_unshifted:>8.2f}"
              f"{r.cast_covered:>9.2f}{r.centroid_along_m:>10.2f}")
    if args.json:
        args.json.write_text(json.dumps([asdict(r) for r in results], indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
