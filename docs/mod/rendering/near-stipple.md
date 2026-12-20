# The near-eye stipple

In the 18 December take (`t` 192.443), the wingsuit's left wing membrane, on the steering arm, came up to the eyes and filled the view. The mod now turns the player's own geometry into a screen door where it comes too close to an eye, the usual signal that an object is too close. The geometry is neither hidden nor moved. It fades from opaque to mostly see-through over a band of depth from the eye, in each eye's own view, in two-pass stereo and under the single-pass collapse alike.

## What the engine offers

The engine has no fade it applies to a character by its distance from the camera:

- The character and skin pixel shaders (`charactergear*`, `characterskin*`, and `characterhair*`) build no screen-door hash. Their masked permutations discard only on a texture's alpha ([shaders.md](../../engine/rendering/shaders.md#the-screen-door-hash)).
- A model instance's fade ([`ModelInstance::m_FadeAlpha`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelInstance##field-m_FadeAlpha)) moves the whole instance off the opaque lists. A character then draws with its forward-lit blend shaders: a uniform alpha blend of the whole model, the hands included, with no G-buffer, no prepass, and no subsurface skin.
- The general block's alpha-test permutation does build the screen-door hash, against a per-instance coverage its vertex shader passes down. That coverage is uniform over the instance, and the block takes the permutation only while the instance fades.

None of these depends on the depth from the eye, so the stipple is a patch of the pixel shaders.

## The stipple

`dxbc_stereo::stipple_near_eye` puts a prologue ahead of a pixel shader's first instruction. It discards a pixel when the threshold of a 4×4 Bayer tile at the pixel is at or above the share of pixels the depth keeps:

- The depth is `SV_Position.w`, the pixel's clip-space `w`, which a perspective projection makes the view depth along the eye's axis. Each eye's projection gives its own, so nothing per eye needs binding.
- The share is `min_coverage` at and within `stippled_within_m`, every pixel beyond `opaque_from_m`, and linear between. The band is data (`data/render/render.toml`, `near_stipple`) and is baked into each variant as immediates.
- The tile repeats every four pixels, so under the collapse an eye's half draws the same pattern as an eye-sized render whenever the eye's width is a multiple of four.

## The variants and their binding

The stippled shaders are variants of the engine's own, bound only for the player's draws, so the rest of the world keeps the engine's shaders and their early depth test (`crates/jc3vr-render/src/hooks/graphics_engine/scene/near_stipple.rs`):

- The fragment-program creation hook keeps the bytecode each pixel shader was created from, the payload's other rewrites included, as private data on the shader. That costs about the bundle's pixel-shader bytecode, 9 MB.
- The variant is built from that bytecode the first time the player's geometry draws with the program, and hangs off the same shader, tagged with the band it was built for. A change of the band rebuilds it on its next use.
- A block binds its pixel shader through [`SetFragmentProgram`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::draw::SetFragmentProgram) in its setup, which usually runs before the draw. The context skips a bind of the program it has bound ([`HContext_t::m_FragmentProgram`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::HContext_t##field-m_FragmentProgram)).
- The character, skin, and general blocks' draw detours open a scope around each of the player's draws. The scope rebinds the context's program with its variant when it opens and swaps the variant in for every bind inside it. When it closes, it binds the engine's program again, so a following block that skips its setup draws with the engine's shader.
- A depth-only draw binds no pixel shader. The scope binds a stipple of its own there (`crates/jc3vr-render/shaders/near_stipple_depth_ps.hlsl`, which writes nothing, with the same prologue), so the depth the prepasses leave matches the pixels the colour pass keeps, and the world behind a dropped pixel is drawn.
- The shadow, reflection, mirror, and reflective-shadow passes are left alone, so the player keeps a whole shadow.

## Which draws are the player's

A draw is the player's when its render info is one the character hook published (`player_draw::is_player_draw` in the view crate):

- the player character's model slots ([`AnimatedModel::m_ModelInstances`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::AnimatedModel##field-m_ModelInstances)), as the head hide uses;
- the model slots of the wingsuit and parachute objects the inventory holds ([`Inventory::m_Wingsuit`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##field-m_Wingsuit), [`Inventory::m_Parachute`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##field-m_Parachute)), each a [`SkeletalAnimatedObject`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/skeletal_animated_object::SkeletalAnimatedObject) with an animated model of its own;
- the boost wingsuit's guns ([`WingsuitObject::m_Weapons`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/skeletal_animated_object::WingsuitObject##field-m_Weapons)), each a weapon of its own, empty for a wingsuit without guns;
- each weapon's guns and model parts, for the inventory's weapons and the wingsuit's guns alike;
- the grappling device on the forearm, which the hook ([`Inventory::m_GrapplingHook`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##field-m_GrapplingHook)) holds no field for: the rigid objects among the hook's children ([`GameObject::m_Children`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameObject##field-m_Children)), each drawn from its own model instance through character blocks.

The body crate's character hook publishes them on the game thread (`hooks::character::carried`), and the render crate's draws read them, so the render hooks name no crate of the gameplay stack. The test is pointer identity, so another character's geometry, the world's, and a vehicle's are never stippled.

## The near-field hide

The near-field hide (`controllers::locomotion::near_field`) collapses the neck, clavicles, upper chest, and harness while the eye is within a few centimetres of the torso's joints: the eye is inside the body, and those surfaces would fill the view from within. The stipple complements it rather than replacing it:

- The hide handles the eye inside the torso, where a screen door at `min_coverage` would still lay a dotted surface across the whole view. Removing the geometry is the right answer there.
- The stipple handles a part of the body in front of the eye: an arm, a hand, the wing membrane, a held weapon, none of which the hide touches.
- The skin-coloured cones the collapse leaves at the collar are the player's geometry near the eye, so the stipple thins them too.

## Switches and tests

`stereo.near_stipple` turns it on and off (on by default, VR only), from the debug UI's stereo section. The capture harness's `[visual_overrides] near_stipple = "disabled"` leaves it out of every mode of a scene.

The harness cannot pose the controllers or stage the wingsuit, so it checks the stipple with its camera pushed against the player's body from above, and 15 cm outside the grappling device on his left forearm. Five things are verified there:

- The draw census shows the player's character, skin, and general draws, and their prepass draws, bound to unregistered shaders (the variants), and every other draw to the engine's. A world prop 15 cm from the camera stays solid.
- The player's gear within the band shows the 4×4 screen door, with the ground drawn through it and no holes.
- Every pixel the depth buffer keeps within the band sits on a tile cell whose threshold is below the share its depth gives, and within `stippled_within_m` only the four cells of the minimum share survive. With the stipple left out, tens of thousands of pixels break that. Since the depth buffer holds only the pixels the prepass and the colour pass both kept, this also shows the two passes drop the same pixels.
- The images match between single-pass and multipass in both eyes, to the multipass repeat's noise.
- Beside the forearm, the grappling device fills the top half of the view without the stipple. With it, the device is a screen door over the torso and the sky behind it, and its pixels within `stippled_within_m` survive only on the four cells of the minimum share.

The player's idle pose drifts between experiments of one staging, so an image with the stipple and one without it are not of the same pose; the pattern check reads one image alone.

The boost wingsuit's guns cannot be staged either. They are weapons, published by the same walk as the inventory's, so their coverage rests on that walk and needs a headset to see.

The wing membrane's render-block type is not confirmed. A skeletal animated object marks its general blocks skinned, which suggests the general block, and both the general and the character blocks open the scope, so either way the membrane is covered. That, and the band's feel, need a headset.
