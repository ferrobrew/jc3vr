# Car shadows

Seen from a height, the sun shadows of cars sat well away from the cars, in multipass as in single-pass (the 18 December take at `t` 115.324, from the railway viaduct over a dirt road). The capture harness reproduces the view on a still scene and measures each car's shadow against where the sun puts it, so a change to the shadow pipeline or to the screen-space reconstruction is judged by a number rather than by eye.

## The scenes

`tools/rendering/experiments/car_shadow_viaduct.toml` parks three cars on the dirt road below the viaduct, 60, 68, and 132 m from a camera held off the viaduct's side and pitched 45 degrees down, at midday in clear weather, each on open road with nothing parked beside it. The cars come from the stage's spawns, so they persist for the session; an explosion scene's blasts must stay well away from them ([single-pass-validation.md](../stereo/single-pass-validation.md#explosions)). The scene renders multipass and single-pass, and `[visual_overrides.shadows]` forces the sun-shadow switches for a variant ([single-pass-validation.md](../stereo/single-pass-validation.md#the-sun-shadow-switches)).

`car_shadow_viaduct_near.toml` stages the same cars and views the first from halfway along the same line of sight, 30 m from it. An error fixed in the world reads the same in both scenes; one that grows with the distance along the view halves in the near one.

The session's eye size limits what can be measured: at 640 × 720 the farthest car covers too few pixels, so run the scenes with `--eye-size 1280x1440 --resolution-scale 1.0` to measure all three.

## The measure

`python3 -m tools.rendering car-shadow RUN --config SCENE` (`tools/rendering/comparison/car_shadow.py`) reads every capture of a run and, for each eye:

1. rebuilds each pixel's world position from the geometry depth and the eye's recorded view (`comparison_inputs`);
2. fits the ground around each car's spawn and takes the car as what rises above it;
3. casts the car's points along the sun's direction (`comparison_inputs.sun.light_direction`) onto the ground, and takes the hull of the cast and the car's footprint as where its shadow belongs;
4. takes as the drawn shadow the ground whose shading (the lighting resolve's colour over the G-buffer's albedo, so grass is not taken for shadow on a dirt road) is below a share of the lit ground's around it;
5. finds the shift of the cast that best overlaps the drawn shadow, within 4 m, and reports it along the sun's horizontal direction (positive: the shadow lies farther from the car than the sun puts it) and across it, with the overlap at that shift and at none.

A shadow in its place reads a shift near zero with a high overlap at no shift. A shadow of the right shape in the wrong place reads a high overlap only at its shift.

## The cause

The deferred resolve looks the sun shadow up at each pixel's world position, which it rebuilds as the view ray its vertex shader interpolates times the pixel's linear depth. In VR the ray comes from the inverse the mod substitutes for `Matrix4::PerspectiveFovInverse` ([lighting-shadow-vr-interactions.md](../stereo/lighting-shadow-vr-interactions.md)). That was a numeric inverse of the eye's reverse-Z projection, whose depth column is the remap `w - z` taken in single precision. At the engine's live near and far planes that column comes out about 5 percent short, so the inverse's far plane lay about 5 percent beyond the engine's. The vertex shader takes the corner's clip position at a clip depth of zero through the inverse, divides by `w`, and scales by the reciprocal of the engine's far plane, so every view ray came out 4.8 percent long. The resolve then rebuilt every pixel 4.8 percent farther along its ray, the same in both eyes and every mode: 2.6 m at 50 m.

A shadow looked up below the ground along the view ray lands beyond its caster as seen from a height. A tall caster hides it: the viaduct's pillars' shadow volumes still contain the displaced lookups near their bases, so their shadows meet them. A car is too low for that, so its shadow lay a gap away.

The capture tools that localised it, at the viaduct scene:

- The draw census's samples ([single-pass-validation.md](../stereo/single-pass-validation.md#the-draw-census)) showed every car's shadow draw projecting its world matrix through constants that put it in the atlas within 2 cm of where the resolve's cascade block reads it, in the slice the block names. They also showed the main pass drawing the car exactly where the eye's view puts it.
- The census's atlas windows showed each car's silhouette in its dynamic slice where its world matrix puts it.
- The resolve's traced world positions (`resolve_samples`, `resolve_world`) against the capture's own were 4.84 percent farther along the ray at 5 to 20 m and 4.5 percent at 120 to 400 m, with nothing across the ray, in both eyes.

## The fix and what it reads

`reconstruction::engine_clip_to_view` builds the substituted inverse in the analytic form the engine's own `PerspectiveFovInverse` builds: the eye projection's scales and off-axis shear, with the depth terms of the near and far planes the engine requested. The view ray then reaches unit depth exactly. The single-pass reflection rows (`screen_space_reflection::view_ray`), which model the same vertex shader, use it too. The depth buffer is written through the same rounded projection, and the resolve linearises it with the engine's own near and far, so only the ray was off. The fix moves the screen-space passes that scale a view ray by depth (the resolve, the reflections, the atmospheric scattering, and the subsurface skin) onto the positions the flat game rebuilds. The ambient occlusion takes only its temporal reprojection from the inverse, and in the headset the depth of field runs only behind a menu, so neither shows the change in play.

After the fix, the resolve's positions are within 0.1 percent of the capture's own to 60 m and 0.35 percent beyond 120 m, which is the engine's own depth linearisation. The viaduct scene at 1280 × 1440, both eyes:

| Car | Shift along the sun before | After | Overlap at no shift before | After |
|---|---|---|---|---|
| 0 (60 m) | 3.3 m | -0.04 to -0.13 m | 0.01 | 0.88 to 0.89 |
| 1 (68 m) | 3.5 to 3.7 m | 0.00 m | 0.00 to 0.01 | 0.89 to 0.93 |

At 640 × 720 the near scene reads -0.1 m for the first car (0.6 to 0.8 m before) and -0.4 to -0.6 m for the second (1.9 m before). Multipass and single-pass read the same, and about 0.9 of each cast is drawn in shadow. The farthest car is too small for the measure even at the larger size (it reads 1.3 m with a low overlap in one eye and nothing in the other, before and after), but its shadow meets it in the image. The small residuals do not grow with distance, which places them in the measure (the cast is built from the car's visible points) rather than in the lookup.
