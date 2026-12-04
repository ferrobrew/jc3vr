# jc3vr

> [!WARNING]
> jc3vr is an unfinished mod that I'm still designing and developing. Early builds do not represent the experience I intend to deliver.
>
> I appreciate the enthusiasm, and I'm glad that it's being enjoyed, but I'd prefer that you wait until it's ready. Please don't package it for other people. I have much more planned before the grand reveal!

jc3vr is a total VR conversion for Just Cause 3, rebuilding it as a first-person, physics-driven VR sandbox with full motion controls and a seated gamepad mode.

## Physical hands and world interaction

- Velocity-driven Havok rigid-body hands that push, slap, and shove loose objects in the world.
- Picking up, carrying, and throwing world props with one or two hands, retaining real mass and collision.
- Swinging held world props as improvised melee weapons with momentum-calibrated impact damage and material-matched sounds.
- Momentum-calibrated fist punches that stumble or ragdoll characters on a real swing.
- Grabbing standing enemies to topple them into ragdoll, then dragging or throwing them by the nearest bone.
- Yanking or shoving characters with an empty hand without dealing lethal damage.
- Shattering car and building windows with hands or held weapons to open sight and reach lines.
- Freehand climbing, vaulting, and mantling on static world geometry.
- Climbing and hanging onto moving vehicles and helicopter skids in their local reference frame.
- Context-sensitive finger poses that wrap around pistol grips, magazines, ledges, crates, door handles, and collars.
- Category-coloured grab markers and weapon-icon grab hints.

## Independent weapons, reloading, and explosives

- Independent two-handed weapon loadout replacing the flatscreen game's single-weapon inventory, with each hand aiming, firing, and reloading on its own.
- Four physical body holsters at both hips and both shoulders with blind-reach attraction, haptic zone ticks, and swap-on-release.
- Held firearms simulated as Havok rigid bodies joined to the hands with per-class weight and damped sag springs.
- Per-hand damped recoil springs scaled by grip and two-handed bracing.
- Full-length barrel and stock collision that turns, slides, or retracts firearms against walls.
- Pistol-whipping and rifle-butt melee strikes with held firearms.
- Two-handed foregrip and stock bracing at any point along a long gun's frame.
- Passing held firearms directly from hand to hand.
- Disarming enemies by reaching into their hands or holsters, staggering them into an unarmed state.
- Grabbing weapons directly off world pickups, weapon racks, and military lockers.
- Manual magazine ejection via button tap or by pulling the magazine free with the off-hand.
- Drawing fresh magazines, shotgun shells, rockets, and revolver speedloaders from the belt pouch into the weapon's well.
- Knocking a spent magazine out of the well with a fresh magazine or a hand strike.
- One-handed belt reloading by pressing a weapon directly against its hip pouch.
- Physical revolver reloading with wrist-flick cylinder opening, tipping to dump spent casings, and speedloader seating.
- Round-in-the-chamber tracking and dropped magazines that keep their remaining ammo count on the ground.
- Physical grenades drawn from the chest pouch with pin pulling by hand, trigger, or teeth.
- Open-hand grenade throwing, live fuse cooking in the hand, and catching live grenades mid-air to throw back.
- Physical C4 charges drawn from the pouch, thrown or pressed directly onto surfaces, and retrievable after placement.
- Handheld physical C4 detonator with trigger detonation.

## Grapple, flight, and vehicles

- Sharp controller yank to zip along the grapple line or boost an active reel.
- Locking the grapple line mid-reel to swing on a physical rope, with cross-line motion to pump the swing and hand-over-hand line retrieval.
    - Swinging heavy objects and enemy ragdolls on the end of the grapple line like a wrecking ball.
- Hanging upright from ceilings and under helicopters on a short line with the other hand free to shoot.
- Grabbing the grapple line ahead of the wrist with the free hand to haul in tethered objects or redirect the anchor.
- Firing and attaching grapple tethers directly from vehicle seats.
- Grapple snatching that pulls distant weapons into the catching hand spin-oriented and ready to fire.
    - Grapple snatching grenades, placed C4, and loose props into the hand, or ripping car doors open from a distance.
- Arm-steered wingsuit flight where arm spread and wrist tilt control pitch and bank.
    - Throwing spread arms across the body to trigger a wingsuit barrel roll.
    - Flaring both palms into the wind to air-brake and land from the wingsuit.
    - Gesture-based wingsuit deploy and close.
    - Deploying the parachute by pulling a physical ripcord on the hip.
- Steering, diving, and braking the parachute with two physical overhead riser straps.
- Unlatching, swinging, slamming, and tearing off vehicle doors, hoods, and trunks by hand.
    - Pushing vehicle doors open from the inside with a palm.
    - Carjacking drivers by reaching through an open door or yanking them into a ragdoll through a smashed window.
- physical vehicle controls
    - Physical steering wheels and handlebars turned hand-over-hand, with rendered wheel rotation matching the hands.
    - Physical aircraft flight stick or yoke (with wrist-twist rudder) and throttle with an afterburner gate for nitrous.
    - Physical helicopter cyclic and collective controls.
    - Working physical horn hubs and cockpit nitrous switches, plus an in-game cockpit grip capture tool.
- Aiming built-in driver weapons with the dominant hand and firing handheld weapons independently from passenger or stunt seats.
- Two-handed mounted gunnery with physical handle grips, recoil kick, stepping behind the handles to enter the seat, and ripping mounted guns off their pintles.

## Full-body presence, neural IK, and locomotion

- In-process EgoPoser transformer neural network predicting full-body SMPL pelvis and 21 joint rotations from head and wrist tracking on Direct3D 11 compute shaders (or CPU).
- Grounded body rig with a geometric pelvis solver that classifies head motion into leaning, reaching, crouching, or stepping.
- Estimate-driven lower-body IK with a foot contact and swing solver for single steps and two-step turns.
- Tracking moving Havok supports so Rico's feet stay planted on moving trucks, boats, and aircraft decks.
- Bracing Rico's soles flat against wall faces while freehand climbing.
- Feeding the live VR body pose into Havok ragdoll muscle motors while hanging from a grapple line or parachute canopy.
- Procedural spine, neck, clavicle, and elbow-pole arm solver integrated into the engine's HumanIK pass.
- View-relative stick locomotion with steady on-foot head anchoring and stair-step smoothing.
- Three-step pause-menu body calibration measuring standing height, seated height, and T-pose arm span with Drillis-Contini segment scaling.
- Automatic standing vs. seated posture classification with floor-drop rejection.
- Physical crouching that drives the engine's crouch state and releases on a headroom ray.
- Head-to-wall push-back and per-eye comfort fades when the head enters geometry.
- Physical arm-stroke swimming with a per-hand paddle propulsion model alongside right-stick swimming and head-pitch diving.

## Spatial HUD, controls, and comfort

- Scaleform HUD redirected into a critically damped floating stereo panel in world space with true stereo depth.
- 3D world markers reprojected onto visible scene geometry at their true world positions.
- Dynamic context-sensitive controls summary on the back of the off-hand wrist showing currently eligible actions.
- Native Scaleform VR settings tabs (`BODY`, `CONTROLS`, `COMFORT`, and `DISPLAY`) injected into the game's pause menu without modifying game archives.
- Seven-primitive per-hand haptic mixer layered over native engine and vehicle rumble.
- Seated gamepad + head-tracking control scheme that falls back cleanly to standard weapon, grapple, and vehicle controls.

## Stereo rendering and performance

- Single-pass instanced stereo rendering both eyes in one geometry walk over a double-wide target via `SV_ViewportArrayIndex`.
- Static foveated rendering via quad-aligned radial stencil masking, depth-only terrain detail passes, and inverse-square neighbourhood reconstruction.
- Single-pass compute temporal anti-aliasing (TAA) resolve with YCoCg variance clipping and Catmull-Rom history.
- FidelityFX Super Resolution (FSR 2.2.1) integration with 8-bit velocity decoding, f64 per-eye stereo motion-vector correction, depth-reconstructed camera motion, and Halton sub-pixel jitter.

## Architecture and documentation

The mod is a Rust workspace built on [`jc3gi`](jc3gi) (`pyxis`-generated engine bindings) and hot-reloadable TOML tuning files under [`data/`](data).

- [docs/README.md](docs/README.md): full documentation index
- [docs/architecture.md](docs/architecture.md): crate layout and frame loop
- [CONTRIBUTING.md](CONTRIBUTING.md): development conventions
