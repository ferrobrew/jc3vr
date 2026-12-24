# The near-eye stipple

In the 18 December take (`t` 192.443), the wingsuit's left wing membrane, on the steering arm, came up to the eyes and filled the view. The mod now turns the player's own geometry into a screen door where it comes too close to an eye, the usual signal that an object is too close. The geometry is neither hidden nor moved. It fades from opaque to mostly see-through over a band of distance from the eye, in each eye's own view, in two-pass stereo and under the single-pass collapse alike.

## What the engine offers

The engine has no fade it applies to a character by its distance from the camera:

- The character and skin pixel shaders (`charactergear*`, `characterskin*`, and `characterhair*`) build no screen-door hash. Their masked permutations discard only on a texture's alpha ([shaders.md](../../engine/rendering/shaders.md#the-screen-door-hash)).
- A model instance's fade ([`ModelInstance::m_FadeAlpha`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelInstance##field-m_FadeAlpha)) moves the whole instance off the opaque lists. A character then draws with its forward-lit blend shaders: a uniform alpha blend of the whole model, the hands included, with no G-buffer, no prepass, and no subsurface skin.
- The general block's alpha-test permutation does build the screen-door hash, against a per-instance coverage its vertex shader passes down. That coverage is uniform over the instance, and the block takes the permutation only while the instance fades.

None of these depends on the distance from the eye, so the stipple is a patch of the pixel shaders.

## The stipple

`dxbc_stereo::stipple_near_eye` puts a prologue ahead of a pixel shader's first instruction. It discards a pixel when the threshold of a 4×4 Bayer tile at the pixel is at or above the share of pixels the distance keeps:

- The distance is along the pixel's own view ray: `SV_Position.w`, which a perspective projection makes the view depth along the eye's axis, times the length of the ray that reaches unit depth at the pixel. The view depth alone would not do. It shrinks as a still point nears the edge of a wide view, so a hand 25 cm away would start to fade as the head turned, and at the edge the band would begin about 38 cm out.
- The share is `min_coverage` at and within `stippled_within_m`, every pixel beyond `opaque_from_m`, and linear between. The band is data (`data/render/render.toml`, `near_stipple`).
- The tile repeats every four pixels, so under the collapse an eye's half draws the same pattern as an eye-sized render whenever the eye's width is a multiple of four.

What the prologue reads comes from a small constant buffer of the mod's, on a pixel-stage slot that neither the game's shaders nor the mod's other rewrites use (`near_stipple/constants.rs`): each eye's rays over its pixels, the first column of the right eye's half where one target holds both eyes, the band, and where the hands on an aimed gun are in each eye's view ([below](#an-aimed-gun-and-the-hands-on-it-stay-solid)). The rays come from each eye's own projection, without the sub-pixel jitter. Each distinct set of contents is one immutable buffer, kept and bound again, so a live edit of the band takes effect at the next draw and rebuilds no shader.

## The variants and their binding

The stippled shaders are variants of the engine's own, bound only for the player's draws, so the rest of the world keeps the engine's shaders and their early depth test (`crates/jc3vr-render/src/hooks/graphics_engine/scene/near_stipple/`):

- The fragment-program creation hook keeps the bytecode each pixel shader was created from, the payload's other rewrites included, as private data on the shader. That costs about the bundle's pixel-shader bytecode, 9 MB.
- The variant is built from that bytecode the first time the player's geometry draws with the program, and hangs off the same shader.
- A block binds its pixel shader through [`SetFragmentProgram`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::draw::SetFragmentProgram) in its setup, which usually runs before the draw. The context skips a bind of the program it has bound ([`HContext_t::m_FragmentProgram`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::HContext_t##field-m_FragmentProgram)).
- The character, skin, and general blocks' draw detours open a scope around each of the player's draws. The scope rebinds the context's program with its variant when it opens and swaps the variant in for every bind inside it. When it closes, it binds the engine's program again, so a following block that skips its setup draws with the engine's shader.
- The scope owns a reference to each variant it binds until it closes. The engine's shader holds one too, but another thread that builds the same variant replaces it, which would otherwise free the shader between the lookup and the bind.
- A depth-only draw binds no pixel shader. The scope binds a stipple of its own there (`crates/jc3vr-render/shaders/near_stipple_depth_ps.hlsl`, which writes nothing, with the same prologue), so the depth the prepasses leave matches the pixels the colour pass keeps, and the world behind a dropped pixel is drawn.
- The shadow, reflection, mirror, and reflective-shadow passes are left alone, so the player keeps a whole shadow.

## Which draws are the player's

A draw is the player's when its render info is one the character hook published (`player_draw::player_draw` in the view crate):

- the player character's model slots ([`AnimatedModel::m_ModelInstances`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::AnimatedModel##field-m_ModelInstances)), as the head hide uses;
- the model slots of the wingsuit and parachute objects the inventory holds ([`Inventory::m_Wingsuit`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##field-m_Wingsuit), [`Inventory::m_Parachute`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##field-m_Parachute)), each a [`SkeletalAnimatedObject`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/skeletal_animated_object::SkeletalAnimatedObject) with an animated model of its own;
- the boost wingsuit's guns ([`WingsuitObject::m_Weapons`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/skeletal_animated_object::WingsuitObject##field-m_Weapons)), each a weapon of its own, empty for a wingsuit without guns;
- the guns and model parts of every weapon the player carries. The inventory's slots ([`Inventory::m_Weapons`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##field-m_Weapons)) hold only some of them; the mod keeps the rest beyond the slots, docked on the body or armed in a hand ([two-handed-inventory.md](../input/two-handed-inventory.md)), and the weapon handling hands those over through the held-item seam (`controllers::held::each_kept_weapon`);
- the grappling device on the forearm, which the hook ([`Inventory::m_GrapplingHook`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##field-m_GrapplingHook)) holds no field for: the rigid objects among the hook's children ([`GameObject::m_Children`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameObject##field-m_Children)), each drawn from its own model instance through character blocks.

The body crate's character hook publishes them on the game thread (`hooks::character::carried`), and the render crate's draws read them, so the render hooks name no crate of the gameplay stack. The test is pointer identity, so another character's geometry, the world's, and a vehicle's are never stippled.

The grenade, the C4 charge, and the magazine drawn on the belt and in a hand are model instances of the mod's own, not weapons, and are not covered. Neither are the grapple's wires.

## An aimed gun and the hands on it stay solid

The stipple is held back on a gun being aimed. A scope shows its picture only with the eye within `scope.lens.max_eye_distance_m` of the eyepiece, where the stipple would leave at most half of the housing, and a shouldered rifle's stock and rear sight lie within the band.

A gun is aimed (`weapons::aimed`) while the aim-down-sights pose has raised it ([physical-weapons.md](../input/physical-weapons.md#aiming-down-the-sights)): its sights or its scope on the eye, or its stock in the shoulder. A gun of any kind is also aimed while it is sighted along, with the hand within `aimed.sight_reach_m` of the eye and pointing within `aimed.sight_cone_deg` of the gaze, which is the test that fades the ammunition counter. The hold-back eases in and out over `aimed.solid_ease_s` (`data/weapons/handling.toml`), a gun leaving the hand included, by raising the least share of pixels drawn.

The hands on that gun stay solid with it: the one that holds it, and the one at its foregrip. They are one model with the arms, the shoulders, and the collar, which come nearest to the eye exactly when a stock is shouldered, so the model as a whole cannot be held solid. The stipple is held back by place instead. Around each such hand the prologue keeps every pixel of the body within `near_stipple.hand_whole_m` of the palm, and fewer out to `near_stipple.hand_none_m`, where the forearm fades as it would without the gun. The prologue rebuilds each pixel's point in the eye's view from the ray and the depth it already has, and measures from the two palms, which `weapons::aimed` publishes once a frame from where the hands were drawn. A frame's palms serve the next frame's draws. They are placed from the camera, and a hand on a gun at the eye moves little against it between two frames.

## Coverage in the log

A model drawn through a block the scope does not hook is the player's and is never stippled, which nothing says until it fills the view. The log settles it for each carried model:

- `near stipple: the player carries a model`, once per kind of model, names the render-block types in its LODs. The stipple opens around the character, character skin, and general blocks.
- `near stipple: a carried model stipples`, once per model instance, when one of its colour draws first takes a stippled shader.
- `near stipple: no stipple has opened for a carried model`, once, when the model has been shown for `diagnostics.stipple_unopened_s` without one, or is put away without one. A model that was never in view gives this line too, as does a gun aimed all that time, so read it with the block types.

## Anti-aliasing

The pattern is fixed to the pixels. With no anti-aliasing (the default) and with the game's own, it holds still in the image while the geometry moves behind it. Under a temporal resolve it softens toward an even blend, since the history averages neighbouring pixels.

FSR reprojects the player's geometry by the camera's motion, since the velocity pass does not draw it ([fsr.md](fsr.md#the-hybrid-decode)). On solid geometry its colour clamp corrects that. Under the stipple the clamp's neighbourhood holds the geometry and the world behind it, so nothing is rejected, and the detail of an arm that moves with the head smears away along the turn. The mod therefore hands FSR a reactive mask of `near_stipple.fsr_reactive` over every pixel with depth nearer than the band's far edge beside it (`near_stipple::reactive_mask`), written by the motion-vector decode. TAA has the same wrong motion but keeps more of the current frame in motion, and leaves the detail legible, so it has no mask: less history traded its smear for flicker, and a tighter colour box took off a quarter of the smear at best.

These were compared offline, with the mod's TAA shader and the FSR library run over a synthetic scene: a textured cylinder 13 cm from the eye before a plane 3 m away, at the headset's pixel density. The numbers are mean differences in 8-bit levels from a supersampled alpha blend, over 4×4 blocks. The first is the smear, the second its change from frame to frame:

| Motion | None | TAA | FSR without the mask | FSR with the mask |
|---|---|---|---|---|
| Still | 1.5, 0.0 | 1.5, 0.1 | 3.8, 0.1 | 1.4, 0.2 |
| Camera panning past a still arm | 1.7, 0.7 | 4.0, 1.1 | 5.1, 1.3 | 3.5, 1.1 |
| Head turning, the arm with it | 1.6, 0.5 | 3.7, 0.5 | 5.5, 0.7 | 2.7, 0.6 |
| Arm moving before a still camera | 1.8, 0.8 | 6.0, 2.2 | 9.2, 2.5 | 3.2, 1.9 |

Shifting the tile every frame, so that the history averages it out, gives a smoother blend at rest under both resolves, but flickers more in motion under them, and with no anti-aliasing every pixel of the band flickers. The tile is therefore not shifted.

## The two eyes

Both eyes use the same tile at the same pixel positions of their own images. A near surface lies hundreds of pixels apart in the two images, and by a different amount at each depth, so on the surface the two patterns are unrelated: in the synthetic scene, at an even half coverage, both eyes see 22 % of the surface's points, neither sees 30 %, and 48 % are seen by one eye alone, as for two independent patterns. That could show as binocular rivalry, at the scale of a pixel.

Placing the tile by the point's position from between the eyes, which each eye can compute from its own depth, does not help at the pattern's present size: each eye samples the tile at its own pixel centres, and 46 % of the points still differ. With cells two pixels wide it falls to 24 %, for a pattern twice as coarse. Whether the present pattern causes rivalry needs a headset, and the coarser cell is the change to try if it does.

## The near-field hide

The near-field hide (`controllers::locomotion::near_field`) collapses the neck, clavicles, upper chest, and harness while the eye is within a few centimetres of the torso's joints: the eye is inside the body, and those surfaces would fill the view from within. The stipple complements it rather than replacing it:

- The hide handles the eye inside the torso, where a screen door at `min_coverage` would still lay a dotted surface across the whole view. Removing the geometry is the right answer there.
- The stipple handles a part of the body in front of the eye: an arm, a hand, the wing membrane, a held weapon, none of which the hide touches.
- The skin-coloured cones the collapse leaves at the collar are the player's geometry near the eye, so the stipple thins them too.

## Switches and tests

`stereo.near_stipple` turns it on and off (on by default, VR only), from the debug UI's stereo section. The capture harness's `[visual_overrides] near_stipple = "disabled"` leaves it out of every mode of a scene.

The prologue runs on a device in the render crate's tests, for an eye alone and for both halves of a shared target: the pixels the depth-only stipple keeps are exactly those the band admits at each pixel's distance, and those around the hands kept whole.

The harness cannot pose the controllers or stage the wingsuit, so it checks the stipple with its camera pushed against the player's body from above, and 15 cm outside the grappling device on his left forearm. Five things were verified there on 20 December, while the band measured the view depth rather than the distance:

- The draw census shows the player's character, skin, and general draws, and their prepass draws, bound to unregistered shaders (the variants), and every other draw to the engine's. A world prop 15 cm from the camera stays solid.
- The player's gear within the band shows the 4×4 screen door, with the ground drawn through it and no holes.
- Every pixel the depth buffer keeps within the band sits on a tile cell whose threshold is below the share its depth gives, and within `stippled_within_m` only the four cells of the minimum share survive. With the stipple left out, tens of thousands of pixels break that. Since the depth buffer holds only the pixels the prepass and the colour pass both kept, this also shows the two passes drop the same pixels.
- The images match between single-pass and multipass in both eyes, to the multipass repeat's noise.
- Beside the forearm, the grappling device fills the top half of the view without the stipple. With it, the device is a screen door over the torso and the sky behind it, and its pixels within `stippled_within_m` survive only on the four cells of the minimum share.

`tools/rendering/experiments/near_stipple_forearm.toml` and `near_stipple_forearm_motion.toml` render Rico's left side from within the band under each anti-aliasing in both stereo modes, still and moving. On 22 December they ran at 1280x1440 an eye with the camera 13 cm from his jacket still and 7 cm moving at the nearest, with the band measuring the distance:

- Of the 219,000 to 407,000 pixels an eye keeps within the band, none lies off the tile cells its distance keeps, in either eye, stereo mode, motion, or anti-aliasing. The share kept on a flat surface at a given distance is the curve's to the nearest sixteenth.
- At the still camera, single-pass and multipass differ by more than 1% in depth, a pixel kept by one alone included, at some 40 pixels an eye.
- TAA and FSR blend the dots toward an even tint, still and moving, and Rico's textures stay legible. SMAA keeps the dots, but takes them for edges and blends some away where the world behind is much brighter, so the near surface looks thinner there.

The player's idle pose drifts between experiments of one staging, so an image with the stipple and one without it are not of the same pose; the pattern check reads one image alone.

The boost wingsuit's guns cannot be staged either. They are weapons, published by the same walk as the inventory's, so their coverage rests on that walk and needs a headset to see.

The wing membrane's render-block type is not confirmed. A skeletal animated object marks its general blocks skinned, which suggests the general block, and both the general and the character blocks open the scope, so either way the membrane is covered. That, and the band's feel, need a headset.
