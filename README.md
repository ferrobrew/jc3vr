# jc3vr

> [!WARNING]
> jc3vr is an unfinished mod that I'm still designing and developing. Early builds do not represent the experience I intend to deliver.
>
> I appreciate the enthusiasm, and I'm glad that it's being enjoyed, but I'd prefer that you wait until it's ready. Please don't package it for other people. I have much more planned before the grand reveal!

jc3vr is a total VR conversion for Just Cause 3, turning the third-person action game into a first-person, physics-driven VR sandbox with full motion controls and a seated gamepad mode.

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
- Suppressing automatic stunt-position snapping while climbing a vehicle until physically mantling onto the roof.
- Context-sensitive finger poses that wrap around pistol grips, magazines, ledges, crates, door handles, and collars.
- Category-coloured grab markers and weapon-icon grab hints.

## Independent weapons, reloading, and explosives

- Independent two-handed weapon loadout replacing the flatscreen game's single-weapon inventory, with each hand aiming, firing, and reloading on its own.
- Splitting dual-wield pistol pairs into two independent single pistols with separate magazines.
- Four physical body holsters at both hips and both shoulders with blind-reach attraction, haptic zone ticks, and swap-on-release.
- Carrying additional weapons on the body beyond the base game's slot limit, persisted across saves.
- Floating world markers and automatic socket recovery for dropped weapons left behind at speed.
- Held firearms simulated as Havok rigid bodies joined to the hands with per-class weight and damped sag springs.
- Per-hand damped recoil springs scaled by grip and two-handed bracing.
- Full-length barrel and stock collision that turns, slides, or retracts firearms against walls.
- Pistol-whipping and rifle-butt melee strikes with held firearms.
- Self-damage when firing a weapon pointed at the player's own body.
- Two-handed foregrip and stock bracing at any point along a long gun's frame.
- Passing held firearms directly from hand to hand.
- Per-weapon sight-line alignment, stock-to-shoulder cheek weld, and an in-game sight calibration tool.
- Magnified sniper scope lenses rendered behind the eyepiece without a second scene pass.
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
- Visible grenade, C4, detonator, and spare magazine models rendered on Rico's body pouches when stocked.
- Optional motion-controlled weapon selection wheel.

## Grapple, flight, and vehicles

- Forearm-aimed grapple mounted on the off-hand wrist.
- Sharp controller yank to zip along the grapple line or boost an active reel.
- Locking the grapple line mid-reel to swing on a physical rope, with cross-line motion to pump the swing and hand-over-hand line retrieval.
- Hanging upright from ceilings and under helicopters on a short line with the other hand free to shoot.
- Grabbing the grapple line ahead of the wrist with the free hand to haul in tethered objects or redirect the anchor.
- Firing and attaching grapple tethers directly from vehicle seats.
- Carrying grapple reel momentum smoothly into freefall, the wingsuit, or the parachute.
- Grapple snatching that pulls distant weapons into the catching hand spin-oriented and ready to fire.
- Grapple snatching grenades, placed C4, and loose props into the hand, or ripping car doors open from a distance.
- Swinging heavy objects and enemy ragdolls on the end of the grapple line like a wrecking ball.
- Arm-steered wingsuit flight where arm spread and wrist tilt control pitch and bank.
- Throwing spread arms across the body to trigger a wingsuit barrel roll.
- Flaring both palms into the wind to air-brake and land from the wingsuit.
- Gesture-based wingsuit deploy and close.
- Deploying the parachute by pulling a physical ripcord on the hip.
- Steering, diving, and braking the parachute with two physical overhead riser straps.
- Unlatching, swinging, slamming, and tearing off vehicle doors, hoods, and trunks by hand.
- Pushing vehicle doors open from the inside with a palm.
- Carjacking drivers by reaching through an open door or yanking them into a ragdoll through a smashed window.
- Physical steering wheels and handlebars turned hand-over-hand, with rendered wheel rotation matching the hands.
- Physical aircraft flight stick or yoke (with wrist-twist rudder) and throttle with an afterburner gate for nitrous.
- Physical helicopter cyclic and collective controls.
- Working physical horn hubs and cockpit nitrous switches, plus an in-game cockpit grip capture tool.
- Aiming built-in driver weapons with the dominant hand and firing handheld weapons independently from passenger or stunt seats.
- Two-handed mounted gunnery with physical handle grips, recoil kick, stepping behind the handles to enter the seat, and ripping mounted guns off their pintles.

## Full-body presence, neural IK, and locomotion

- In-process EgoPoser transformer neural network predicting full-body SMPL pelvis and 21 joint rotations from head and wrist tracking on Direct3D 11 compute shaders (or CPU).
- Grounded body rig with a geometric pelvis solver that classifies head motion into leaning, reaching, crouching, or stepping.
- Closed-loop physical step commit that drives the engine's character proxy when walking in roomscale.
- Two-layer head-to-chest and head-to-legs yaw follow that prevents walk sway from flipping the body.
- Estimate-driven lower-body IK with a foot contact and swing solver for single steps and two-step turns.
- Tracking moving Havok supports so Rico's feet stay planted on moving trucks, boats, and aircraft decks.
- Bracing Rico's soles flat against wall faces while freehand climbing.
- Feeding the live VR body pose into Havok ragdoll muscle motors while hanging from a grapple line or parachute canopy.
- Procedural spine, neck, clavicle, and elbow-pole arm solver integrated into the engine's HumanIK pass.
- Stripping canned upper-body weapon stances on foot so motion controllers alone drive the arms and spine.
- Sixteen-state animation handover arbiter across vehicles, stunts, grapple, swimming, flight, climbs, and ragdolls.
- View-relative stick locomotion with steady on-foot head anchoring and stair-step smoothing.
- Central act arbiter that filters out vanilla turn-in-place and auto-holster animations.
- Three-step pause-menu body calibration measuring standing height, seated height, and T-pose arm span with Drillis-Contini segment scaling.
- Automatic standing vs. seated posture classification with floor-drop rejection.
- Physical crouching that drives the engine's crouch state and releases on a headroom ray.
- Head-to-wall push-back and per-eye comfort fades when the head enters geometry.
- Configurable vehicle seat entry and exit camera transitions (`Ride`, `Instant`, or `Fade`).
- Physical arm-stroke swimming with a per-hand paddle propulsion model alongside right-stick swimming and head-pitch diving.
- Head-bone collapse in colour passes to hide the player's own face mesh while keeping the full body shadow intact.

## Spatial HUD, controls, and comfort

- Scaleform HUD redirected into a critically damped floating stereo panel in world space with true stereo depth.
- 3D world markers reprojected onto visible scene geometry at their true world positions.
- Spatial HUD atlas splitting individual Scaleform clips onto the body: ammo counters on each gun, tether count on the forearm, and health bar on the wrist.
- Dynamic context-sensitive controls summary on the back of the off-hand wrist showing currently eligible actions.
- Native Scaleform VR settings tabs (`BODY`, `CONTROLS`, `COMFORT`, and `DISPLAY`) injected into the game's pause menu without modifying game archives.
- Motion-controller laser pointer for interacting with native Scaleform menus and the 3D world map.
- Dual-clock slow motion keeping player arm tracking, swing speeds, and throw velocities in real time while the world clock slows down.
- Seven-primitive per-hand haptic mixer layered over native engine and vehicle rumble.
- Grapple and flight view-comfort filters that suppress involuntary camera roll, pitch, and look-steer.
- Seated gamepad + head-tracking control scheme that falls back cleanly to standard weapon, grapple, and vehicle controls.
- Background window-focus override keeping the VR session active when the desktop window is unfocused.

## Stereo rendering and performance

- OpenXR session running directly on the engine's Direct3D 11 device with per-eye off-axis reverse-Z projections.
- Single-pass instanced stereo rendering both eyes in one geometry walk over a double-wide target via `SV_ViewportArrayIndex`.
- In-memory DXBC bytecode rewriter (`dxbc-stereo`) applying ~40 vertex, hull, domain, and pixel shader rewrites at shader creation time.
- Exact view-projection remapping and f64 clip-space reprojection fallback for baked-matrix shaders.
- Single-submission stereo draws for GPU-indirect vegetation (via compute-doubled indirect args) and hardware-instanced render blocks (via doubled `InstanceDataStepRate`).
- Per-eye screen-space localisers for ambient occlusion, screen-space reflections, screen-space decals, clustered froxel light grids, and post-process bloom/glare across the double-wide seam.
- Static foveated rendering via quad-aligned radial stencil masking, depth-only terrain detail passes, and inverse-square neighbourhood reconstruction.
- Preserving the 1-in-4 normal sample grid inside the foveation mask so half-resolution ambient occlusion remains artefact-free.
- Single-pass compute temporal anti-aliasing (TAA) resolve with YCoCg variance clipping and Catmull-Rom history.
- FidelityFX Super Resolution (FSR 2.2.1) integration with 8-bit velocity decoding, f64 per-eye stereo motion-vector correction, depth-reconstructed camera motion, and Halton sub-pixel jitter.
- Binocular-union frustum widening across camera, terrain, model, and character spawn culls, with software occlusion culling disabled.
- Sun-shadow cascade anchor correction, yaw-stabilised cascade fitting, and binary patching of 159 shaders to eliminate screen-space PCF shadow dither mismatch between eyes.
- Twenty-point double-draw state save-and-restore ledger ensuring multi-dispatch stereo advances engine state, particles, and exposure metering once per frame.
- Suppression of flatscreen motion blur, depth of field, and SMAA T2X.
- Render-rate presentation layer re-posing the camera, upper spine, arms, hands, and held objects from the latest OpenXR tracking sample on every headset frame above the 30 Hz simulation.
- Mod-owned back buffer decoupling headset render resolution from the desktop window swapchain.
- Worker-thread OpenXR frame submission (`xrEndFrame`), unsynced desktop mirror present, overlapped render update, and large-L3 cache CCD thread affinity (`large_cache_cores`).

## Tooling and developer infrastructure

- In-headset grabbable `egui` debug panel anchored to the cockpit frame with nine diagnostic pages, live status rows, environment controls, and a live TOML data-file tree editor.
- Lock-free hot-reloadable TOML tuning and extracted game tables (`data/`) with CI-checked rustdoc comments.
- `.jc3trk` flight recorder with a lookback ring buffer capturing OpenXR tracking, skeleton poses, physics forces, and mod events.
- Offline `tracking-synth` tool for replaying and evaluating the body rig and neural estimator against recorded sessions without a headset.
- Automated Rerun (`.rrd`) 3D scene and keyframe-aligned video exporter with a single-frame camera-flash detector.
- Sub-minute GPU visual-diffing capture harness and automated frame-time/CPU/GPU benchmark suite with hot DLL reinjection (`--reload`).
- Director and trailer staging tools with render-active pause, slow-motion control, teleport bookmarks, entity spawner, and clean-view overlay toggle.
- Reconstructed in-game CPU and GPU frame profiler built on surviving Direct3D 11 timestamp queries.
- Thirteen-crate layered Rust workspace enforced at test time by `layering-guard`.

## Architecture and documentation

See [docs/README.md](docs/README.md) for the full documentation index, [docs/architecture.md](docs/architecture.md) for the crate layout and frame loop, [docs/roadmap.md](docs/roadmap.md) for project status, and [CONTRIBUTING.md](CONTRIBUTING.md) for development conventions. The mod is a Rust workspace built on [`jc3gi`](jc3gi) (`pyxis`-generated engine bindings) and hot-reloadable TOML tuning files under [`data/`](data).
