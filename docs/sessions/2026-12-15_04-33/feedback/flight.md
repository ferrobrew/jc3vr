# Flight: 15 December 04:33 feedback analysis

Written from the take (`sessions/2026-12-15_04-33-48_081/recordings/2026-12-15_04-33-49_231/`) and the code at 2124a6e29, against which every file and line reference is given. Times are the take's `t`, the Rerun `recording` timeline, with t = 0 at the tracking start (UTC 03:33:57.113); the video time is t + 6.149 s. Velocities are the controller state's `character.velocity_mps` (the game's measured world velocity, `Character::m_MeasuredWorldVelocity`). `L`, `d`, `st`, and `T` are the lock record's held length, hook-to-rider distance, stretch, and tension. "The root" is Rico's character position from the pose samples, and "the drawn body" is the final pose those samples record. The tables, scripts, and frames behind this report were scratch work under `/tmp/jc3vr-analysis/flight/` and are not kept.

## Summary

| Item | Verdict |
|---|---|
| Swing breakage (173–179, 187.74, 344–346, 516.1, 517.6, 520.42, 522.48, 838–840.7) | Confirmed, with one cause: the firm ragdoll, which is new since the 14 November session and ran in a headset for the first time. From about 0.2 s into every lock, the drawn body stays where the lock took hold while the root moves on, and the camera stays with the drawn head. The camera ended 27 to 72 m from the root, the mesh stretched between them, and both snapped back 0.4 to 1 s after the release. The root's own swing is sound: it coasts, the line goes taut, and the pendulum is clean, with no tangential jumps (the November engagement fix holds) |
| 351.8–353.1 release "teleport" | Confirmed. The same cause: the root had swung 64–68 m from the camera, 13 m under the hook, and the view caught up with it over 352.05–352.69. "Instead of being flung" is a second fault: every one of the five lock releases in the take sets the velocity to exactly zero, so the November release fix (68d0e245, edef4acc) restored nothing. It is worse than in November, where the speed was scaled to about a tenth |
| Parachute 432.3–447.9 and 654–658 | Confirmed, with the same cause: under the canopy the mode forces the game's own canopy ragdoll to full weight. The camera stayed near the canopy's opening point, up to 78 m from the root at 446.13, and caught up after the landing. The early closes at 437.85, 548.83, and 657.37 were the reviewer's own A presses |
| 535–547.6 overhead hang | Confirmed, as two regressions and the firm ragdoll. The reel pitched Rico 90° from 534.09, before any lock existed. The hang that took hold at 535.37 froze for 10.8 s, 0.7 m under the hook, with the line slack, as in November's 950 and 2539: 5d0305f7e forgets the reel's motion on the very arrival that becomes the hang, which defeats fb1d4b46. The drawn body drifted off the frozen root. Right A at 546.21 released the hang and opened the canopy |
| 166.7 grapple to wingsuit failed | Confirmed. The deploy came while the reel was still rising at +11 m/s, 7 m up. The reel ended into a jump, and the jump refused the suit because Rico was not descending. Neither retry passed that check, and Rico landed at 167.68 |
| 318.8 grapple to wingsuit too slow | Confirmed: 0.81 s, with the speed falling from 49.5 to 12.9 m/s. The cause is not a late gesture, which fired 0.18 s after the yank. The game refused the suit while Rico rose (+23.7 m/s), and the 0.5 s retry landed only after the apex. The two quick deploys of the take came from descending reels, which opened in the same tick and kept their whole speed |
| 302.47 hands | In the wingsuit. By design, the suit's arms are carried from the shoulder rather than placed at the hands. Rico flies prone, so his shoulders sit about 0.3 m behind his head, and hands held 0.55–0.58 m ahead of the eyes were drawn 0.24–0.30 m ahead of his head. This is not a coordinate-frame bug |
| 302.47 air brake | Working as designed but not discoverable. The brake is both arms spread wide with both palms rolled at least 60° toward the wind; hands held out in front are not it. The recognizer stayed `armed` from 284.81 until the crash at 308.34 |

## The firm ragdoll: the swings, the release teleport, and the canopy

### What happened

Every lock and every canopy follows the same sequence.

1. `firm ragdoll: in` is logged.
2. Within 0.1–0.2 s, the drawn body leaves the root, moving against the root's velocity.
3. By about 0.25 s, all 23 recorded bones lie beyond the pose encoding's 3.27 m range (`crates/tracking-format/src/quant.rs:93`), so the recording shows no body at all after that.
4. The rendered camera stays with the drawn head while the root moves on.
5. On `firm ragdoll: out`, the camera crosses the whole gap in 0.4 to 1 s.

| Spell | In | Largest camera-to-root gap | Out | Camera back within 2.6 m |
|---|---|---|---|---|
| Lock, 70 m line | 173.23 | 72.2 m at 176.85 | 176.83 (released) | 177.39 |
| Lock, 33.5 m line | 186.83 | 26.8 m at 188.54 | 188.57 (released) | 189.01 |
| Lock, 69.6 m line | 343.71 | 68.1 m at 351.57 | 351.74 (released) | 352.69 |
| Lock, 50.1 m line | 515.77 | 59.5 m at 524.22 | 526.93 (released) | 527.77 |
| Hang, 1.5 m line | 535.37 | 22.8 m at 546.21, with the root frozen throughout | 546.23 (released) | 546.63 |
| Lock, 45.1 m line | 837.85 | 43.3 m at 840.20 | 840.22 (released) | 840.81 |
| Canopy | 435.95 | 31.5 m at 437.62 | 437.85 | 439.30 |
| Canopy | 440.78 | 78.1 m at 446.13 | 446.25 (landed) | 447.18 |
| Canopy, at 4–5 m/s | 547.33 | 6.7 m at 548.75 | 548.83 | 549.06 |
| Canopy | 654.10 | 52.2 m at 657.18 | 657.37 | 657.79 |

The lock at 173.23 in detail:

- **The ragdoll's bodies are left behind.** The recorder's near-body list shows the ragdoll's bodies (ids 1656, 1657, 1660, 3516, 3517, and 3527) only while the mode is in. At 173.33 they move at 19–22 m/s while the proxy moves at 30.8 m/s. By 173.39 they are down to 3.6–6.8 m/s, while the proxy still does 30 m/s.
- **The drawn body follows them, against the velocity.** The drawn hips sit 0.68 m from the root at 173.23 and 2.76 m at 173.39. The offset points against the velocity (its cosine with the velocity is −0.95).
- **The camera rides the drawn head.** At 173.43 the camera is 0.19 m from the drawn head and 2.6 m from the root.
- **The gap grows at about the root's own speed.** It reaches 72 m by 176.85.
- **The bodies stop dead.** At 187.79 the ragdoll's bodies of the second lock rest 26 m from the root at 0.1 m/s.
- **Speed makes no difference.** Under the slow canopy at 547.5–548.8 the gap grew by 5.0 m in 1.2 s, about the distance the root covered.
- **It drifts even when the root does not move.** In the frozen hang (535.41–546.22) the root never moved, yet the camera drifted 22.8 m from it, sinking 17 m.

So the drawn body goes wherever its own physics takes it, whatever the root does. It is not a fixed lag behind the root.

The video agrees:

- 174.5: the camera is low under the bridge, with the shirt and trousers stretched across the left eye.
- 443.0: the view is at ground level in a meadow, with a sleeve stretched toward the distance as a black spike, while the canopy flies 40 m off.
- 520.42: black spikes run toward the root, and the "Right hip" holster label floats far off.
- 540.0: the camera is inside stretched denim.

The grip circles moving "where the body should be" come from the body frame's plausibility guard. The session log has `body frame: the skeleton is not a plausible body; the volumes ride the last plausible skeleton` throughout these spells (for example at 173.75, 344.21, 436.13, 441.09, 520.26, and 654.28), and the last plausible skeleton rides the root.

Each of the reviewer's descriptions maps onto this:

- **173–179.** "Velocity not preserved" is the camera stopping with the ragdoll; the root kept its speed. The violent swing is the camera crossing 72 m in 0.56 s after the release.
- **187.74.** "The body swings upward and the camera clips into it": the camera sat up to 22 m below the root, with the mesh stretched up to it. The root itself was upright, as the next section shows.
- **344 and 346.** "The velocity is arrested, and the body swings upward" is the camera stopping while the root coasted on at 30 m/s and rose 10 m above it. The horizontal swing at 346 is the root's pendulum engaging at 346.65 and sweeping the stretched mesh.
- **516.1, 517.6, 520.42, and 522.48.** The same, with the line going taut at 517.65 and the pendulum's lowest point at 522.15.
- **838–840.7.** The same: taut at 839.31, then the catch-up after the release at 840.22.
- **351.8–353.1.** The root had been hanging 13 m under the hook for 5 s, 64–68 m from the camera ("where the grapple target was"). The view caught up over 352.05–352.69, the reviewer's "one second".
- **The parachute.** The camera stayed near the opening point; its height relative to the root stayed within about 5 m while the canopy flew.

### What the root did

The lock's own physics is sound in every case. At the take, the velocity points straight at the hook (95–100 percent of it along the line), because a reel carries Rico along the line. He coasts under gravity while the held length follows him in, and the line goes taut where his speed along it reverses. After that it is a pendulum, with no jump in speed or direction. The November engagement fix (deab96757, bc32891fa) holds.

| Lock | Speed at the lock, along / across the line | Hook elevation | Taut at | Then |
|---|---|---|---|---|
| 173.23 | 31.8 / 0.4 m/s | 48° | 175.52 (21 m/s across) | a swing on 24.5 m, up to 3.3 kN |
| 186.83 | 36.8 / 0.3 m/s | 80° | 188.27 | the coast was braked at the shortest length, 3.3 m (bc32891fa); there was no speed across the line to swing with |
| 343.71 | 31.2 / 1.1 m/s | 16° | 346.65 | a pendulum on 13 m at up to 7 m/s |
| 515.77 | 33.1 / 2.2 m/s | 47° | 517.65 | a pendulum on 15.2 m with a 7.8 s period, swinging to within a few degrees of level on both sides at up to 17.6 m/s and about 3 g, undamped until the release |
| 837.85 | 33.6 / 0.1 m/s | 41° | 839.31 | a swing on 14.1 m at 17 m/s, up to 3.6 kN |

The upright fix (fb1d4b464) also works on a held swing. At 186.84 Rico was pitched 73° toward the near-overhead hook, and he was brought to 2° within a second. With the camera back on the body, 187.74 would have shown an upright Rico.

### Root cause

**The mode.** The firm ragdoll (a857485a6, 576395f87, and 24eb63f5e, built on 15 November after the last session) runs here for the first time in a headset. Its switch went with the procedural body's in 7ec1a9b0a ("The firm ragdoll always runs on the line and the canopy"), so nothing could turn it off. On the line it requests the grapple hang's preset (`GRAPPLE_HANG` in [`RagdollParamIdSymbolTable`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/animation::symbol_table::RagdollParamIdSymbolTable)) through [`m_CurrentRagdollParamsID`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##field-m_CurrentRagdollParamsID) (`crates/jc3vr-body/src/controllers/body/firm_ragdoll/mod.rs:193–206`). Under the canopy it takes over the game's own `PARACHUTING` preset (`:207–221`). Either way, it writes [`RagdollInstance::m_BlendWeight`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/animation::ragdoll::RagdollInstance##field-m_BlendWeight) up to 1 over `blend_in_s` (0.15 s, `data/body/procedural.toml:243`), just before [`Character::PostPhysicsUpdateRagdoll`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-PostPhysicsUpdateRagdoll) writes the simulated pose over the animated one (`firm_ragdoll/mod.rs:281–300`). At full weight, the drawn body is the ragdoll.

**The first loop, through the muscle target.** The detour on [`RagdollInstance::PrePhysicsUpdate`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/animation::ragdoll::RagdollInstance##func-PrePhysicsUpdate) hands the ragdoll a target built from [`PoseProducer::m_PoseT0`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/animation::pose_producer::PoseProducer##field-m_PoseT0), the last tick's final pose (`firm_ragdoll/stand_in.rs:86–109`). That target keeps every bone above the hips where the last tick drew it (`firm_ragdoll/target.rs:8`, `:98–99`). The pre-physics update places the target on the character's current world matrix, but at full weight the last drawn pose is the blended simulation. So any distance between the ragdoll and the root in one tick becomes the next tick's target, and nothing pulls the ragdoll back to the root. The proxy moves by its velocity times the step, and the bodies are told to stay where they were drawn. The loop has no restoring term: the gap grows at the root's own speed, and in the frozen hang it grew from the ragdoll's own drift. `docs/mod/body/ik-body.md` ("The firm ragdoll's muscle target") rules out the lower body for exactly this reason ("a target taken from them would chase itself"). It assumes the upper body is safe because HumanIK owns it, but HumanIK starts from the blended hips.

**The second loop, through the camera.** The lock and the canopy are not among the cases that hold the view over the root (`Case::view_holds_root`, `crates/jc3vr-body/src/controllers/body/procedural/authority.rs:187–201`). In those cases the camera hangs from the animated head (`crates/jc3vr-view/src/headpose/anchors/mod.rs:58–68`). That head is read at the finalize pass's entry, after the post-physics blend (`crates/jc3vr-body/src/hooks/character/body_ik/mod.rs:332–356`), so it is the ragdoll's head. The HumanIK head and hand targets are composed from that camera, so they follow the ragdoll too.

**The catch-up.** On the way out, the weight ramps down over `blend_out_s` (0.2 s, `data/body/procedural.toml:246`). The view's head follower then crosses the gap, which took 0.4 to 1 s here.

**Not established:**

- Why the `GRAPPLE_HANG` bodies, keyframed per the pyxis def, slow to 4–7 m/s within 0.1 s rather than tracking any target that moves with the proxy.
- Which skinned bones stayed with the root to make the long spikes. All 23 recorded bones were out of range.

The first needs reverse-engineering:

- which world matrix the pre-physics update takes as the root (before or after the proxy's step);
- whether the keyframe controller moves a keyframed body by a capped velocity or sets its transform;
- in which space the post-physics blend writes the pose.

### Fix

1. **Now:** restore a switch for the firm ragdoll (`controllers.body.firm_ragdoll`, in the debug UI's Body fit) and ship it off. With the switch off, the lock falls back to the gate's `leg_swing` (`procedural/mod.rs:415`) and the canopy to the game's own weight. In this take, that alone would have removed every stretch, camera drift, and teleport in this section.
2. **Before turning it on again:**
   1. Compose the muscle target from this tick's animated pose ([`m_PoseT1`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/animation::pose_producer::PoseProducer##field-m_PoseT1)), plus the mod's own corrections measured against that pose. Never take it from `m_PoseT0` once the weight is above zero.
   2. Add a divergence guard in the post-physics detour: compare the ragdoll's pelvis body with the animated pelvis in the world. Past a bound (data, about 0.3 m), drop the weight to zero at once and request the preset again, so the ragdoll is rebuilt at the pose.
   3. Never hang the camera from a blended pose. For `GrappleLock` and `Parachute`, read the head anchor before the blend, or hold the view over the root, so the physics can move the body but not the eyes. This also protects against any later pose system.
   4. Under the canopy, leave the game's own weight alone (its canopy update raises it slowly, `docs/engine/character/ragdoll.md`), or cap the mod's weight at it.

Alternatives rejected:

- A shorter ramp or a lower weight: the loop runs at any weight above zero and would only drift more slowly.
- Teleporting the ragdoll to the pose every tick: that removes the physics the mode exists for.

## 351.8: letting go stops Rico dead

### What happened

All five releases in the take go the same way. The velocity is exactly (0, 0, 0) at the first tick after the reel's cancel, with nothing left over. Rico then passes through one to three ticks with the mode on foot and no traversal, and falls from rest under gravity alone.

| Release | Velocity before | One tick after the cancel | Height above the ground |
|---|---|---|---|
| 176.83 | (−0.4, 12.4, −6.9), 14.2 m/s | (0, 0, 0) at 176.866 | 34 m |
| 188.57 | (0.7, 0.6, −1.9), 2.1 m/s | (0, 0, 0) at 188.615 | 48 m |
| 351.74 | (2.5, 0.8, −2.2), 3.4 m/s | (0, 0, 0) at 351.784 | 0 m; he stood at once |
| 526.93 | (14.2, 2.8, 9.8), 17.5 m/s | (0, 0, 0) at 526.968 | 29 m |
| 840.22 | (−4.9, 10.9, −7.2), 13.9 m/s | (0, 0, 0) at 840.238 | 34 m |

`air: carrying a reel's speed into the air physics' cap` is logged with the right speed (for example 14.19 m/s at 176.83), so the lock did capture the swing's velocity. For comparison:

- The game's own reel endings in the air, with no lock (451.19 and 513.03), scale the speed by about 0.46 in one tick.
- In November the lock's release scaled it by about 0.1.

### Root cause

`end` captures the swing's last velocity, writes it, and retracts the wire with [`GrapplingHook::RetractActiveWire`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::GrapplingHook##func-RetractActiveWire) (`crates/jc3vr-grapple/src/grapple/physical/lock/mod.rs:817–835`). The handback in `lock_tick` (`:298–334`) then rewrites the velocity, carried on under gravity, on every tick for 0.35 s (`handback_for_s`, `data/grapple/grapple.toml:124`). It stops early on any of these:

- the release counting as settled;
- the wingsuit or the canopy;
- a reel;
- support.

Nothing it wrote shows: the fall that follows starts from rest. So either it stopped before the fall began, or its writes were overwritten.

- **Stopped early.** The likeliest stop is `engine::supported` (`lock/engine.rs:278–282`). It reads [`PfxCharacterInstance::m_GroundInformation`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::PfxCharacterInstance##field-m_GroundInformation), which only the proxy's own update writes. Whether that update runs while the reel drives the proxy is unverified. If it does not, the read still holds the support from the reel's launch, and every one of these locks began with a reel launched from the ground. In four of the five releases Rico was 29–48 m up, so a genuine support reading was impossible.
- **Overwritten.** The handback writes before the world update. The movement task that runs in it writes the velocity afresh (`crates/jc3vr-body/src/controllers/physics/wanted.rs:13–16`), and in the cancel's on-foot ticks that task has no stick input to carry.

The recording holds neither the proxy's support state nor the handback's writes, so these two cannot be told apart. Why the result is now exactly zero rather than a tenth is not established either. The firm ragdoll's preset was live, blending out, through every release, and whether it changes what the cancel's state does is unverified.

This is the first headset run of 68d0e2456 and edef4acc1, and the fix did not work in it.

### Fix

1. Log the handback: each write, and the reason it ends (see "Logging gaps").
2. Apply the handback after the movement task rather than before the world update:
   1. Add a post-call on [`NAirMovement_UpdateAirPhysics`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/input::parachute##func-NAirMovement_UpdateAirPhysics) for the fall. The mod already detours it (`crates/jc3vr-body/src/hooks/input/air.rs:56`).
   2. Cover the cancel's on-foot ticks in the locomotion composition, where `Contributor::Locomotion` writes.
   3. Count support as a takeover only when the mod's own ground probe also reads the ground within a few centimetres.
3. November's preferred fix still stands: leave the reel by a path that keeps the velocity, instead of the cancel. The canopy's opening out of a reel keeps all of it, and so does the wingsuit's when the reel descends (273.9 and 326.7 below). Finding that path needs the reel states' exits reverse-engineered in `rico_base`.

## 535–547.6: the overhead hang

### What happened

- **534.03–535.37, the reel.** The line attached to the underside of a bridge 38 m above. Within 0.1 s of the pre-reel's start at 534.09, Rico was pitched 90° from upright, and he stayed so while the reel carried him straight up at 38–40 m/s. The frame at 535.28 shows his legs above the camera, toward the bridge. This is the game's reel, before any lock existed.
- **535.37–546.22, the hang.** The hang took hold (`hang=true`, 1.5 m, with the rider 0.7 m from the hook). From 535.41, the velocity is exactly zero for 10.8 s:
  - `d` stays at 0.7 m;
  - the line pays out to 3.5 m and is then pulled in to 2.6 m;
  - the stretch runs from −0.9 to −2.8 m (slack);
  - the tension is zero;
  - the pitch stays at 90°.

  This is November's "frozen at the ceiling" (950 and 2539) again.
- **The firm ragdoll on the frozen root.** It came in at 535.37; its first target already stood 2.45 m from the clip. The drawn hips drifted from 0.4 m to 3.9 m off the frozen root by 537.1, and the body was beyond range by 537.2. The camera went with it, 22.8 m from the root by 546.21. The frame at 540.0 is the camera inside stretched denim. This is the "prone-ish position, swinging around and glitching".
- **546.21, the release.** Right A sent jump, which released the hang (`released`), together with `OPEN_PARACHUTE`. The canopy opened at 546.73. At 547.33 the firm ragdoll came in for the canopy and the drawn body drifted again. A at 548.75 closed the canopy. So the link did not break: the jump let go, and the parachute did open.

### Root cause

**The pitch before the lock.** The reel's motion ([`NStateTask_ReelIn::UpdateMotion`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::NStateTask_ReelIn##func-UpdateMotion)) turns the character toward the line. The mod's level direction replaces that turn only while the lock holds (`lock/hooks.rs:84–91`). A hang is taken only at the arrival, so the whole climb is the game's.

**The freeze.** The hang is taken at the reel's arrival: the upside-down attach ([`GrapplingHook::StartReelUpsideDown`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::GrapplingHook##func-StartReelUpsideDown)) is held off, and the lock is asked to hang (`lock/hooks.rs:142–153`). The sequence:

1. That arrival goes through the [`FinishReel`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::NStateTask_ReelIn##func-FinishReel) detour while the lock does not yet hold.
2. The detour forgets the reel's last motion (`lock/hooks.rs:196`). 5d0305f7e added that line to forget the motion "when the game's own arrival runs".
3. Once the hang holds, every tick is an arrival: [`NStateTask_ReelIn::Update`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::NStateTask_ReelIn##func-Update) finds Rico facing along the line within [`m_ReelInArrivedDistance`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::GrappleTuning##field-m_ReelInArrivedDistance). `UpdateMotion` therefore never runs again, and the record stays empty.
4. The detour falls back to setting the wanted velocity (`lock/hooks.rs:191`). Without `UpdateMotion` flagging the proxy's velocity as game-controlled ([`CharacterInput::gameControledVelocity`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::CharacterInput##field-gameControledVelocity)), that write does not move the proxy, as November found.

The lock's physics still ran every tick: the recorded stretch tracks 0.7 m minus the length, which only `drive` writes. So the lock computed a hang that nothing applied. The upright direction also never applied, because it rides `UpdateMotion`. Rico stayed facing the hook, which in turn kept the arrival test true.

fb1d4b464 and 5d0305f7e were never exercised together in a headset. Together they freeze any hang whose rider stays inside the arrival test, as here. November's 844 hang escaped because Rico started 1.2 m out and not facing the line.

### Fix

1. **Keep the motion record across the arrival that the hang takes over.** Either:
   - forget it only after the original `FinishReel` returns, and only when that call did not hand over to the hang; or
   - key the record to the reel (the hook's active wire or far-end proxy) and drop it when that changes, which keeps 5d0305f7e's protection against a stale instance.
2. **Level the reel before the lock on steep lines:** apply `level_direction` (`lock/hooks.rs:128`) to the local player's reel whenever the line's elevation passes a tuning angle. This is the reviewer's "suppress the pre-hang movement".
3. **Optionally hold off the arrival test while the lock holds.** `NStateTask_ReelIn::Update` is now bound, which November said this needed.
4. The firm ragdoll, as above.

## 166.7 and 318.8: grappling into the wingsuit

### What happened

| Deploy | Reel's vertical speed | Height | What the game did | Speed |
|---|---|---|---|---|
| 166.892 | +11.1 m/s | 7.3 m | The reel ended into a jump, and no suit opened. The retries at 167.201 (+1.4 m/s, 5.3 m) and 167.695 (on the ground) were refused, and he landed at 167.68 | 53.5 → 30.6 m/s in 0.3 s |
| 318.999 | +23.7 m/s | 11.5 m | The reel ended into a fall. The retry at 319.306 (+9.8 m/s) was refused; the one at 319.800 (−1.4 m/s) was taken, and the suit was in at 319.878, 8 m up. He crashed at 320.72 | 49.5 → 12.9 m/s |
| 338.731 | +6.6 m/s | 1.2 m | The reel ended into a fall, and he landed at 339.05 | 48.9 → 31.9 m/s |
| 273.905 | −9.9 m/s | 0.9 m | The suit opened in the same tick | 42.5 → 42.4 m/s |
| 326.704 | −19.9 m/s | 2.8 m | The suit opened in the same tick | 44.3 → 44.4 m/s |

At 318.8 the gesture fired 0.18 s after the yank at 318.80, with the arms spread (`flight_dwell_s` 0.2, `data/wingsuit/wingsuit.toml:78`). The reviewer's suspicion that the trigger comes late is therefore not what happened. The 0.8 s went to the game's refusals.

### Root cause

The deploy injects `OPEN_WINGSUIT` during the reel. The reel ends on it, and the hook is inactive on the next tick. Descending, the suit opens straight from the reel and keeps the whole speed. Rising, Rico drops into a jump, and the jumps and `S_FALLING` take `ACT_TRIGGER_WINGSUIT` only under two conditions:

- `C_JUMP_OR_FALL_TO_IN_AIR_SPEED`: descending, below −0.1 m/s;
- `C_JUMP_OR_FALL_TO_IN_AIR_HEIGHT`: 4 m of fall distance.

A refused press is not held over (`docs/engine/gameplay/wingsuit.md:9–16`). The gesture retries every `deploy_retry_s` (0.5 s, `wingsuit.toml:90`; `crates/jc3vr-vehicles/src/vehicles/wingsuit/gestures/mod.rs:678–691`), so the suit opens at the first retry after the apex.

The speed loss comes from the fall's air physics. Its drag took 43.5 to 27.8 m/s in 0.24 s at 319.08–319.32, far beyond gravity. `air::carry_speed` raises the cap (`air.rs:37–49`, `:66–75`), but not the drag.

Whether the reel state's own wingsuit transition carries the same check is not established: the descending reels opened with no fall state in between.

### Fix

1. **Open at once from a rising reel**, as the reviewer proposes. This needs reverse-engineering:
   - the transitions out of the reel states on `ACT_TRIGGER_WINGSUIT`;
   - `CVerticalSpeedCondition`'s evaluator, and which velocity it reads.

   Then, while a deploy is pending, do one of these:
   - detour the evaluator so it passes for the local player;
   - write that velocity's vertical part just below −0.1 m/s for the evaluating tick, and restore the climb once the suit's state has been entered.

   The suit keeps the speed it opens with, as 273.9 and 326.7 show. The opening itself registered within about 0.08 s, so there is no long transition left to remove.
2. **A stopgap that needs no reverse-engineering:**
   - Retry on the first tick the check would pass (the measured vertical speed below −0.1 m/s, 4 m up), not every 0.5 s.
   - Carry the reel's speed past the fall's drag as well as its cap.

   This still waits for the apex, 0.75 s at 318.8.

Rejected: holding the deploy back and leaving the reel running until it descends. The reel goes on pulling toward the hook, which is not what the player asked for.

## 302.47: the wingsuit's hands and the air brake

Rico was in the wingsuit from 273.94 until the crash at 308.34. It was not the parachute.

### The hands

At 302.46 the physical grips sat 0.55–0.58 m ahead of the eyes. In the head's frame, the left was at (−0.11, +0.08, −0.58) and the right at (+0.22, +0.15, −0.55). Rico's drawn wrists sat 0.24–0.30 m ahead of his drawn head.

That is the suit's design, not a frame error. The arms are carried over, not placed at the hands (`crates/jc3vr-body/src/controllers/body/procedural/solver/wings.rs:1–13`). Each hand is measured from the player's estimated shoulder, scaled, and placed from Rico's shoulder along his flight heading. The player's shoulders sit under the eyes, but Rico flies prone with his shoulders about 0.3 m behind his head along the heading. A hand held ahead of the face is therefore drawn about 0.3 m nearer the eyes than it is.

**Fix.** Shift the anchor from the shoulder toward the head as the hand comes forward of the shoulder line. Add the difference between Rico's head-to-shoulder offset and the player's eyes-to-shoulder offset, along the heading, weighted by how far ahead of the shoulders the hand is. Spread wings and the bank are unchanged, and hands in view sit where they are felt.

Rejected: placing the hands at the tracked hands whenever they are in view, because the prone shoulders cannot reach them without folding the arms.

### The air brake

The brake is both arms spread, each wrist at least 0.23 spans out from its shoulder, with both palms rolled at least 60° toward the wind, held for 0.12 s (`docs/mod/input/flight.md:31`; `wingsuit.toml:41`, `:67`, `:84`). It latches until an arm comes in or both palms go flat, and it needs the gear mods `upgrade_wingsuit_air_brake` and `upgrade_wingsuit_cancel`. The left lower face button, with the arms down, brakes too.

At 302.47 the hands were 0.33 m apart in front of the face, so the brake could not engage. The recognizer logged `braking` once, at 284.41, and stayed `armed` from 284.81 until the crash. Holding the hands out in front is not a brake pose in the current design; whether it should become one is a question below.

## Questions for the reviewer

1. **When the swing starts.** With the camera back on the body, a lock on a reel coasts toward the hook until its speed along the line reverses (1.4 to 2.9 s here) and only then swings. Rushing straight at an overhead hook (186.8), it can only arrive. Is that the swing you want? The alternative is to turn the rush across the line at the lock, as the November take did, which you rejected for its jumps.
2. **Damping.** At 516–527 the pendulum swung to within a few degrees of level on both sides at 3 g, with no damping. Should a held swing damp toward a smaller arc?
3. **The firm ragdoll.** Ship it off until a recording shows it holding to the body, or drop it in favour of the procedural leg swing for the line and the game's own weight for the canopy?
4. **Opening the suit while climbing.** Opening at once from a steep climb hands the suit a climbing body, which loses its climb within a second or two. Is that the feel you want, or opening at the apex with the reel's speed kept?
5. **The brake pose.** Did you expect the brake to be both hands pushed forward with the palms out? If so, should that replace the spread-arms brake, or join it?

## Reviewer's answers

Given on 15 December, after the questions above.

- The firm ragdoll: restore its switch, and also fix it in place. The reviewer wants it working, not dropped.
- When the swing starts: at the lock. Fun over realism: the lock turns the incoming speed, which runs along the line toward the hook, into an arc under the hook in the direction of travel. The redirect is blended over about half a second with the speed kept, and the swing's plane comes from the heading and gravity rather than from the small speed across the line, so it does not lurch the way the November take did.
- Damping: damp a held swing somewhat toward a smaller arc, with the damping tunable in `data/grapple`.
- Opening the suit during a climb: the feedback already asks for it to open at once, with no transition.
- The air brake: keep it as arms spread with the palms rolled into the wind.

## Logging gaps

The session log alone shows when the locks begin and end, `firm ragdoll: in` and `out`, and the deploys. That is enough to line the items up, but not to explain them. The tracking recording settled the firm ragdoll only indirectly: through the camera's distance from the root, and through the ragdoll's bodies before they fell out of the near-body list. These would have closed the rest:

- **The drawn body's distance from the root.** A pose sample marks any bone beyond 3.27 m absent, so from 173.45 the recording holds no body at all. Record the hips and head in the world (or their offset from the root) when they are out of range. Also record the firm ragdoll's weight, its preset, and its pelvis body's offset from the root in the controller state each tick.
- **The ragdoll's bodies.** The near-body list drops them past its radius. Record the firm ragdoll's bodies wherever they are while the mode is in.
- **The view's anchor.** Record which head the camera hangs from (the root-held head, the animated head, or an escape) and its distance from the root, per tick. `locomotion: the held view changes its head` is a debug line and is not in the session log.
- **The release handback.** Log each write and the reason it ends (time out, settled, deployed, supported, or reeling), with the measured speed. Add the proxy's support state (`m_GroundInformation`) to the controller state.
- **The arrival under the lock.** Log which path the `FinishReel` detour took (the motion run, the velocity fallback, or nothing). One line per lock when the fallback first runs would have named the freeze at once.
- **The wingsuit deploy.** Log each `OPEN_WINGSUIT` injection with the vertical speed and the height, and log a refusal when the mode has not changed a few ticks later. The body state's `rule_state_name` is null for the reel's states (1757757133, 2419532966, and 1305276780), so the state the reel dropped into is unnamed.
- **The reel's orientation.** Rico's pitch can only be derived from the pose samples. A lock record field holding the reel's target direction, and whether the level direction applied, would show it directly.

## Outside this area

- 7ec1a9b0a removed the firm ragdoll's switch with the procedural body's other switches, although CONTRIBUTING.md keeps a feature's switch in the debug UI. The body area may want to review which other switches went with it.
- The view hangs from the post-blend animated head in the lock, the canopy, the wingsuit, and the reel's cases (`authority.rs:187–201`), so any pose system that moves the head moves the eyes (the camera area).
- The body frame's plausibility guard tests only proportions, so a whole skeleton carried far from the root passes it (173–176, 441–446). The hands area may want a distance-from-root test.
- 179.7 and 190.84 come 3 s and 2.3 s after lock releases, but the camera was back within 2 m of the root by 177.4 and 189.1, so they are probably separate camera items.
- At 432.95 a canopy opened from a reel running along the ground went straight to `S_JC_PARACHUTE_SLIDE_LAND`, and Rico slid on foot at 34 m/s. That is the game landing a canopy at ground level.
