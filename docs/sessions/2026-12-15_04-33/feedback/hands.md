# Hands: 15 December 04:33 feedback analysis

Written from the take `sessions/2026-12-15_04-33-48_081/recordings/2026-12-15_04-33-49_231/` and the code at 2124a6e29; file and line references are to that code. Times are the Rerun `recording` timeline (t), which starts at the tracking start, UTC 03:33:57.113; the video time is t + 6.149 s. Each item was checked against the session log, the tracking recording (`tracking-synth dump`), and video frames of both eyes; the scripts and frames were working files and are not kept.

## Summary

| Item | Verdict |
|---|---|
| 64.98 s, the magazine would not come out | Confirmed, a code issue. Of 12 grabs on the inserted magazine from 46.39 to 70.79, 9 were cancelled silently: 8 drifted more than `extraction.lateral_tolerance_m` (6 cm) sideways, toward the muzzle, before travelling `extraction.pull_m` (8 cm) along the well. The pull at 64.93 was 6 mm short of completing. A forward rock off a straight line is the natural motion, and nothing shows the pull's progress or its cancellation. |
| 79.14 s, the left hand's grip on the rifle | A code issue, not a TOML one. The support hand keeps the controller's rotation and is moved onto an anchor on the bore line, so the drawn fist crosses the handguard at 36 to 42 degrees. No data key orients the hand on the gun; the `[poses.foregrip]` finger curls in data/hands/fingers.toml only change the wrap. |
| 238 s, the hood would not open further | Probably the game model: the hood stopped about 25 to 30 degrees open within 0.25 s of the latch giving, while only the door hold was driving it, and the solver removed every opening velocity after that. The hood's hinge limit is not logged, so this is unverified. Two mod bugs then made it worse: every later grab took the hood as a loose 25 kg prop, because the hood has two bodies on one motion and the doors match only one of them, and the lid strut fought those grabs. |
| 238 to 243 s, the hands through the hood | Confirmed, a code issue. A carried (unjoined) hold draws the hand at the controller, and the stuck hood lagged the hand by up to 0.31 m. |
| 265.15 s, the legs through a held door | Works as designed, but the design doesn't cover this case. A held object never collides with the player, the drawn legs have no collision proxies (only the chest and belly do), and nothing releases a hold when the player lands on it. |
| 362.8 s, the grenade pin and the teeth | Works as designed; the trigger conditions are the problem. The pin sat at the mouth for 0.22 s against a 0.15 s dwell, but the teeth pull only when the other hand is occupied, and the left hand was empty and open. Nothing told the player why. |
| 614.9 to 617.8 s, the hand flickering on a held ragdoll | Confirmed, a code issue, and a regression of the 14 November ragdoll spasm the previous README lists as fixed. The joined hand body flips 20 to 40 cm on alternate physics steps (about 15 Hz), and the drawn hand follows it. The soft ragdoll gain from 9f5d1e740 never reaches the linear drive, and the joined drive puts an impulse sized for the whole 100 kg assembly into the 3 kg hand body. |
| 628.59 s, the detonator away from the hand | A placement issue, not a stereo artifact. Both eyes agree on a single 3D position about 15 to 20 cm beyond and 10 cm left of the hand (disparity of 315 px against 382 px for the hand). It is the detonate act's model, shown alongside the held detonator in the fist. The likely cause is that the late weapon correction is applied a second time to a model already placed at the controller grip. |
| Feedback during reloads | Every intended cue fired. All 48 reload steps the log names had their haptic within 0.12 s, and the seats' sounds are audible in the capture. The feedback is limited by design: the pull, eject, knock, and well catch are silent; the eject and catch clicks are light 20 ms pulses; and a cancelled pull gives nothing. |
| 784 to 787 s, the rifle handoff | Confirmed, a code issue. All three right-hand braces on the left-held rifle broke within three physics steps, once with the hand still to within 0.5 cm, so the brace placed the palm 15 cm or more from the tracked hand. When the left hand let go there was no brace, and the rifle dropped. The two left-hand braces on a right-held rifle that session held for seconds. |

## 64.98 s: the magazine would not come out

### What happened

The right hand held the UP-39 (`w111_assault_rifle_up_39`, a straight vertical magazine, data/weapons/wells.toml:128-143). From 46.39 to 70.79 the left hand closed on the inserted magazine 12 times, each logged as `grip: pressed ... chosen="inserted magazine (weapon)"`, with the gun's fire hold going to `the other hand is pulling the magazine out`. Three pulls completed (50.57 to 50.96, 66.70 to 66.82, 70.66 to 70.79; `Left pulled a magazine of 35` and an `eject` click). The other nine reverted to `now="nothing"` 67 to 270 ms after the grab, with no log line or haptic of their own, while the hand kept its `magazine pinch` pose until the grip opened 0.3 to 0.5 s later.

The recording has no gun frame, so the pull was reconstructed as the left grip's motion in the right grip's frame. In that frame the well's outward axis is the grip's +Z, which is 85 to 88 degrees from the barrel and 23 to 38 degrees from world down, since the gun was canted. With that axis, `Pull::step`'s rules reproduce every logged outcome: the three successes, eight sideways resets, and one push back up into the well at 69.66. The model's reset or completion comes 15 to 40 ms before the log, which is the serial poll's tick. At the reviewer's 64.93 grab, the hand had travelled 7.4 cm along the axis when its sideways drift reached 6.2 cm at 65.149, which reset the pull 6 mm short of its 8 cm. The pull went 38 degrees off the axis. All eight sideways failures drifted 6 to 9 cm toward the muzzle, and only 1 to 4 cm across the gun. They were 38 to 80 degrees off the axis, against 13 to 17 degrees for the successes. The frames at video 70.95 to 71.55 show the same thing: the hand slides down and forward off the magazine, and the magazine stays in the gun.

### Root cause

`Pull::step` (crates/jc3vr-weapons/src/controllers/weapons/reload/extraction/mod.rs:73-116) measures the hand's displacement from where it grabbed, in the moving gun frame. It resets once the component across the well's axis passes `extraction.lateral_tolerance_m` (0.06 m), or the hand goes back past `extraction.grab_radius_m`, and completes at `extraction.pull_m` (0.08 m) along the axis (data/weapons/reload.toml:139-147). The tolerance is a fixed distance from the start, so a pull that leans forward at more than about 37 degrees (atan(6/8)) always resets first. Pulling a magazine with a forward rock is common, and nothing in the game resists the hand or shows the axis: the magazine part stays drawn in the well until the pull completes (extraction/mod.rs:1-5), so the only visible cue is the hand leaving it. The reset is silent (extraction/mod.rs:107-110, :419-423): no log, no haptic, and the hand keeps its pinch.

The 14 November analysis covered the clip release button (1121.42 there), not this pull.

### Fix

- Judge the pull by a cone, not a fixed lateral band: complete when the displacement's length reaches `pull_m` with the displacement within a configurable angle of the outward axis, and cancel only when the hand pushes back into the well or leaves a sphere of about two `pull_m` without completing. Replayed over the 12 attempts, a 60-degree cone completes 9 and a 75-degree cone completes 11. The one left over is the push up into the well.
- While a pull is active, slide the gun's magazine part out along the well by the hand's travel projected on the axis (clamped to `pull_m`), and draw the pinching hand on the magazine, so the player sees the magazine come with the hand. The part is already shown and hidden through `engine::show_magazine_part`.
- Give the pull a light tick every centimetre of progress and a distinct cancel cue, and log `reload: the magazine pull was cancelled` at info with the reason, the travel, and the sideways distance.
- A data-only stopgap: `extraction.lateral_tolerance_m = 0.12` completes 8 of the 12 in replay, but at 1 cm of travel it allows 12 cm of drift, so it is looser than a cone where looseness doesn't matter and no help to a near-perpendicular pull. Lowering `pull_m` alone (0.06 completes 5) does not address the direction.

## 79.14 s: the left hand's grip on the rifle

### What happened

The left hand braced the right-held rifle at its handguard from 75.57 to 81.46 (`regions: the left hand braced the gun at its handguard`, a brace joint on the gun body). The frame at 79.14 (both eyes) shows the left hand at the front of the short handguard, its fingers curling up and over the gun near the front sight, with the handguard crossing the fist diagonally instead of lying along the palm. From the tracking, between 76 and 81 s the left controller's fist axis (the grip's −Z, which the mod's hold tables describe as running up the curled fingers toward the thumb) was 36 to 42 degrees from the barrel, and the palm faced the gun's underside: a cradle from below, held at an angle.

### Root cause

The foregrip pose moves the off hand so that its grip lands on the foregrip point, keeping the controller's rotation (crates/jc3vr-weapons/src/controllers/weapons/foregrip.rs:13-14, `onto_foregrip` at :348-364, used by `two_hand` at :301-344). For a hand that braces anywhere, that point is the region anchor on the bore line (`regions::classify`, regions/shape.rs:209-244, `on_line`). So the fist's centre goes on the bore and its axis is wherever the controller points. An Index handle held as a handguard is naturally 30 to 45 degrees off the bore, and nothing turns the drawn hand onto the gun. The physical brace keeps the same palm frame (`guns::math::brace_palm`, crates/jc3vr-physical/src/controllers/physical_hands/physics/guns/math.rs:16-23).

Which data keys apply, as asked:

- data/hands/fingers.toml `[poses.foregrip]` (:137): each finger's curl, splay, and hook for a hand on the handguard. Tightening it changes the wrap, not the angle.
- data/weapons/handling.toml `[foregrip]` (:171): `radius_m`, `release_distance_m`, `blend_s`, `fallback_distance_m`, `min_span_m`, and `max_turn_deg` set when the hand takes the foregrip and how far it steers the gun, not how the hand sits.
- data/weapons/hold.toml `[regions]` and `[regions.shape]` (:107, :118): where the regions are along the gun, which only moves the anchor.
- data/body/aim.toml has no hand-orientation keys (rays, assist, and the sight tool).

### Fix

In `onto_foregrip`, for a hold whose region lies along the bore (the handguard, the barrel, and possibly the stock), also rotate the off hand about its grip point by the shortest swing that lays its fist axis along the bore. The swing should go forward or back, whichever is nearer the controller, keep the controller's roll about the bore, and blend by `hold.weight`. Past a cap of about 60 degrees, keep the controller's rotation, so a deliberate odd hold stays odd. Move the fist's centre off the bore by the handguard's half-height toward the palm (from the gun's box), so the palm rests on the handguard instead of the bore passing through the fist. The brace must take the same aligned palm, because `brace_palm` builds its target from the palm's orientation; otherwise the brace's frame and the drawn hand disagree. The alternative, offsetting only the position, leaves the diagonal fist, which is the visible fault.

## 238 to 243 s: the car hood

### What happened

The car is an `oldmini`, a model loaded at 21.89. At 236.63 the right hand took the hood by its handle (the door path, latched). At 236.94 `the latch gave, and the hand holds the door ... slot="hood" ... body=1716`, with an `unlatch` bump. The hood rose at up to 1.7 m/s and by 237.18 had stopped about 25 to 30 degrees open, judged from its body's orientation against the chassis. From then until 237.74, with only the door hold driving it, the hold commanded 1.0 to 2.0 m/s upward each step, the lag grew from 7 to 19 cm, and the velocity read back after every physics step was 0.2 to 0.4 m/s downward with the pose fixed to the millimetre. That is a body against a hard constraint. The top-down frames at 236.55 to 242.05 show the hood's front edge lifted off the grille and going no further.

From 237.74 the left hand and then both hands took the hood again four times (237.74, 239.07, 240.14, and 242.94), each logged as `loadout: #N (a prop) ... taken off the ground` on `vehicle part ... body 1672`. The grip scans offered only a 25 kg prop, never the hood door. Bodies 1672 and 1716 are the same hood: in the same tick the pickup's velocity write on 1672 reads back, to seven digits, the value the hinge had just written on 1716, so they share one motion. The chassis has the same twin bodies, 1191 and 1192. From 237.74 to 237.90 both hands drove that motion with opposite commands, the left hand's prop drive at about −0.9 m/s and the right hand's door drive at +1.6 m/s. From 237.94 the lid strut (`doors/hinge/mod.rs:458`) wrote the hood's velocity every tick before the prop drive did. The hood did not move again: its pose stayed fixed while the target sat 0.2 to 0.31 m above it.

The hands: from 237.9 to 244.6 the late update moved each drawn wrist only 1 to 4 cm from its controller, while the hold's lag reached 0.31 m. So the hands were drawn at the controllers, inside and through the hood, which is what the frames at 238.4 to 240.8 show.

### Root cause

- The stop: the only writer while the hood stopped was the door hold, and the mod sets no opening limit. `engine::set_native_latch` only moves the kept-open angle, `DoorInfo::m_KeepOpenMinAngle_Rad`. The likeliest limit is the hinge's own largest angle ([`DoorInfo::m_HingeMaxAngle_Rad`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/vehicle::vehicle::DoorInfo##field-m_HingeMaxAngle_Rad)), the hood part's authored constraint, which would make it the game model. Contact between the loose hood and the car's own body is the alternative. Neither the hinge's limits nor the hood's angle are recorded, so this is unverified.
- The re-grabs as a prop: a hit on a vehicle part is the doors' to take only while some part still hangs by the hit body, and that test compares the hit body with the part's single body id (`PartInstance::GetPfxVehiclePartIfAny` and its `m_BodyId`; `engine::broken_off` and `detached`, crates/jc3vr-physical/src/controllers/physical_hands/doors/engine.rs:89-103, :398-403, `loose_body` at :457-461). The ray hit body 1672, the part's id is 1716, so `detached` found no part and called the hanging hood broken off. `bodies::classify` (crates/jc3vr-physical/src/controllers/physical_hands/bodies.rs:61-67) then made it a 25 kg prop. The doors' own reach for an open part (`doors::observed_reach`, doors/mod.rs:102-110) did not take it either.
- The strut fighting the hold: the hinge registry treats a door as held only when the hands hold its `m_BodyId` (`HingeTick::held`, hinge/mod.rs:390-391), so a hood held through 1672 counted as free. Above `hinge.strut_fraction` of its travel, a free lid is held where it is against its weight (hinge/mod.rs:148-178, driven at :429-458).
- The two holders: the right hand's door hold and the left hand's prop hold saw two different objects, so nothing shared or arbitrated the motion.
- The hands through it: a carried hold without a joint removes the hand body (`hand bodies: removed a hand body ... the hand took a gun or carries what it holds`), and only a joined hold draws the hand at its body (`render_holding`, crates/jc3vr-physical/src/controllers/physical_hands/physics/step.rs:170-174). A carried hold of an object that cannot follow shows the hand passing into it by the whole lag. The hold did not tear, since `tear_distance_m` is 1.0 m (data/hands/pickup.toml:34).

### Fix

- Identify a door part by its owner object, or by the motion its bodies share, not by `m_BodyId`: in `detached`, `observed_reach`, and the hinge's `held` test. A re-grab of an open hood then goes through the door path: held as a door, with the hinge's held flag and the tear rules.
- Confirm the stop before changing it: log the hinge's smallest and largest angles at the unlatch and the open angle in the held event (see Logging gaps). An offline check needs no IDA, either: read the `oldmini_hood` constraint's angular limit from the vehicle's parts or deform resources with the door-handle extractor's readers (tools/door_handles/). If it is the authored limit, keep it, and play a short stop bump when a held door reaches its hinge's largest angle so the stop reads as a stop. Raising the limit would need to know where the hknp hinge limit lives, which `DoorInfo` may only mirror; that needs RE.
- Draw a carried hold's hand at its grab point once the hold lags past a few centimetres, as `render_holding` does for joined holds, so the hand stays on the hood and the arm stretches toward the controller up to the tear distance.

## 265.15 s: the legs through a held door

### What happened

At 262.01 and 262.05 both hands took a loose car door (object 0x1d276a640, body 1678, 25 kg, the window frame visible in the video) as a prop, at a load near 1.0. From 263.25 to 266.9 the player jumped and landed four times running down a slope at about 6 m/s with the door held low in front. The frames at 263.4 to 266.3 show the jeans legs passing through the door's inner panel. The character's ground body was never the door; it was the terrain, or body 92 at the start. The hold ended when the grips opened at 266.94 and 266.97.

### Root cause

This is the design. While held, every body of the object is kept from colliding with every player body (`physical_hands::carry_collision`, crates/jc3vr-physical/src/controllers/physical_hands/carry_collision.rs:1-5), so the capsule passes through it. The drawn body's only collision proxies are two keyframed capsules on the chest and belly (`physics::drawn_body`, drawn_body.rs:9; docs/mod/input/physical-hands.md:83), so nothing stops a held object at the legs. And no rule ends a hold when the player comes down on the held object.

### Fix

- Add thigh and shin capsules to `drawn_body`, built from the drawn legs as the torso's are, so a held prop meets the legs and is pushed ahead instead of through them. They need the same exclusions as the torso's: no strike haptics, no tear strain, and suppression while a hand reaches a hip holster or pouch.
- For the reviewer's expectation: when a held body is under the capsule's base, within its footprint, while the player is falling or landing, end that body's leases with the player's capsule and release the hold with the `let go` cue. The capsule then lands on it, as on any loose door. Releasing whenever the legs meet the held object was considered and rejected, since it would drop a carried object mid-stride.

## 362.8 s: the grenade pin and the teeth

### What happened

The right hand took a grenade at 361.85. From 362.66 to 362.88 the pin, 6.5 cm up the grenade from the grip, was 1.5 to 5 cm from the mouth point, then the hand yanked away at up to 4.8 m/s. Nothing happened. At 364.47 the trigger pulled the pin (`the pin is pulled ... by="the trigger"`). The left hand held nothing and its grip was fully open (squeeze 0.00) throughout. No haptic or log line marks the attempt.

### Root cause

The teeth pull (`TeethPull::step`, crates/jc3vr-weapons/src/controllers/weapons/grenade/pin.rs:81-133, fed by `at_mouth` at grenade/mod.rs:731-748) needs all of the following:

- The pin within `pin.mouth_radius_m` (0.08 m) of the mouth point, `pin.mouth_in_head_m` (8 cm below and 7 cm in front of the eye midpoint).
- For `pin.teeth_dwell_s` (0.15 s); data/weapons/grenade.toml:59-72.
- With the other hand occupied: holding something, its grip closed, or untracked.

The first two held; the third did not, so the dwell never counted. This follows the design: a grenade brought to the face while the other hand could pull the pin pulls nothing. The rule is silent, so the player cannot learn it.

### Fix

Drop the occupied-hand condition and require a deliberate gesture instead: the dwell at the mouth followed by the grenade leaving it faster than about 1.5 m/s within about 0.3 s. The reviewer's yank was 4.8 m/s. A grenade only passing the face meets neither condition. Add a faint tick when the dwell is met, so the player knows the teeth have it, and update the pin section of docs/mod/input/grenades.md. Keeping the condition and only adding a "use your other hand" cue was considered, but it keeps a rule the reviewer did not expect.

## 614.9 to 617.8 s: the hand flickering on a held ragdoll

### What happened

At 612.84 the right hand took a seated rider. The yank toppled him, and at 613.61 the hand took his ragdoll's bone 12868 (`mass_kg=99.99 joined=true`), through a fixed joint, until 618.48. The hold's target sat a median 0.47 m (up to 0.85 m) from the grab point: the hand could not lift him. The physics steps show the hand body 5862 jumping 20 to 40 cm on alternate steps while the held bone moved smoothly. Its velocity alternated between about +3 and −12 m/s, and the hold's load between 1.0 and 0.1 to 0.6. Steps 3907 to 3920 (615.35 to 615.79) repeat the pattern without a break. The drawn wrist follows: the late update's drawn wrist and the tick's IK target both flip between two positions 20 to 35 cm apart on alternate ticks. The drawn wrist moved a median 0.4 cm per rendered frame, but 33 cm or more on one frame in ten, with three `excess_translation` refusals. The left hand and the controller moved under 1.6 cm per frame. Eight consecutive video frames from 615.30 show the arm jumping.

### Root cause

- The ragdoll's soft pull never reaches the linear drive. `holding_tuning` gives a hand joined to a ragdoll `constrained_gain_share` (0.4, data/hands/bodies.toml:28) of the linear and angular gains (crates/jc3vr-physical/src/controllers/physical_hands/physics/state.rs:384-401). The step then builds the hand's tuning as `DriveTuning { linear_gain, ..held_tuning }`, with `linear_gain` taken from the unshared `tuning.linear_gain` (physics/step.rs:258, :262-271). So the linear gain is the full 1.0, and only the angular gain is softened. This was already so when 9f5d1e740 added the soft pull for the 14 November spasm, so that fix never applied to the linear drive.
- Even at 0.4 the gain would not settle this hold. `drive_joined` (physics/drive.rs:137-212) sizes the impulse for the whole assembly (`tuning.mass_kg` includes the 100 kg ragdoll), caps it at the hand's force over the step, and adds all of it to the 3 kg hand body's velocity (`applied / hand_mass`, :185-195). It relies on the joint to share that momentum with the assembly in the same step. A capped impulse is about 11 m/s on the hand, and a fixed joint to a 7 kg bone that hangs the rest of a ragdoll does not pass it on in one solve. The hand body leaves the bone by about Δv·dt ≈ 0.35 m; on the next step the drive asks less and the joint pulls it back. That is a period-two cycle, which the capped load alternating 1.0 and low confirms.
- The drawn hand shows it, because a joined hand is drawn at its body up to the tear distance (`render_holding`, step.rs:170-174).

### Fix

- In step.rs, start the contact-gain and follow-through scaling from `held_tuning.linear_gain`, so `constrained_gain_share` applies.
- In `drive_joined`, bound the hand's velocity change so the joint error it opens in a step stays within a few centimetres: Δv at most a joint slack over dt, with the rest of the impulse carried to later steps. The alternative is to apply the capped impulse to the held bone at the grab point and let the hand ride the joint. Add a drive test of a 3 kg hand joined to a 7 kg bone hanging about 90 kg that fails on alternating Δv.
- Draw a hand joined to a ragdoll at its grab point on the held bone, which moves smoothly, instead of at the hand body. A body that still oscillates then never reaches the view.

## 628.59 s: the detonator away from the hand

### What happened

At 627.17 the C4 pouch was empty and `the detonator came out` into the right hand. At 628.17 its trigger detonated three charges, and at 628.21 `c4: the detonate act's detonator is placed in the hand`. The frames from 627.25 to 630.45 show the held detonator as a small blue part inside the fist throughout. From about 628.4 to 629.0, while the act plays, a second, full-size blue detonator with a red cap stands upright beside the hand.

In both eyes at 628.59, its red cap's centroid is at the same height (917 and 919 px). Template matching gives these horizontal disparities, left x minus right x: 315 px for the detonator, 382 px for the hand, and about 190 to 195 px for the far hills and viaduct. The display's two views are each turned outward by about 6 degrees, which is why distant points show that offset. Both objects therefore fuse at finite depths, with no vertical disparity: the hand at roughly 0.45 m and the detonator at roughly 0.6 m. So the detonator is a correctly rendered object placed about 15 to 20 cm beyond and 10 cm left of the hand. Its gap from the hand differs between the eyes only because its depth differs. This is not a single-pass artifact, and checking it in multi-pass is not needed.

### Root cause

`place_act_detonator` (crates/jc3vr-weapons/src/controllers/weapons/c4/weapon.rs:333-381) writes the C4 weapon's first gun's [`WeaponData::m_WorldMatrixT1`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::weapon::WeaponData##field-m_WorldMatrixT1) to the input tick's controller grip composed with `detonator_hold`, the same model and hold the owned detonator uses (c4/detonator.rs:1-21). The owned copy sits in the fist, so the hold is right. The act's model gets one more step: `held::detonator_hand` makes the late weapon render treat it as a gun in the hand (crates/jc3vr-body/src/controllers/hands/late/weapon.rs:69-79). That re-pushes it as the correction times the character-relative interpolation of its matrices (:204-212). With the presentation layer on, the correction is the drawn hand's offset from the game's animated hand (`hand_delta`, late/frame/mod.rs:315-321). For a gun, whose matrix the game derives from the animated hand, that is right. For a matrix already at the controller grip, it moves the model a second time by however far the detonate act's animation carries Rico's hand from the drawn one. The arm wasn't overextended (shoulder to drawn wrist 0.48 m, late displacement about 3 mm), so a reach shortfall does not explain it. This is the likeliest cause, unconfirmed: the recording has neither the act model's matrices nor the correction.

Two detonators are shown because the held detonator stays in the hand while the act shows the weapon's own model. The 14 November README records the act's detonator being placed in the pressing hand (709cc26e) for the case of a charge in the hand. With the detonator already held, both appear.

### Fix

- When the act plays while the owned detonator is in the hand, hide the act's model ([`WeaponData::m_BaseModelInstance`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::weapon::WeaponData##field-m_BaseModelInstance) of gun 0) and keep the owned one. That is the least risky fix and leaves one detonator, in the fist.
- Where the act's model should show (a charge in hand), leave it out of the late weapon correction and push its model matrix at render time from the render-time grip, as `detonator::render_frame` does for the owned model, so the two paths cannot disagree. Placing `m_WorldMatrixT1` in the animated hand's frame so that the correction lands it on the grip was considered, but it couples the placement to the presentation layer's internals.
- Confirm with a diagnostic first: the act model's matrix after the correction against the render-time grip.

## Feedback during reloads

### What played

The session log names 48 reload steps, and the recording's haptic events show each one's intended cue within 0.12 s:

| Step (log) | Count | Cue (code) | As played |
|---|---|---|---|
| Pull completes | 3 | `eject` on the pulling hand (extraction/mod.rs:397) | click, 0.39, 20 ms |
| Eject by the release | 8 | `eject` (reload/deferred.rs:123) | click, 0.39, 20 ms |
| Knock out | 3 | `magazine knock` on both hands (reload/knocking.rs:198) | thud, 1.0, 70 ms |
| Belt reload | 16 | `belt seat`, then the ready cue (deferred.rs:113-121) | thud, 1.0, 70 ms |
| Magazine from the pouch | 4 | `pouch take` (reload/steps/mod.rs:413) | click, 0.25, 20 ms |
| Well catch | 8 | `well catch` on both hands (steps/mod.rs:525) | click, 0.31, 20 ms |
| Seat by hand | 6 | `magazine seat`, then the ready cue (steps/mod.rs:582, :640) | thud, 1.0, 70 ms |
| After each seat | 22 seats | `ready to fire`, two pulses (steps/mod.rs:365) | 42 bumps, 0.62, 40 ms |

Sounds are not recorded and are logged only at debug level (`reload: played the seat's sound`, steps/mod.rs:779), so the capture's audio was checked instead. All four hand seats at 52.42, 68.96, 71.72, and 86.50, and the belt seat at 226.23, show a transient of −18 to −21 dB against −28 to −35 dB ambient, each 0.33 s after the log line, which is consistent with a fixed capture latency. The three pulls, the knock at 85.83, and the well catch at 68.19 show none, as designed.

### What is limited, and why

- By design, the pull, eject, knock, and well catch are silent. The game voices a reload as whole-clip events, so only the seat has a sound of its own (docs/mod/input/reload.md:89).
- The eject, well-catch, and pouch clicks are light and short: strengths 0.6, 0.4, and 0.25 in data/haptics/cues.toml:191-201, played at 0.39, 0.31, and 0.25 over 20 ms.
- A pull gives nothing at its grab, through its travel, or when it is cancelled (64.98 above), and the magazine doesn't move with the hand.
- `round dropped` (840.38) has no cue.

### Fix

Raise `eject` and `well_catch` in data/haptics/cues.toml, toward 0.8 and 0.6 with a longer length, as a quick tuning pass. Add the pull's progress ticks and cancel cue from the 64.98 item. For sounds, the open question is whether the weapons' sound banks hold separate magazine-out and magazine-in events that `engine::play_sound` could address, or only whole reloads. That needs a look at the weapon sound bank's events (RE), and it decides whether the pull, eject, and knock can have sounds at all. Also record each reload sound in the tracking (see Logging gaps).

## 784 to 787 s: the rifle handoff

### What happened

The UP-39 was in the left hand (gun body 3240, made at 765.18). The right hand grabbed it three times, at 784.05, 785.28, and 786.51, each logged as `chosen="foregrip (weapon)"` 31 to 80 mm away, `regions: the right hand braced the gun at its handguard`, and a brace joint. Each brace ended 134 to 150 ms later with `held guns: ended a gun's joint ... role="brace" ... reason="the support hand left the gun"`, which is three physics steps after the joint was made. The right hand moved 20 cm in the first attempt and 3 to 6 cm in the second. In the third it moved under 0.5 cm in the world and 2 cm relative to the left hand, and that brace still broke in three steps. At 786.76 the left grip opened (squeeze falling from 0.96 to 0.03 over 786.70 to 786.83), and with no brace engaged the rifle left the hand into the world (`loadout: #30 ... moved from the left hand to the world (dropped)`). Each brace's take and break played the same `draw, holster, or foregrip` click. No `the holding hand let go, and the ... hand slides ... onto the grip` line occurs anywhere in the take.

Only five braces occurred in the take. The two left-hand braces on the rifle held in the right hand (34.89 and 75.57) lasted 1.7 and 5.9 s and ended when the hand opened. The three right-hand braces on the rifle held in the left hand each lasted three steps.

### Root cause

The handover is designed as: the holding hand lets go while the other hand braces, and the gun passes to the bracing hand (regions/mod.rs:15-17, `grip_from_brace` at :145-178). That needs a brace engaged at the moment of release, and here the brace never survived. The brace breaks when the tracked palm is more than `brace.break_distance_m` (0.15 m) from the brace's palm target for `brace.break_steps` (3) steps (data/hands/bodies.toml:234, :238; crates/jc3vr-physical/src/controllers/physical_hands/physics/guns/step.rs:460-482). The target is the gun body's pose composed with the brace contact's point in the gun's frame, plus the palm's offset (`brace_palm`, guns/math.rs:16-23). Breaking in exactly three steps with the hand still means the target was 15 cm or more from the palm from the first step. That only happened with the gun in the left hand.

The contact is measured in the holding wrist's frame (`brace_contact`, crates/jc3vr-weapons/src/controllers/weapons/gun_bodies/holds.rs:79-97), from `GripGeometry`, which `engine.rs:415-428` measures by asking [`WeaponBase::GetGripPosition`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::weapon::WeaponBase##func-GetGripPosition) for the other hand's grip. For a rifle in the left hand, that asks the engine for its right-hand grip, a case the game never produces. Two hypotheses, both unverified: that call returns a point for the right-handed hold rather than this gun's, or some other part of the geometry assumes a right-hand holder. The brace break carries no gap or target in the log, so which one cannot be settled from the take.

### Fix

- Find the asymmetry with a pure test first: `brace_contact` followed by `brace_palm` for a left-hand holder with a right-hand support must return the tracked palm at the moment of acquisition, as it does for the mirrored case. Log the break's gap and the contact point (see Logging gaps). If `GetGripPosition` is the cause, mirror the geometry measured for a right-hand holder, or use the region's anchor alone for a left-hand holder; what `GetGripPosition` returns for a left-held gun is worth one IDA look.
- Make the handover tolerate the moment: when the holding hand opens while the other hand's grip is closed on the same gun (its foregrip hold engaged, or its brace broken within the last half second), pass the gun to that hand instead of dropping it.
- Give a broken brace its own cue, different from the click that takes it.

## Questions for the reviewer

- 64.98: should the magazine slide out visibly with the hand along the well, constraining how the drawn hand moves, or only follow once the pull completes? The first changes the render path as well as the gate.
- 79.14: should a hand on the handguard snap onto the gun (fist along the bore, your roll kept), even though the drawn hand then differs from your real hand's angle by up to about 40 degrees?
- 362.8: should the teeth work while the other hand is free, if the pull also needs the yank away from the mouth? Or do you prefer the occupied-hand rule plus a cue?
- 784 to 787: did you mean to pass the rifle by taking the handguard and then letting go with the left hand (the designed route), or by taking the pistol grip directly from the other hand? A direct grab of the grip from the other hand is a second route the fix would need.
- 628.59: with the detonator already in the hand, should the detonate act show nothing extra, or should the act's model replace the held one while it plays?

## Reviewer's answers

Given on 15 December, after the questions above.

- 64.98 s: the magazine slides out along the well with the hand, with the cone and a cue when a pull is cancelled.
- 79.14 s: the support hand snaps onto the gun's axis, and the gun also comes to meet the hand. The aim is to avoid desynchronising the real and virtual hands. The reach at which a second hand can take the gun should also shrink, so that the gun is never pulled more than about 20 cm (the reviewer's rough number): the gun comes to sit in the hand only from a realistic distance.
- 362.8 s: the teeth work with the other hand free, when the hand also yanks away from the mouth.
- 784–787 s: the reviewer was grabbing roughly at the top of the rifle with the right hand while still holding the handgrip with the left. What a good-feeling handoff is needs more testing in the headset before a fix is designed.
- 628.59 s: with a detonator already in the hand, the detonate act shows nothing extra.

## Logging gaps

The logs and the recording were not enough for several of these items. What was missing, and the event or field that would close each gap:

- Magazine pull: nothing records a pull's cancellation, its travel, its sideways distance, or the gun's well axis, so the 64.98 analysis had to assume the gun frame from the right controller. Add an info line `reload: the magazine pull was cancelled` with the reason, `travel_m`, `sideways_m`, and the attempt's duration. Also add a per-tick diagnostic event while a pull is active, with the well's mouth and axis in the cockpit frame.
- Brace breaks: `the support hand left the gun` gives no distance. Add `gap_m`, the target, the tracked palm, the contact point, and the holder hand to the line, and the region's anchor to the `regions: ... braced` line.
- Doors: the hinge's smallest and largest angles are not logged at the unlatch, and the held event has no open angle, so the 238 stop cannot be assigned to the game for certain. Add `DoorInfo::m_HingeMinAngle_Rad`, `m_HingeMaxAngle_Rad`, and `engine::open_angle` to the unlatch line and to the held event for door holds. Add a line when a held door sits at its largest angle. When a vehicle part is classified as a loose prop, log why (`broken off: no part hangs by body N`) and the part's bodies that share the motion. The lid strut's start and stop are debug-level; make them info.
- Sounds: no sound reaches the recording, and the reload's are debug-level. Add a tracking event per mod-played sound (the cue, the weapon, and whether the engine returned a usage), or raise `reload: played the seat's sound` and its refusal twin to info.
- Grenade pin: nothing records a pin at the mouth or why the teeth waited. Add a diagnostic when the dwell is met with the other hand free.
- Joined holds: the held event lacks the hand body's offset from its seat on the held body, the drive's injected velocity change, and the linear gain actually used. Any one of them would have shown the period-two cycle and the overridden gain at once. The bodies event has positions and velocities, but only for nearby bodies, every few steps.
- Carried holds: the gap between the drawn hand and the held grab point is not recorded; the late update's displacement measures the controller, not the hold.
- C4 act detonator: no event carries the act model's matrices, the grip, or the correction applied. Add one at the act's first update and while it plays.
- Held objects and the body: nothing records a held body overlapping the capsule or under its base (265). Add a diagnostic from the carry collision's lease pass.

## Outside this area

- At 632.64 to 632.81 a `modernroadster` hood was torn from the hand 26 ms after its latch gave (`a hold was lost: it was torn from the hand`), then latched shut at 108 degrees per second, which looks like the tear firing during the unlatch.
- 18,037 of the session log's 22,867 lines are `single_pass` diagnostics, 15,625 of them `cb13 eyes` lines at about 15 Hz, which bury the gameplay lines.
- The late update refused 3 frames with `excess_translation` during the ragdoll hold. The refusal falls back to the tick's pose, which shows as a jump of its own.
