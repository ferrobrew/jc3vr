# Car shadows

Seen from a height, the sun shadows of cars sit well away from the cars, in multipass as in single-pass (the 18 December take at `t` 115.324, from the railway viaduct over a dirt road). The capture harness reproduces it on a still scene and measures it, so a change to the shadow pipeline can be judged by a number rather than by eye.

## The scene

`tools/rendering/experiments/car_shadow_viaduct.toml` parks three cars on the dirt road below the viaduct, 61, 77, and 102 m from a camera held off the viaduct's side and pitched 45 degrees down, at midday in clear weather. The cars come from the stage's spawns, so they persist for the session; an explosion scene's blasts must stay well away from them ([single-pass-validation.md](../stereo/single-pass-validation.md#explosions)). The scene renders multipass and single-pass, and `[visual_overrides.shadows]` forces the sun-shadow switches for a variant ([single-pass-validation.md](../stereo/single-pass-validation.md#the-sun-shadow-switches)). The session's eye size limits what can be measured: at the harness's default size the two farther cars cover too few pixels, so run it with `--eye-size 1280x1440 --resolution-scale 1.0`.

## The measure

`python3 -m tools.rendering car-shadow RUN --config SCENE` (`tools/rendering/comparison/car_shadow.py`) reads every capture of a run and, for each eye:

1. rebuilds each pixel's world position from the geometry depth and the eye's recorded view (`comparison_inputs`);
2. fits the ground around each car's spawn and takes the car as what rises above it;
3. casts the car's points along the sun's direction (`comparison_inputs.sun.light_direction`) onto the ground, and takes the hull of the cast and the car's footprint as where its shadow belongs;
4. takes as the drawn shadow the ground whose shading (the lighting resolve's colour over the G-buffer's albedo, so grass is not taken for shadow on a dirt road) is below a share of the lit ground's around it;
5. finds the shift of the cast that best overlaps the drawn shadow, and reports it along the sun's horizontal direction (positive: the shadow lies farther from the car than the sun puts it) and across it, with the overlap at that shift and at none.

A shadow in its place reads a shift near zero with a high overlap at no shift. A shadow of the right shape in the wrong place reads a high overlap only at its shift.

## What it shows

At the nearest car (61 m from the camera), every capture of both eyes and both modes reads a shift of 3.0 to 3.4 m along the sun and 0.0 to 0.4 m across it. The overlap is 0.7 to 0.87 at that shift and none at no shift. A car 19 m from a camera 16 m up, in a cluttered town lot, reads about 1.4 m. The viaduct's own pillars, as far from the camera as that first car, cast shadows that meet their bases in the same frame.

- **Not the anchor, the fit, or the amortisation.** Forcing `anchor_to_fit` off, `fit_unpadded` off, or `update_every_frame` on leaves the shift within 0.2 m. In the harness the camera position the cascade fit read and the render camera's centre are the same point (`comparison_inputs.sun.anchor_fit` and `anchor_center`).
- **Not the lookup.** The deferred resolve's cascade block (fragment `cb0` rows 45 to 60) is the recorded shared transform plus the eye's offset, each cascade's slice matrix (rows 63 to 94) is that transform composed with the cascade's scale and offset, and the shadow map's light axis is the lighting's sun direction to within rounding. The static pillars' attached shadows, looked up by the same resolve at the same distance, rule out an error in the receiver's position.
- **What fits.** The shift is what a car drawn into the shadow map about 3 m higher, or about 2.2 m nearer the camera along the view ray, would cast. It grows with the car's distance (about 4 percent of it in the two scenes measured), which is why it shows on distant cars. Static geometry is drawn into a cascade's static slice and dynamic objects into its dynamic slice, so the error is in how a dynamic object reaches its slice. Which step places it there is not established.

## Next steps

Each needs the game:

- A probe on a cascade's dynamic shadow pass that records the constants and world matrix the car's draw uses, against the static pass's and the slice matrix, at the viaduct scene.
- The scene at a second camera height and distance, to separate a vertical offset from one along the view ray, and a moving car, to add any staleness on top.
- A knob for whatever the probe finds, run as variants of this scene until the shift reads zero.
