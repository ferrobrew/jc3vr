# Documentation index

`docs/` is split by nature and then by subject. `engine/` records reverse-engineered ground truth about Just Cause 3 as it is, independent of the mod. `mod/` specifies the mod's design and shipped implementation. `issues/` holds investigations scoped to individual bugs. `sessions/` records headset playtest logs and is not edited after the fact.

Start with [architecture.md](architecture.md) for the payload lifecycle, the path of a frame, the crate dependency rules, and the pointer types for the game's objects. Code and docs cite [engine/rendering/rendering.md](engine/rendering/rendering.md) by section number (`rendering §N`), so its section numbers stay stable.

## Mod design and implementation (`mod/`)

### Core runtime, UI, and data (`mod/`)

| Document | Scope |
| --- | --- |
| [vr-runtime.md](mod/vr-runtime.md) | OpenXR session, frame loop, off-axis projection, per-eye resolution, and desktop mirror. |
| [threading.md](mod/threading.md) | Thread roles, VR runtime lock rules and guards, and the game simulation tick. |
| [lifecycle.md](mod/lifecycle.md) | Startup order, shutdown preparation, hook removal, and module teardown. |
| [resource-cache.md](mod/resource-cache.md) | A larger handle table for the game's resource cache, which can otherwise fill and crash the game while a distant place loads. |
| [settings.md](mod/settings.md) | User settings aggregate, config slots, file loading, migration, and atomic saves. |
| [tuning.md](mod/tuning.md) | Shipped TOML data files (`data/`), strict loading, lock-free hot reload, in-game saving, and rustdoc comment checks. |
| [hud.md](mod/hud.md) | Floating stereo HUD panel, 3D world markers, HUD depth, in-headset egui debug panel, clean view, and UI laser pointer. |
| [pause-menu.md](mod/pause-menu.md) | Native Scaleform VR settings pages in the game's pause menu and the 3-step body calibration flow. |
| [debug-ui.md](mod/debug-ui.md) | Debug UI pages, status rows, input ownership, session checklist, environment controls, and layout persistence. |
| [weapon-selector.md](mod/weapon-selector.md) | Optional weapon wheel built on the game's selection cross. |
| [window-focus.md](mod/window-focus.md) | Keeping the game running when the desktop window loses foreground focus. |

### Stereo rendering (`mod/stereo/`)

| Document | Scope |
| --- | --- |
| [single-pass-stereo.md](mod/stereo/single-pass-stereo.md) | Rendering both eyes in one geometry walk: instance doubling, DXBC shader rewrites, payload integration, switches, and known gaps. |
| [single-pass-per-eye-inputs.md](mod/stereo/single-pass-per-eye-inputs.md) | Per-eye camera constants, lighting, screen position, motion vectors, and asymmetric or canted eye projections. |
| [single-pass-render-blocks.md](mod/stereo/single-pass-render-blocks.md) | Per-render-block intercepts, hardware-instanced and GPU-indirect single-submission draws, and per-eye re-issued blocks. |
| [single-pass-collapse-defects.md](mod/stereo/single-pass-collapse-defects.md) | Screen-space passes over the double-wide target (SSAO, SSR, froxel light grid, glare, decals) and their per-eye localisers. |
| [single-pass-validation.md](mod/stereo/single-pass-validation.md) | Comparing single-pass stereo against isolated eyes and multipass across staged scenes, headset rigs, and draw censuses. |
| [foveation.md](mod/stereo/foveation.md) | Static foveated rendering via radial stencil masking, depth-only terrain detail passes, and neighbourhood reconstruction. |
| [swapchain-ownership.md](mod/stereo/swapchain-ownership.md) | Mod-owned back buffer replacing the engine's swapchain-derived render setups. |
| [culling.md](mod/stereo/culling.md) | Widening the engine's camera, terrain, model, and spawn frustum culls to the binocular union. |
| [lighting-shadow-vr-interactions.md](mod/stereo/lighting-shadow-vr-interactions.md) | Double-draw state save/restore ledger, frame counters, sun-shadow cascade fit, and exposure metering across eyes. |

### Rendering and performance (`mod/rendering/`, `mod/performance/`)

| Document | Scope |
| --- | --- |
| [rendering/fsr.md](mod/rendering/fsr.md) | FSR 2 in the stereo pipeline, velocity decoding, stereo motion-vector correction, projection jitter, and harness quality study. |
| [rendering/taa.md](mod/rendering/taa.md) | Single-pass compute temporal anti-aliasing resolve with YCoCg variance clipping and Catmull-Rom history. |
| [rendering/presentation-layer.md](mod/rendering/presentation-layer.md) | Re-posing the upper body, arms, hands, and held objects at the headset refresh rate via a private skinning palette. |
| [rendering/render-time-anchoring.md](mod/rendering/render-time-anchoring.md) | Anchoring player-relative visuals to the latest tracking sample at render time while keeping grounded legs interpolated. |
| [rendering/shader-patching.md](mod/rendering/shader-patching.md) | In-memory DXBC shader patching at creation time and the sun-shadow PCF dither fix. |
| [rendering/near-stipple.md](mod/rendering/near-stipple.md) | Screen-door stipple of the player's body, worn gear, and weapons where they come too close to an eye: the guns it spares, its anti-aliasing, how the two eyes' patterns relate, and its relation to the near-field hide. |
| [rendering/waterline.md](mod/rendering/waterline.md) | The water's fog and glow by the waves at the eyes instead of the calm sea, and the surface seen from below in both eyes. |
| [rendering/ui-decoupling.md](mod/rendering/ui-decoupling.md) | Splitting individual HUD clips out of the Scaleform panel texture into the spatial atlas. |
| [rendering/extra-views.md](mod/rendering/extra-views.md) | Drawing the world again from a camera besides the eyes, for the scope's picture: the client registry, the second walk of the engine's passes, the models a view finds with its own camera, what it leaves out, and its limits. |
| [rendering/render-trace.md](mod/rendering/render-trace.md) | Per-draw render trace capture and inspection. |
| [performance/performance.md](mod/performance/performance.md) | Frame-time bottlenecks at headset resolution, submission vs. GPU starvation analysis, always-on frame breakdown, and in-game profiler. |

### Player body, IK, and locomotion (`mod/body/`)

| Document | Scope |
| --- | --- |
| [body-estimator.md](mod/body/body-estimator.md) | Learned full-body estimation (EgoPoser) from head and wrist tracking on the CPU and D3D11 compute shaders. |
| [rig.md](mod/body/rig.md) | Grounded body rig, geometric pelvis solver, lean/crouch/step classification, step commit, root arbitration, and two-layer yaw follow. |
| [ik-body.md](mod/body/ik-body.md) | Estimate-driven on-foot lower body, foot contact and swing solver, moving Havok supports, the stick gait's turned legs and sideways and backward steps, the footsteps heard where the feet land, wall-climb foot bracing, and ragdoll muscle targets. |
| [procedural-body.md](mod/body/procedural-body.md) | Procedural spine, neck, clavicle, and arm shaping through HumanIK and the 16-state animation handover table. |
| [procedural-states.md](mod/body/procedural-states.md) | Procedural torso behaviour in vehicle seats, stunt positions, wingsuit, parachute, water, and the body mirror overlay. |
| [unarmed-body.md](mod/body/unarmed-body.md) | Stripping canned upper-body weapon animations on foot so controllers alone place the arms and firearms. |
| [head-and-body.md](mod/body/head-and-body.md) | Head and body yaw relationship, head pose publication, and collapsing the head bone in colour passes while keeping its shadow. |
| [locomotion.md](mod/body/locomotion.md) | View-relative stick locomotion, the backward speed cap, steady on-foot view anchoring, and stair/ledge smoothing. |
| [act-arbiter.md](mod/body/act-arbiter.md) | Central arbiter that drops, replaces, or queues local-player animation acts to stop vanilla turns and holsters fighting the VR rig. |
| [physics-substrate.md](mod/body/physics-substrate.md) | Shared Havok physics layer for body reads/writes, proxy velocity drive, rig-jump classification (`RigWatch`), and throw release velocities, with a deliberate throw helped toward what the player looks at. |
| [attachments.md](mod/body/attachments.md) | Body socket interaction targets and pouch markers in the body mirror. |
| [swimming.md](mod/body/swimming.md) | Right-stick swim heading, head-pitch diving, and physical arm-stroke paddle propulsion. |
| [parachute.md](mod/body/parachute.md) | Suppressing head-look canopy steering, turning toward an active grapple line, and skipping the opening roll animation. |
| [human-hull-restoration.md](mod/body/human-hull-restoration.md) | Restoring the human character's native Havok shape settings. |
| [runtime-testing.md](mod/body/runtime-testing.md) | Live-game verification order across the body, reload, grenade, rack, and hull paths. |

### Motion controllers, hands, weapons, and vehicles (`mod/input/`, `mod/grapple/`)

#### Input core, roomscale, and physical hands

| Document | Scope |
| --- | --- |
| [input/input.md](mod/input/input.md) | Engine look, move, and mouse input interception under the mod. |
| [input/controllers.md](mod/input/controllers.md) | Motion-controller design principles, OpenXR action layer, control schemes, and active mode detection. |
| [input/bindings.md](mod/input/bindings.md) | Default controller layout, binding table injection, menu routing, button chords, and the dynamic wrist controls summary. |
| [input/roomscale.md](mod/input/roomscale.md) | Body dimensions, Drillis-Contini segment scaling, posture detection, physical crouching, wall fades, and vehicle seat transitions. |
| [input/haptics.md](mod/input/haptics.md) | Seven-primitive tactile vocabulary, per-hand priority mixer, and bridging engine rumble to the controllers. |
| [input/slow-motion.md](mod/input/slow-motion.md) | Dual-clock time scaling keeping player arm motion, swings, and throws in real time while the world runs in slow motion. |
| [input/grip.md](mod/input/grip.md) | Unified hold-to-grip target selection, category-coloured markers, grab hints, and contact-fitted finger poses. |
| [input/physical-hands.md](mod/input/physical-hands.md) | Velocity-driven Havok hand bodies, ray palm probes, vaulting/pushing off surfaces, momentum-calibrated melee blows, and two-handed object holding. |
| [input/impacts.md](mod/input/impacts.md) | Material-matched melee impact sounds and using held physics props as improvised weapons. |
| [input/character-grabs.md](mod/input/character-grabs.md) | Grabbing, knocking down, dragging, and throwing NPCs, and pulling drivers and passengers out through open doors, broken windows, and open cabins. |
| [input/breaking-glass.md](mod/input/breaking-glass.md) | Intact window glass stopping the hands, and shattering vehicle and building window panes with deliberate strikes of the hands or held weapons, hiding broken pane instances. |
| [input/hand-climbing.md](mod/input/hand-climbing.md) | Freehand climbing, vaulting, and mantling on static geometry and in the local frame of moving vehicles and helicopters. |
| [input/stunt-positions.md](mod/input/stunt-positions.md) | Suppressing magnetic stunt-area snapping during physical climbs and handing over to the stunt stance after a roof mantle. |
| [input/hand-views.md](mod/input/hand-views.md) | Overlay diagnostics for grab targets and hand colliders. |

#### Independent weapons, reloading, and explosives

| Document | Scope |
| --- | --- |
| [input/two-handed-inventory.md](mod/input/two-handed-inventory.md) | Independent two-handed loadout table replacing the engine's single-weapon inventory, extended body carry, despawn pinning, and save sidecar. |
| [input/weapon-sockets.md](mod/input/weapon-sockets.md) | Drawing, docking, and swapping weapons at the four hip and shoulder sockets with blind-reach attraction. |
| [input/physical-weapons.md](mod/input/physical-weapons.md) | Per-hand firing, hand-to-hand transfers, disarming NPCs, taking weapons from racks and lockers, split dual-wield pistols, and wall collision. |
| [input/physical-guns.md](mod/input/physical-guns.md) | Held firearms as Havok rigid bodies joined to the hands, arbitrary two-handed foregrip/stock bracing, pistol-whip strikes, and self-hit rules. |
| [input/weapon-handling.md](mod/input/weapon-handling.md) | Weapon weight and sag springs, per-hand damped recoil, and pouch placement. |
| [input/hands-and-aiming.md](mod/input/hands-and-aiming.md) | Controller-driven hand placement, arm-reach remapping, per-weapon sight-line tables, in-game sight tuning, and magnified sniper scopes. |
| [input/reload.md](mod/input/reload.md) | Physical reloading: magazine ejection and pull, belt-pouch loading, mag knockouts, one-handed belt reloads, revolver cylinder flicks, and chamber tracking. |
| [input/grenades.md](mod/input/grenades.md) | Physical grenades (pin pull by hand, trigger, or teeth; mid-air catches), surface-placed C4 charges, handheld detonator, and body pouch models. |

#### Grapple, flight, and vehicles

| Document | Scope |
| --- | --- |
| [grapple/grapple.md](mod/grapple/grapple.md) | Forearm-aimed grapple, yank-to-zip, rope-lock swinging and pumping, upright ceiling/helicopter hangs, free-hand line handling, seat grapple, and comfort filters. |
| [grapple/snatch.md](mod/grapple/snatch.md) | Grapple-snatching weapons, grenades, props, and car doors into the hand, and swinging heavy objects and ragdolls on the line. |
| [input/flight.md](mod/input/flight.md) | Arm-steered wingsuit flight, thrown barrel rolls, palm-flare air braking, gesture deploy, physical parachute riser straps, and hip ripcord. |
| [input/vehicle-doors.md](mod/input/vehicle-doors.md) | Unlatching, swinging, slamming, and tearing off vehicle doors, hoods, and trunks by hand, and walking in through an open door. |
| [input/steering-wheel.md](mod/input/steering-wheel.md) | Physical hand-over-hand steering wheels and handlebars, rendered wheel rotation detours, and seat view fitting. |
| [input/cockpit-controls.md](mod/input/cockpit-controls.md) | Physical plane stick/yoke and throttle, helicopter cyclic and collective, horn and nitrous switches, in-game cockpit grip capture, and the camera screen in a cabin without windows. |
| [input/vehicle-weapons.md](mod/input/vehicle-weapons.md) | Dominant-hand driver weapon aim, independent passenger shooting, and two-handed mounted gun handling, recoil, and tear-off. |

### Recording, testing, and capture tooling (`mod/`, `mod/testing/`)

| Document | Scope |
| --- | --- |
| [sessions.md](mod/sessions.md) | Session output directory layout and where logs, recordings, and captures are written. |
| [capture.md](mod/capture.md) | Session video and audio recording, in-process encoding, GPU eye-view capture, and pose sidecars. |
| [trailer-tooling.md](mod/trailer-tooling.md) | Directing tools for staging footage: slow-motion control, render-active pause, teleport bookmarks, entity spawner, and take markers. |
| [testing/recorder.md](mod/testing/recorder.md) | `.jc3trk` tracking and event recorder, lookback ring buffer, and offline `tracking-synth` replay and evaluation commands. |
| [testing/rerun.md](mod/testing/rerun.md) | Exporting a `.jc3trk` take to Rerun (`.rrd`) alongside keyframe-aligned video, 3D skeletons, and automated camera-flash scanning. |
| [testing/fast-comparison.md](mod/testing/fast-comparison.md) | Sub-minute GPU visual-diffing harness comparing single-pass stereo against isolated-eye ground truth on frozen scenes. |
| [testing/benchmark.md](mod/testing/benchmark.md) | Automated frame-time, CPU thread, and GPU pass benchmark harness across render modes. |
| [testing/car-shadow.md](mod/testing/car-shadow.md) | Harness scenes and metric for parked cars' sun shadows against where the sun puts them, the reconstruction error that detached them, and the fix's measurements. |
| [testing/scripted-hands.md](mod/testing/scripted-hands.md) | Rehearsing draws, reloads, bursts, and vehicle grips in the capture harness with scripted controllers, and the report of what came of them. |

---

## Reverse-engineered engine reference (`engine/`)

### Core, UI, and environment (`engine/`, `engine/performance/`, `engine/physics/`)

| Document | Scope |
| --- | --- |
| [resource-cache.md](engine/resource-cache.md) | The game's store of loaded resources: its fixed handle table, how full a load makes it, and the crash when it runs out. |
| [scaleform.md](engine/scaleform.md) | Scaleform runtime, loader and VFS, standalone `.gfx` movies, font mapping, and building movies the loader accepts. |
| [pause-menu.md](engine/pause-menu.md) | Pause and options menu Scaleform screens, `pause.gfx` structure, commands, and input routing. |
| [button-hints-and-localisation.md](engine/button-hints-and-localisation.md) | Localisation string store, button-mapping prompts, and HUD button hints. |
| [window-focus.md](engine/window-focus.md) | How the engine detects and handles losing desktop foreground focus. |
| [environment.md](engine/environment.md) | Time-of-day and weather simulation state and how to pin them. |
| [performance/profiling.md](engine/performance/profiling.md) | Engine CPU and GPU timing queries and the per-pass structure of a rendered frame. |
| [physics/havok-bodies.md](engine/physics/havok-bodies.md) | Havok physics step, pre-simulation callbacks, promoting static bodies to dynamic, collision filters, constraints, contact events, and object masses. |

### Rendering pipeline (`engine/rendering/`)

| Document | Scope |
| --- | --- |
| [rendering/rendering.md](engine/rendering/rendering.md) | Frame pipeline (`rendering §N`), camera and reverse-Z projection, passes and G-buffers, per-frame vs. per-dispatch state, draw lists, and present. |
| [rendering/lighting-shadow-pipeline.md](engine/rendering/lighting-shadow-pipeline.md) | Sun-shadow cascades, global lighting state, and frame-parity or counter-indexed constants. |
| [rendering/shaders.md](engine/rendering/shaders.md) | Extracting and disassembling `.shader_bundle` archives, and how the engine creates and reloads shaders. |
| [rendering/render-setups-reinit.md](engine/rendering/render-setups-reinit.md) | Runtime resolution resize path and render-setup allocation. |
| [rendering/model-culling.md](engine/rendering/model-culling.md) | Instance culling and per-render-block frustum culling. |
| [rendering/terrain.md](engine/rendering/terrain.md) | Terrain render blocks, patch culling, hull shader discards, and the detail skin buffer budget. |
| [rendering/water.md](engine/rendering/water.md) | How the game decides that a view is under water, and the fog, the glow, and the surface it then draws. |
| [rendering/window-glass.md](engine/rendering/window-glass.md) | Window glass damage state and how panes are drawn and hidden. |
| [rendering/ui-rendering.md](engine/rendering/ui-rendering.md) | Scaleform UI update, render-target capture, composition, and the HUD movie layout. |

### Character, animation, and IK (`engine/character/`)

| Document | Scope |
| --- | --- |
| [character/skeleton.md](engine/character/skeleton.md) | Pose producer, skeleton hierarchy, Joint API, and where bone transforms can be overridden. |
| [character/humanik.md](engine/character/humanik.md) | HumanIK solver, pose-finalization pass order, effectors, and external target injection. |
| [character/animation-layers.md](engine/character/animation-layers.md) | Animation layers, pose job stacking, and state tasks during pose finalization. |
| [character/animation-graph.md](engine/character/animation-graph.md) | Decoded animation state-machine format, modifier-chosen on-foot idle stances, the move states' playback rate, and how Rico's graphs handle weapons. |
| [character/weapon-attachment-and-arm-ik.md](engine/character/weapon-attachment-and-arm-ik.md) | Weapon-to-hand attachment, dual-wield attach bones, muzzle effects, secondary hand pass, and per-arm aim IK. |
| [character/root-motion-and-proxy.md](engine/character/root-motion-and-proxy.md) | Root motion extraction, character collision proxy and ground support, scene queries, teleports, and seat poses. |
| [character/state-signals.md](engine/character/state-signals.md) | Per-tick character state signals, UI and pause signals, and hit reactions. |
| [character/ragdoll.md](engine/character/ragdoll.md) | Ragdoll activation, recovery, motor targets, and protected characters. |

### Gameplay systems (`engine/gameplay/`)

| Document | Scope |
| --- | --- |
| [gameplay/input.md](engine/gameplay/input.md) | Action effectors, action ID enumeration, button mapping, and mouse/UI input pipelines. |
| [gameplay/aim-state.md](engine/gameplay/aim-state.md) | Player aim state, its writers and consumers, and stance switches. |
| [gameplay/aim-pipeline.md](engine/gameplay/aim-pipeline.md) | Aim target cache, shot ray construction, dual-wield aim, and auto-aim. |
| [gameplay/weapon-firing.md](engine/gameplay/weapon-firing.md) | Weapon user interface, shot execution, shooting permissions, and camera recoil hints. |
| [gameplay/weapon-data.md](engine/gameplay/weapon-data.md) | Weapon entity property files, fire points, and animated model parts. |
| [gameplay/weapon-equip-and-drop.md](engine/gameplay/weapon-equip-and-drop.md) | Weapon object pickup, inventory add/equip/unequip, deferred operations, and dropping. |
| [gameplay/weapon-ownership-and-despawn.md](engine/gameplay/weapon-ownership-and-despawn.md) | Weapon lifetime rules, slot moves, scripted gives and removals, respawn tables, save data, and the three weapon caches. |
| [gameplay/weapon-selection.md](engine/gameplay/weapon-selection.md) | Inventory slot selection and cycling, automatic weapon switching, and the HUD selection cross. |
| [gameplay/weapon-ammo-and-reload.md](engine/gameplay/weapon-ammo-and-reload.md) | Magazines, ammo reserves, the reload funnel, and per-weapon reload actions. |
| [gameplay/planted-explosives.md](engine/gameplay/planted-explosives.md) | Planted C4 charges and detonation mechanics. |
| [gameplay/melee-and-damage.md](engine/gameplay/melee-and-damage.md) | Damage messages, player melee attacks, and character hit reactions. |
| [gameplay/item-pickup.md](engine/gameplay/item-pickup.md) | World pickups, loose rigid bodies in the Havok world, and physics constraints. |
| [gameplay/grapple-pipeline.md](engine/gameplay/grapple-pipeline.md) | Grapple targeting, hook flight and attachment, zipping, tethering, and retraction. |
| [gameplay/wingsuit.md](engine/gameplay/wingsuit.md) | Opening the wingsuit and parachute in air, and wingsuit stall, evade, landing, air brake, and crash states; the shared air physics' drag and cap, and the plain fall's steering and upward deceleration. |
| [gameplay/parachute-locomotion.md](engine/gameplay/parachute-locomotion.md) | Parachute steering physics and how camera orientation feeds canopy turn rate. |
| [gameplay/swim-locomotion.md](engine/gameplay/swim-locomotion.md) | Swimming state tasks, turn dispatch, and surface vs. underwater heading paths. |
| [gameplay/vehicle-doors.md](engine/gameplay/vehicle-doors.md) | Vehicle door controllers, hinges, latches, and door-entry animations. |
| [gameplay/vehicle-parts.md](engine/gameplay/vehicle-parts.md) | Vehicle part hierarchies, deformation points, and how parts are drawn and rotated. |
| [gameplay/stunt-positions.md](engine/gameplay/stunt-positions.md) | Vehicle stunt areas, helicopter hangs, and how characters are attached to moving vehicles. |

---

## Issue investigations (`issues/`)

| Document | Status | Scope |
| --- | --- | --- |
| [08-14-hud-overlays-and-depth.md](issues/08-14-hud-overlays-and-depth.md) | Resolved | HUD overlays and stereo depth (#8, #14): post-mortem of the spatial depth split. |
| [15-enclosed-vehicles.md](issues/15-enclosed-vehicles.md) | Open | Camera and cockpit behaviour inside enclosed vehicles (#15). |
| [20-animation-judder.md](issues/20-animation-judder.md) | Open | Animation judder from the 30 Hz simulation tick (#20). |
| [periodic-sim-tick-hitches.md](issues/periodic-sim-tick-hitches.md) | Resolved | Periodic simulation-tick hitches traced to the Steam client's Steam Frame link. |
