# jc3vr

> [!WARNING]
> jc3vr is an unfinished mod that I'm still designing and developing. Early builds do not represent the experience I intend to deliver.
>
> I appreciate the enthusiasm, and I'm glad that it's being enjoyed, but I'd prefer that you wait until it's ready. Please don't package it for other people. I have much more planned before the grand reveal!

jc3vr is a total VR conversion for Just Cause 3, rebuilding it as a first-person, physics-driven VR sandbox with full motion controls and a seated gamepad mode.

## Physical hands and world interaction

- Physical hands with real collision that push, slap, and shove loose objects, stop at car and building windows and shatter them with a deliberate punch, and pick up, carry, or throw world props one- or two-handed with their real mass, a long prop's far end dropping unless the hands are spread along it. A deliberate throw reaches for what the player was looking at.
- Improvised melee combat with held props (using velocity-based impact damage and material-matched sounds) and momentum-driven fist punches that stumble or ragdoll enemies.
- Unarmed grappling to yank or shove characters non-lethally, or grab standing enemies to topple them and drag them with one hand, carry them with two, and throw them by the nearest limb.
- Freehand climbing, vaulting, and mantling on world geometry, pulling over a ledge by drawing the arms in or with a jump, springing off a bare wall with a jump, as well as climbing and hanging onto moving vehicles, their door frames included, and helicopter skids.
- Context-sensitive finger posing that wraps around grips, magazines, ledges, crates, door handles, and collars, paired with a glow round what a hand can take, grab markers, and weapon-icon hints.

## Independent weapons, reloading, and explosives

- Independent two-handed weapon loadout replacing the flatscreen single-weapon inventory, with each hand aiming, firing, and reloading on its own:
    - Hand-to-hand weapon passing and four physical body holsters (both hips and both shoulders) with blind-reach attraction, haptic ticks, and swap-on-release.
    - Grabbing weapons directly off world pickups, weapon racks, and military lockers, or disarming enemies by reaching straight into their hands or holsters.
- Physical firearm handling with per-class weight, grip-scaled physical recoil, two-handed foregrip and stock bracing anywhere along a long gun's frame, full-length barrel and stock wall collision, and pistol-whip or rifle-butt melee strikes.
- Sniper scopes that work as telescopes: the glass shows both eyes the world magnified and drawn afresh, from the shoulder out to arm's length, with the crosshair staying on the target as the eye moves and the picture darkening from one side as it leaves the axis.
- Manual reloading with belt-drawn magazines, shotgun shells, rockets, and speedloaders:
    - Button or off-hand magazine release, knocking a spent magazine out of the well with a fresh magazine or hand strike, and one-handed reloading by pressing a weapon against the hip pouch.
    - Physical revolver reloading with wrist-flick cylinder opening, tipping to dump spent casings, and speedloader seating.
    - Round-in-the-chamber tracking and dropped magazines that retain their remaining ammo count on the ground.
- Physical grenades drawn from the chest pouch with pin pulling by hand, trigger, or teeth, live fuse cooking in the hand, and mid-air catching to throw live grenades back.
- Physical C4 charges drawn from the pouch, thrown or pressed directly onto surfaces, retrievable after placement, and triggered with a handheld physical detonator.

## Grapple, flight, and vehicles

- Physical grapple line handling:
    - Sharp controller yank to zip along the line or boost an active reel.
    - Locking the line mid-reel to swing on a physical rope (with arm motion to pump the swing and hand-over-hand climbing), or hanging one-handed from ceilings and helicopters with the other hand free to shoot.
    - Grabbing the line ahead of the wrist with the free hand to haul in tethered objects, redirect the anchor, or swing heavy objects and enemy ragdolls like a wrecking ball.
    - Firing and attaching grapple tethers directly from vehicle seats.
- Grapple snatching that yanks distant weapons into the catching hand spin-oriented and ready to fire, pulls grenades, placed C4, and loose props into the hand, or rips car doors open from a distance.
- Gesture-controlled wingsuit and physical parachute:
    - Arm-steered wingsuit flight where arm spread and wrist tilt control pitch and bank, throwing spread arms across the body triggers a barrel roll, and flaring both palms into the wind air-brakes into a landing.
    - Parachute deployment via a physical hip ripcord, with two overhead riser straps for steering, diving, and braking.
- Physical vehicle entry and carjacking: unlatching, swinging, slamming, and tearing off doors, hoods, and trunks by hand, pushing doors open from the inside with a palm, and carjacking drivers through an open door or a smashed window.
- Hands-on vehicle controls across land, sea, and air:
    - Hand-over-hand steering wheels and handlebars with matching wheel rotation and working horn hubs.
    - Aircraft flight stick or yoke (with wrist-twist rudder), throttle with an afterburner gate for nitrous, and cockpit nitrous switches.
    - Helicopter cyclic and collective controls.
    - A live camera view of the road where there are no windows: on the dashboard monitor of the CS Baltdjur, and on a monitor in the tanks, in a cabin that turns with the turret.
- Vehicle combat and mounted gunnery: aiming built-in driver weapons and tank turrets with the dominant hand, firing handheld weapons from passenger or stunt seats, and operating mounted guns two-handed with physical handle grips, recoil kick, and the ability to rip them off their mounts.

## Full-body presence, neural IK, and locomotion

- Full-body avatar driven from head and wrist tracking, combining an in-process neural pose estimator (EgoPoser running on GPU compute shaders) with a grounded pelvis, spine, arm, and foot-stepping IK rig that distinguishes leaning, reaching, crouching, and stepping.
- Surface- and state-aware body physics:
    - Feet stay planted on moving trucks, boats, and aircraft decks.
    - Soles brace flat against wall faces while freehand climbing.
    - The live VR body pose drives the ragdoll while hanging from a grapple line or parachute canopy.
- Three-step pause-menu body calibration measuring standing height, seated height, and T-pose arm span to scale limb and torso segments to the player's proportions, alongside automatic standing-versus-seated posture detection.
- View-relative stick locomotion with stair smoothing, physical crouching with overhead clearance checks, and physical arm-stroke swimming with head-pitch diving.
- Legs that follow the stick's direction: Rico's hips and legs turn toward where he moves, and his feet step sideways and backward, on the ground, on a vehicle's roof, and on a moving deck. Each step he takes, there or on the spot, is heard as the foot lands.
- Roomscale head-to-wall push-back and per-eye comfort fades when the head enters geometry.
- Rico's own body, wingsuit, parachute pack, and weapons dissolve into a see-through screen door as they come within a hand's breadth of the eyes, so a wing or an arm swept across the view reads as too close instead of filling it.

## Spatial HUD, controls, and comfort

- World-space floating stereo HUD panel, 3D objective and target markers projected onto scene geometry at their true world depth, and a context-sensitive wrist display showing currently available actions.
- Native VR settings tabs (`BODY`, `CONTROLS`, `COMFORT`, and `DISPLAY`) integrated directly into the in-game pause menu.
- Spatial per-hand haptics layered over native weapon, engine, and vehicle rumble.
- Seated gamepad + head-tracking control scheme that falls back cleanly to standard weapon, grapple, and vehicle controls.

## Stereo rendering and performance

- Single-pass instanced stereo rendering both eyes in a single geometry submission.
- Static foveated rendering that masks peripheral shading and reconstructs outer-ring pixels on the GPU.
- Stereo-aware compute temporal anti-aliasing (TAA) and FidelityFX Super Resolution (FSR 2.2) upscaling with per-eye motion-vector reconstruction.

## Session recording

By default, video recording starts automatically when the mod starts, from the first rendered eye views. Builds can disable this startup behavior ([session capture](docs/mod/capture.md#session-recording)). Tracking starts when the player character is available. F1 stops or restarts both. Recording files are stored in the session output directory; see [session capture](docs/mod/capture.md) for encoding and limitations.

## Architecture and documentation

The mod is a Rust workspace built on [`jc3gi`](jc3gi) (`pyxis`-generated engine bindings) and hot-reloadable TOML tuning files under [`data/`](data).

- [docs/README.md](docs/README.md): full documentation index
- [docs/architecture.md](docs/architecture.md): crate layout and frame loop
- [CONTRIBUTING.md](CONTRIBUTING.md): development conventions
