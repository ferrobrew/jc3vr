"""Measure FSR's image against the game's own anti-aliasing and a supersampled reference.

Reads a fast report of the FSR quality scenes (`tools/rendering/suites/fsr.toml`, run with `--save`),
whose every configuration rendered in one schedule at one clock and pose: FSR as shipped (the mode's
own snapshots), FSR without its sub-pixel jitter (`jitter-off`), the game's own anti-aliasing
(`fsr-off`), no anti-aliasing at all (`no-aa`), and the reference (`reference`: the left eye alone at
twice the pixels with no anti-aliasing, downsampled here by area to the eye's size, so the reference
favours no anti-aliasing method). A configuration at another size is resampled to the eye's size
with the bilinear filter a compositor's sampler applies, four taps around each pixel's centre with no
mipmaps, whether it is smaller or larger: a larger one is the supersampled image a headset receives
when the render size exceeds its panel. A compositor's lens warp never lands the eye's pixel centres
on the panel's, so `--display-offset` shifts the panel's grid off the eye's, and then every image is
resampled, those at the eye's size included, and the reference by area over the shifted footprints.

Per scene it reports, on 8-bit RGB (luma for the gradients):

- against the reference (the left eye): the mean absolute difference, PSNR, the edge sharpness
  (the mean luma gradient where the reference's gradient is in its top tenth, over the reference's
  own, so 1 is as sharp as the reference), and the ghosting (the mean gradient the image has beyond
  the reference's where the reference is flat, below its median gradient: edges that are not there);
- against the game's anti-aliasing in the same mode: the pixels more than three codes apart and the
  mean difference;
- each configuration's repeat: the next frame at a still camera (the frame-to-frame change, which is
  shimmer), or under a motion the same phase a cycle later, or the next frame with
  `fast --next-frame-repeat`;
- the flicker, for the left eye: the mean change of the image's error against the reference from the
  first snapshot to the repeat, `|(b - a) - (reference_b - reference_a)|`, which takes out the change
  the camera's own motion makes and leaves the frame-to-frame instability (shimmer, crawling edges);
  with the next-frame repeat it measures shimmer in motion. It is also given over the reference's
  edges alone (its top tenth of gradient, as for the sharpness), where thin geometry crawls;
- between modes: multipass against single-pass, eye by eye, per configuration.

A repeat the reference also took is scored against the reference's repeat. Given several reports
(one per pair of motion phases, `fast --motion-phase P --next-frame-repeat`), it also averages each
scene's scores against the reference, and its flicker, over every snapshot of every report: in
motion, the average over the jitter's offsets.

    python3 -m tools.rendering fsr-quality --session N target/harness-probe/fast/<stamp>/fast-report.json
    python3 -m tools.rendering fsr-quality --session N <phase-15>/fast-report.json <phase-17>/fast-report.json ...
"""

import argparse
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image

SESSIONS = Path("target/harness-probe")
BASE = "fsr"
THRESHOLD = 3


class QualityError(ValueError):
    pass


class Loader:
    """Reads a report's saved final images as float32 RGB, each once.

    Resampled to the eye's size, an image is placed on the panel's pixel grid, which the eye's own
    grid meets at `offset` pixels on each axis: the reference by area, and every other image as a
    compositor samples it (`compositor_resample`). A compositor's lens warp never lands the eye's
    pixel centres on the panel's, so a candidate at the eye's size is resampled too when the offset
    is not zero; a quarter of a pixel blurs it by the average of a bilinear tap at a random offset."""

    def __init__(self, captures: Path, offset: float = 0.0):
        self.captures = captures
        self.offset = offset
        self.cache: dict[tuple[str, tuple[int, int] | None, bool], np.ndarray] = {}

    def __call__(self, record: dict, size: tuple[int, int] | None = None,
                 area: bool = False) -> np.ndarray:
        if record.get("error"):
            raise QualityError(f"fsr-quality: {record['stem']} was not saved: {record['error']}")
        key = (record["file"], size, area)
        if key not in self.cache:
            image = np.asarray(Image.open(self.captures / record["file"]).convert("RGB"),
                               dtype=np.float32)
            if size is not None and (image.shape[1], image.shape[0]) != size or (
                    size is not None and self.offset):
                image = (area_resample if area else compositor_resample)(image, size, self.offset)
            self.cache[key] = image
        return self.cache[key]


def area_resample(image: np.ndarray, size: tuple[int, int], offset: float = 0.0) -> np.ndarray:
    """`image` averaged over each output pixel's footprint, the output grid shifted by `offset`
    output pixels on each axis: the exact box filter at any ratio, from the running sums."""
    def axis(values: np.ndarray, count_out: int, along: int) -> np.ndarray:
        count_in = values.shape[along]
        ratio = count_in / count_out
        cumulative = np.concatenate(
            [np.zeros_like(np.take(values, [0], axis=along), dtype=np.float64),
             np.cumsum(values, axis=along, dtype=np.float64)], axis=along)
        edges = np.clip((np.arange(count_out + 1) + offset) * ratio, 0, count_in)
        low = np.floor(edges).astype(np.intp)
        high = np.minimum(low + 1, count_in)
        fraction = (edges - low).reshape([-1 if i == along else 1 for i in range(values.ndim)])
        at = (np.take(cumulative, low, axis=along) * (1 - fraction)
              + np.take(cumulative, high, axis=along) * fraction)
        width = np.maximum(np.diff(edges), 1e-9).reshape(
            [-1 if i == along else 1 for i in range(values.ndim)])
        return (np.diff(at, axis=along) / width).astype(np.float32)

    return axis(axis(image, size[1], 0), size[0], 1)


def compositor_resample(image: np.ndarray, size: tuple[int, int],
                        offset: float = 0.0) -> np.ndarray:
    """`image` resampled to `size` (width, height) as a GPU's bilinear sampler does with no mipmaps:
    each output pixel's centre, shifted by `offset` output pixels on each axis, mapped into the
    source, and the four texels around it blended, with the edges clamped. Downsampling this way
    skips no texel up to twice the size on each side, but weighs them unevenly, which is what a
    headset's compositor does with an oversized image."""
    height, width = image.shape[:2]

    def taps(count_out: int, count_in: int):
        position = np.clip((np.arange(count_out) + 0.5 + offset) * count_in / count_out - 0.5, 0,
                           count_in - 1)
        low = np.floor(position).astype(np.intp)
        high = np.minimum(low + 1, count_in - 1)
        return low, high, (position - low).astype(np.float32)

    x0, x1, fx = taps(size[0], width)
    y0, y1, fy = taps(size[1], height)
    rows = image[y0] * (1 - fy)[:, None, None] + image[y1] * fy[:, None, None]
    return rows[:, x0] * (1 - fx)[None, :, None] + rows[:, x1] * fx[None, :, None]


def luma(image: np.ndarray) -> np.ndarray:
    return image @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)


def gradient(channel: np.ndarray) -> np.ndarray:
    """The Sobel gradient magnitude, zero at the border."""
    padded = np.pad(channel, 1, mode="edge")
    gx = ((padded[:-2, 2:] + 2 * padded[1:-1, 2:] + padded[2:, 2:])
          - (padded[:-2, :-2] + 2 * padded[1:-1, :-2] + padded[2:, :-2]))
    gy = ((padded[2:, :-2] + 2 * padded[2:, 1:-1] + padded[2:, 2:])
          - (padded[:-2, :-2] + 2 * padded[:-2, 1:-1] + padded[:-2, 2:]))
    return np.hypot(gx, gy) / 8.0


def difference(a: np.ndarray, b: np.ndarray) -> dict:
    delta = np.abs(a - b)
    return {"differing": int(np.count_nonzero(delta.max(axis=2) > THRESHOLD)),
            "mean": round(float(delta.mean()), 4)}


def against_reference(image: np.ndarray, reference: np.ndarray, reference_gradient: np.ndarray,
                      edges: np.ndarray, flat: np.ndarray) -> dict:
    delta = image - reference
    mse = float(np.mean(delta ** 2))
    test_gradient = gradient(luma(image))
    return {
        "mean": round(float(np.abs(delta).mean()), 4),
        "psnr": round(10 * np.log10(255.0 ** 2 / mse), 3) if mse > 0 else float("inf"),
        "sharpness": round(float(test_gradient[edges].mean() / reference_gradient[edges].mean()), 4),
        "ghosting": round(float(np.maximum(test_gradient - reference_gradient, 0)[flat].mean()), 4),
    }


def scene_images(scene: dict) -> dict[tuple[str, str, int, str], dict]:
    """The scene's saved final images by (configuration, mode, eye, snapshot letter)."""
    images = {}
    for snapshot in scene.get("snapshots", []):
        step = snapshot.get("step", "")
        config, _, mode = step.rpartition(" ")
        config = config or BASE
        letter = snapshot["label"].rsplit("_", 1)[-1]
        for item in snapshot.get("saved", []):
            label, plane, eye = item["stem"].rsplit(".", 2)
            if plane == "final":
                images[(config, mode, int(eye.removeprefix("eye")), letter)] = item
    return images


def measure_scene(scene: dict, load: Loader) -> dict:
    images = scene_images(scene)
    result = {"scene": scene["name"], "reference": [], "against_fsr_off": [], "repeat": [],
              "flicker": [], "between_modes": []}
    reference_key = ("reference", "left_only", 0, "a")
    eye_key = next((key for key in images if key[0] == BASE and key[2] == 0), None)
    if reference_key in images and eye_key is not None:
        size = (images[eye_key]["width"], images[eye_key]["height"])
        reference = load(images[reference_key], size, area=True)
        # Each snapshot against the reference's snapshot of the same letter: the repeat, when the
        # reference has one, is scored against the reference's repeat, so a next-frame repeat in
        # motion scores a second jitter offset.
        for snapshot_letter in ("a", "b"):
            key = ("reference", "left_only", 0, snapshot_letter)
            if key not in images:
                continue
            letter_reference = (reference if snapshot_letter == "a"
                                else load(images[key], size, area=True))
            reference_gradient = gradient(luma(letter_reference))
            edges = reference_gradient >= np.percentile(reference_gradient, 90)
            flat = reference_gradient <= np.percentile(reference_gradient, 50)
            for (config, mode, eye, letter), record in sorted(images.items()):
                if eye != 0 or letter != snapshot_letter or config == "reference":
                    continue
                image = load(record, size)
                result["reference"].append({"config": config, "mode": mode,
                                            "snapshot": snapshot_letter,
                                            **against_reference(image, letter_reference,
                                                                reference_gradient, edges, flat)})
        reference_repeat = images.get(("reference", "left_only", 0, "b"))
        if reference_repeat is not None:
            reference_change = load(reference_repeat, size, area=True) - reference
            reference_gradient = gradient(luma(reference))
            edges = reference_gradient >= np.percentile(reference_gradient, 90)
            for (config, mode, eye, letter), record in sorted(images.items()):
                repeat = images.get((config, mode, eye, "b"))
                if eye != 0 or letter != "a" or repeat is None:
                    continue
                change = load(repeat, size) - load(record, size)
                flicker = np.abs(change - reference_change)
                result["flicker"].append({
                    "config": config, "mode": mode,
                    "mean": round(float(flicker.mean()), 4),
                    "edges": round(float(flicker[edges].mean()), 4),
                    "differing": int(np.count_nonzero(flicker.max(axis=2) > THRESHOLD))})
    for (config, mode, eye, letter), record in sorted(images.items()):
        if letter != "a" or config in ("fsr-off", "reference"):
            continue
        off = images.get(("fsr-off", mode, eye, "a"))
        if off is not None and (off["width"], off["height"]) == (record["width"], record["height"]):
            result["against_fsr_off"].append({"config": config, "mode": mode, "eye": eye,
                                              **difference(load(record),
                                                           load(off))})
    for (config, mode, eye, letter), record in sorted(images.items()):
        repeat = images.get((config, mode, eye, "b"))
        if letter == "a" and repeat is not None:
            result["repeat"].append({"config": config, "mode": mode, "eye": eye,
                                     **difference(load(record), load(repeat))})
    for (config, mode, eye, letter), record in sorted(images.items()):
        other = images.get((config, "single_pass", eye, "a"))
        if mode == "multipass" and letter == "a" and other is not None:
            result["between_modes"].append({"config": config, "eye": eye,
                                            **difference(load(record),
                                                         load(other))})
    return result


def describe(result: dict) -> str:
    lines = [f"{result['scene']}:"]
    for row in result["reference"]:
        lines.append(f"  vs reference  {row['config']:10} {row['mode']:11} "
                     f"{row.get('snapshot', 'a')}  mean {row['mean']:.3f}  "
                     f"PSNR {row['psnr']:.2f} dB  sharpness {row['sharpness']:.3f}  "
                     f"ghosting {row['ghosting']:.3f}")
    for name in ("against_fsr_off", "repeat"):
        for row in result[name]:
            lines.append(f"  {name:14}{row['config']:10} {row['mode']:11} eye {row['eye']}  "
                         f"{row['differing']:>9} px  mean {row['mean']:.3f}")
    for row in result["flicker"]:
        lines.append(f"  flicker       {row['config']:10} {row['mode']:11} eye 0  "
                     f"{row['differing']:>9} px  mean {row['mean']:.3f}  "
                     f"edges {row.get('edges', float('nan')):.3f}")
    for row in result["between_modes"]:
        lines.append(f"  multipass vs single-pass  {row['config']:10} eye {row['eye']}  "
                     f"{row['differing']:>9} px  mean {row['mean']:.3f}")
    return "\n".join(lines)


def average(results: list[dict]) -> list[dict]:
    """Each scene's scores against the reference, and its flicker, averaged over every snapshot of
    every report given: with one report per pair of motion phases (`fast --motion-phase P
    --next-frame-repeat`), the average over the jitter's offsets. PSNR is averaged in decibels."""
    groups: dict[tuple[str, str, str], dict[str, list[float]]] = {}
    for result in results:
        for row in result["reference"]:
            group = groups.setdefault((result["scene"], row["config"], row["mode"]), {})
            for name in ("psnr", "sharpness", "ghosting"):
                group.setdefault(name, []).append(row[name])
        for row in result["flicker"]:
            group = groups.setdefault((result["scene"], row["config"], row["mode"]), {})
            group.setdefault("flicker", []).append(row["mean"])
            if "edges" in row:
                group.setdefault("flicker_edges", []).append(row["edges"])
    rows = []
    for (scene, config, mode), values in sorted(groups.items()):
        row = {"scene": scene, "config": config, "mode": mode,
               "snapshots": len(values.get("psnr", []))}
        for name, samples in values.items():
            row[name] = round(float(np.mean(samples)), 4)
        rows.append(row)
    return rows


def describe_average(rows: list[dict]) -> str:
    lines = ["averaged over the reports' snapshots:"]
    for row in rows:
        scores = "  ".join(f"{name} {row[name]:.3f}" for name in
                           ("psnr", "sharpness", "ghosting", "flicker", "flicker_edges")
                           if name in row)
        lines.append(f"  {row['scene']:28} {row['config']:10} {row['mode']:11} "
                     f"n={row['snapshots']}  {scores}")
    return "\n".join(lines)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("report", type=Path, nargs="+",
                        help="one or more fast-report.json files; with more than one, the scores "
                             "are also averaged per scene over all of them")
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("--session", type=int, help="the session whose captures the report saved")
    target.add_argument("--captures", type=Path, help="the captures folder the report saved into")
    parser.add_argument("--json", type=Path, help="also write the measurements here")
    parser.add_argument("--display-offset", type=float, default=0.0,
                        help="where the panel's pixel grid meets the eye's, in pixels on each axis "
                             "(0 aligns them; 0.25 blurs as a lens warp does on average)")
    args = parser.parse_args(argv)
    if not 0 <= args.display_offset < 1:
        parser.error("--display-offset must be within [0, 1)")
    captures = args.captures or SESSIONS / f"persistent-{args.session}/config/captures"
    try:
        results = []
        for path in args.report:
            report = json.loads(path.read_text())
            results += [measure_scene(scene, Loader(captures, args.display_offset))
                        for scene in report.get("scenes", [])]
    except (OSError, ValueError, KeyError) as error:
        print(f"fsr-quality: {error}", file=sys.stderr)
        return 2
    for result in results:
        print(describe(result))
    averaged = average(results) if len(args.report) > 1 else None
    if averaged is not None:
        print(describe_average(averaged))
    if args.json:
        output = results if averaged is None else {"scenes": results, "average": averaged}
        args.json.write_text(json.dumps(output, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
