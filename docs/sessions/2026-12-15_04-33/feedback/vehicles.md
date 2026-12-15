# Vehicles and the stunt position: 15 December 04:33 feedback analysis

Written from the take and the code at 2124a6e29 (the build string `2026-12-15 04:19:47`). Times are the Rerun `recording` seconds `t`: `t` = 0 is the start of the tracking recording (UTC 03:33:57.113), and the video time is `t` + 6.149 s. Evidence came from `tracking-synth dump --json` (the controller state, the `pose`, `bodies`, `body_intro`, `body_state`, and `injected` events, and the frames' recenters), video frames, and the session log. Scratch tables and contact sheets were kept in `/tmp/jc3vr-analysis/vehicles/` and are not part of the repository.

Headings and angles are world yaws in degrees about +Y; a heading that grows is a turn to the left. "Cockpit forward" is the heading of the controller state's `view.view` (the cockpit-to-world rotation), "head" is the heading of `view.head_world`, and "body" is the character's heading.

## Summary

| Item | Verdict |
|---|---|
| 476.5, Rico sits on top of the F1 car instead of playing the entry | Confirmed, caused by the mod. The no-door entry is not among the states [`Character::IsInVehicleAttachState`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-IsInVehicleAttachState) covers, so the body treated it as a jump. The IK body's airborne state and the procedural torso held Rico's hips about 0.9 m above the car while the clip vaulted him into the tub. Fix: count the seat tracker's entry and exit phases as the vehicle case. |
| 476.9 and 680–685, the F1 car and the bike clip into what is under them and explode | Confirmed, caused by the mod (high confidence for the car, moderately high for the bike). Rico's drawn-torso capsules are keyframed bodies on the weapons layer. They are made once in the on-foot collision group and never remade when a seat moves the player into the vehicle's group, so in the seat they collide with the vehicle and ram it. This is new since 1d571ce7f (15 November). Fix: remake the capsules when the player's group changes, and leave them out of vehicle seats. |
| 665–669 and 671–675, the bike's alignment overshoots by about 45 degrees | Confirmed. The entry steps turn the cockpit's forward onto the body and ignore where the player faces, which was 12 to 48 degrees off and growing. The seat lock's yaw re-base, which removes that offset, never ran: steps that finish after the clip leave no follow bank. This regresses the seat-lock re-base that the 14 November analysis lists as fixed, and the gap comes from 5b6cd60f. Fix: step toward the player's facing, and always record the steps' settle. |
| 632.6–632.9, the 180 degree flip "into the stunt position" | Not a stunt position. A roadster hit Rico. 25 ms into the ragdoll the rule state left the states the mod reads as a ragdoll, so the case read "jump", and the view rode the heading of a body tumbling past vertical, which reverses. Fix: hold the view's heading whenever the body is tipped far from upright, and identify the state. |
| 821.4–821.5, stepping onto the jeep turns the view | Confirmed, caused by the mod. The roof mantle's own stunt entry turned Rico 56 degrees toward the jeep's heading and moved him 1.0 m, and on a roof the view rides the body. The grapple's roof entry at 699.7 kept the heading. Fix: enter at the climbed point, keep the heading, and hold the view across the entry. |
| 731–731.9, Rico backflips on the way out of the car | Confirmed. This is the game's roof jump, `S_STUNT_BACKFLIP_JUMP_EXIT_VEHICLE`. A 158 ms tap of the seat's stunt-or-exit button took Rico onto the roof, and a later press of the same button on the roof was the jump. The camera stayed on the inverted head. Fix: reverse-engineer a roof exit that does not flip, keep presses that began in the seat from reaching the roof's jump, and keep the view off an inverted head. |

## The F1 car and the bike explode (476.9, 680–685)

### What happened

The F1 car sat on the deck of a car-carrier trailer. The car is bodies 15964 and 15908 (639 kg). Bodies 760 and 761, two objects in one system group of their own, fit the trailer.

- From 475.66 to 476.65, both car bodies stayed at the same height with a resting velocity of −0.1 to −0.2 m/s.
- The seat locked at 476.554 (`S_IDLE_DRIVER_VEHICLE`), and the procedural case became "seated in a vehicle" at 476.621.
- In the next step (476.650 to 476.678) the car's vertical velocity went to −4.4 m/s, and it reached −7.1 m/s at 476.705. That is about 160 m/s² downward in one 27 ms step, far beyond gravity.
- By 476.744 the car was 0.74 m lower, inside the deck. In the frame at 476.8 the view shows only the deck plate, and at 476.95 the car is in the deck. The trailer body 760 took (−3.2, −1.6) m/s.
- At 476.996 debris bodies flew upward at 5 to 10 m/s. The frame at 477.2 is the explosion's flash, and Rico died at 476.79 (`ACT_HITREACT_FLY`, then dead).
- Over the same steps, Rico's drawn hips (the `Final` pose) fell from 0.91 m above his root at 476.57 to 0.27 m at 476.744 (0.64 m in 0.17 s), as the seat took the body back from the IK body (see the next section). The root sat at the car's origin, within 4 cm. The car's downward speed matches the drawn body's drop.

The bike's ride (second hijack, seat locked at 672.18):

- The right hand took the handlebars at 676.07 and the left at 679.07, and the riding state went `S_SLOW_TO_FAST_RIDING_MOTORBIKE` at 679.27 and `S_FAST_RIDING_MOTORBIKE` at 680.20. Between 679.5 and 680.5 the drawn head moved 0.1 m forward and down as the player leaned toward the bars.
- At 680.126 the bike's angular velocity (bodies 10104 and 2520) jumped from (−0.2, 0.3, 0.4) to (−1.4, 0.5, −0.4) rad/s within one step. At 680.459 its linear velocity changed by about 2.3 m/s within one step.
- From 680.19 the recording introduces breakable parts of the bike coming away: six 0.1 kg parts (twelve bodies) by 680.42, then a 10 kg part at 681.96. Most of them came away about 1 m above Rico's root, at handlebar and instrument height.
- The bike rode tipped 33 to 44 degrees from 680.5 to 685 (the frames at 681.8 to 682.6 show the horizon at that angle).
- The game rolled Rico off at 685.2 (`S_ROLL_OUT_EXIT_LEFT_MOTORBIKE`), and the frames at 686.5 to 687.5 show the bike burning by the road.

Two causes can be ruled out. The mod applied no logged force to either vehicle: there are no `force` events in either window. The hand bodies were out of the world in both seats, removed at 476.620 and 671.740 with `the hand stopped acting`. They were also in the vehicle's group there.

### Root cause

Rico's drawn torso has two collision capsules, a chest capsule from `Spine2` to `Neck` and an abdomen capsule from `Hips` to `Spine2`, at 0.8 of the keep-out's 0.14 m and 0.13 m radii. They are described in `crates/jc3vr-physical/src/controllers/physical_hands/physics/drawn_body.rs:1-23`. They are keyframed bodies on the hand bodies' layer, [`PfxLayer::WEAPONS`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::PfxLayer##variant-WEAPONS) (`physics/body/mod.rs:222`). Each step sets their velocities so they land on the drawn torso (`drawn_body.rs:270-291`). They exist whenever the procedural torso writes with a weight above zero (`crates/jc3vr-body/src/controllers/body/procedural/mod.rs:621`, `drawn_body.rs:123-160`), and that includes the "seated in a vehicle" case at weight 1.

Their system group is `player_system_group()`, read once when they are made (`drawn_body.rs:236`), and `step` makes a capsule only into an empty slot (`drawn_body.rs:142`). Taking a seat moves the player's proxy into the vehicle's system group. The hand bodies follow that change: `lifecycle.rs:169` and `:556-558` remake them with the reason "the player's collision group changed" (logged at 475.660 and 671.675). The capsules have no such check, so they stay in the on-foot group.

Under the engine's group filter ([`CustomGroupCollisionFilter`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::CustomGroupCollisionFilter); `docs/engine/physics/havok-bodies.md`, "Collision filtering"), bodies in different system groups collide when the layer table says their layers do. `WEAPONS` collides with the three vehicle collision layers. In the same group, with zero subsystem ids, they never collide. So the capsules hit their own vehicle only while they are in the old group. A keyframed body does not yield, so an overlap is resolved entirely by moving the vehicle, at the capsule's speed.

In each case below, the capsules were never removed and remade between their creation on foot and the seat. No "made a torso capsule" line falls between the two, and from the group change to the seat the torso's weight stayed above zero (`torso_now` is 0.85 or more at every hand-over):

| Vehicle | Capsules made (on foot) | Player's group changes | Seated | Result |
|---|---|---|---|---|
| F1 car | 460.382 | 475.660 | 476.621 | rammed at 476.65 |
| Bike, first entry | 637.036 | 664.101 | 664.170 | parked 5 s, no damage seen |
| Bike, second entry | 670.474 | 671.675 | 671.741 | damaged from 680.13 |
| Car at 702 | 702.076, after the group changed at 699.743 | 699.743 | 702.050 | 27 s seated, driving at 10 m/s by 728.8, no damage |

The car at 702 is the control case. The capsules from the roof (699.743) were removed in the fall at 700.211 and made again at 702.076, while the player was already in the car's group.

What I could not see directly: the recording's bodies sample holds dynamic bodies only (`BodiesSample` in `crates/tracking-format/src/event/world.rs`), so the keyframed capsules and their contacts are absent, and the capsules' group is not logged. The F1 car's evidence is the onset at the seat-lock step, the push's direction, and its speed matching the drawn body's drop. The bike's evidence is the onset with the lean toward the bars and parts lost at the torso's height.

This is a regression since the previous take: 1d571ce7f ("Give Rico's drawn torso capsules that held objects collide with", 15 November) came after the 14 November session.

### Fix

1. In `drawn_body::step`, read `player_system_group()` every step and remake both capsules when it differs from the group they were made in. Keep the group beside each `HandBody` in `BODIES`, or reuse `lifecycle::incompatible` on the capsules' `BodySpec`. Log the group at creation and the reason at removal.
2. Do not make or keep the capsules while the player is in a vehicle sequence, which is any seat phase other than out (the seat tracker's `Entering`, `Locked`, `Shuffle`, or `Exiting`, read through `frame_shared()` as `register_head_pose.rs:42-46` does). The hand bodies are already out of the world there, and nothing the hands hold physically needs a torso to meet. Standing on a vehicle's roof keeps them, and with step 1 they are in the vehicle's group there.
3. Add a test of the pure decision ("remake when the group differs") beside `incompatible`'s.

Alternatives considered:

- A layer that props meet but vehicles do not. Rejected: no such row is documented in the layer table, and `WEAPONS` is what lets a held prop meet the torso.
- Dynamic capsules. Rejected: held objects would push them, which the module's design rules out.
- Capping the capsules' drive speed. Rejected: a slow keyframed overlap still pushes the vehicle all the way out.

## Rico sits on top of the F1 car (476.5)

### What happened

- From 469 to 474.5 Rico stood on the F1 car.
- He stepped back, jumped at 475.13, and the Y press (`ENTER_VEHICLE`) was injected in the air at 475.31.
- He landed on the car at 475.46, and `S_ENTER_DRIVER_NO_DOOR_VEHICLE` ran from 475.66 to 476.49.
- `S_ENTERED_DRIVER_NO_DOOR_VEHICLE` followed, then `S_IDLE_DRIVER_VEHICLE` at 476.554.

The clip's own pose (the `PreIk` stage) is a proper vault, measured above the root:

| `t` | Hips | Head |
|---|---|---|
| 475.52 | 0.72 m | |
| 475.98 | 1.28 m (over the side) | |
| 476.44 | 0.22 m (in the tub) | 0.70 m |

The posed body (`Final`) ignored the clip. The hips stayed at 0.88 to 0.94 m and the head at 1.42 to 1.49 m above the root throughout, with the feet up on the nose. That is Rico sitting upright on top of the car, which is what the frames at 476.0 to 476.55 show. At 476.621 the seat case handed the body back, and it dropped 0.64 m into the seat by 476.744.

The other signals during the entry:

- The controller state's mode stayed `on_foot` until 476.70, although the seat tracker read `entering` from 475.73.
- The procedural case went "jump" (475.128), then "a fall past the jump's grace" (476.089), then "seated in a vehicle" (476.621).
- The IK body logged "takes the airborne body: the estimate is fresh (jump)" at 475.128 and stood down only at 476.621.

### Root cause

The mode detection's vehicle rule uses `Character::IsInVehicleAttachState` (`crates/jc3vr-body/src/controllers/mode.rs:458`). The no-door entry is not one of its states. The seat tables list it as an entry (`crates/jc3vr-body/src/controllers/roomscale/seat.rs:230`, `:236`), and their header notes that "several entry and exit paths are in neither set". So the procedural classifier went through these steps:

- `CharacterState::vehicle` was false (`crates/jc3vr-body/src/controllers/body/procedural/state.rs:127`).
- The jump flag, then the flight flag, held (`state.rs:162`, `:159`), so `classify` returned `Jump`, then `Flight` (`authority.rs:286`).
- With the torso's target at 1, the IK body took its airborne state (`crates/jc3vr-body/src/controllers/body/ik_body/gate.rs:751`). That state seeds the pelvis and legs from the player's estimated body, which was standing in the room.
- The procedural torso followed the tracked head at weight 1.

So the mod posed Rico standing up out of the clip. When an entry or exit is classified as the vehicle case, as at the bike's exits (669.436, 685.249), the torso's weight is 0 and the IK body stands down, so the clip plays.

### Fix

Make `CharacterState::vehicle` true while the roomscale seat tracker's phase is anything but out. Read it through `frame_shared()` and require it to be fresh, as the head pose's `vehicle_transition` does (`crates/jc3vr-gameplay/src/controllers/register_head_pose.rs:42-46`). An entry or exit that the attach predicate misses then becomes the vehicle case: the torso's weight goes to 0, the IK body stands down, and the clip plays. Test: the classifier with the attach predicate false and the seat phase `Entering` returns `Case::Vehicle`.

The fuller fix also gives the mode detection's rule 3 the seat phase (`mode.rs:458`, with `VehicleClass::Unknown` until the attach predicates resolve). The action set would then switch at the entry as well, and the change would cover `S_ENTER_STUNT_TO_DRIVER_SIDE_VEHICLE`, which at 700.2 also read as "a fall past the jump's grace". The classifier change is smaller and fixes what was seen; the mode change removes the cause.

With the first section's fix, the drop into the seat at the seat lock can no longer ram the car. With this one, there is no drop.

## The bike's alignment overshoots (665–669, 671–675)

### What happened

Rico hijacked the same bike twice. The bike faced −117 degrees the first time and −109 degrees the second time.

| `t` | Body | Cockpit forward | Head | Head minus cockpit |
|---|---|---|---|---|
| 664.02 (on foot) | 74 | 69 | 81 | 12 |
| 664.52 | −141 | 70 | 109 | 39 |
| 664.78 (step) | −117 | 100 | 151 | 51 |
| 665.28 (step, seat locked) | −117 | 130 | −164 | 66 |
| 666.04 | −116 | 160 | −117 | 83 |
| 666.30 (step) | −116 | −170 | −87 | 83 |
| 667.31 (last step, 24 degrees) | −116 | −116 | −72 | 44 |
| 669.08 | −116 | −116 | −69 | 47 |
| 671.62 (on foot) | 172 | 124 | 166 | 42 |
| 672.39 (step, seat locked) | −109 | 154 | −154 | 52 |
| 672.90 (step) | −108 | −176 | −120 | 56 |
| 673.40 (step) | −108 | −145 | −90 | 56 |
| 673.91 (step) | −108 | −115 | −64 | 51 |
| 674.42 (last step) | −108 | −108 | −62 | 46 |

In the first entry (`S_ENTER_KICK_OFF_LEFT_MOTORBIKE` from 664.095), the clip turned the body 169 degrees by 664.78 while the view held. The player, looking for the bike, turned physically by up to 83 degrees in the cockpit. The view then stepped 30 degrees every 0.5 s, six times, to the body's heading. Each step was added on top of the player's own turn, so the head reached the bike's forward at 666.04 and ended 47 degrees beyond it.

In the second entry (`S_ENTER_DRIVER_LEFT_MOTORBIKE` from 671.669), the player's torso was already 48 degrees left of the cockpit's forward on foot, because the body follows the torso. The bike faced 85 degrees left of the head. The steps turned the cockpit 128 degrees, onto the body. That is 48 degrees more than the head needed, so the head crossed the bike's forward at the third step and ended 46 degrees past it, to its left: "each step takes me further away". From 675.2 to 675.9 the player turned 70 degrees right physically to compensate.

Neither entry logged "re-basing the cockpit's yaw at the seat lock". The F1 car did (476.583, 2.5 degrees), and so did the car at 701.995 (−1.8 degrees). The frames' recenter lists hold no follow bank between 660 and 690.

### Root cause

- The steps (`crates/jc3vr-view/src/headpose/follow.rs:183-231`; the design is at `:21-29`) step the cockpit's forward until it is within `step_settled_rad` (0.05 rad) of the body's heading (`data/view/view.toml:18-26`). They take no account of where the player faces in the cockpit. On foot the body follows the torso, so the cockpit's forward is off the torso by the follow offset, and during a held entry the player turns to find the vehicle. Both offsets survive the steps.
- Removing that offset is the job of the seat lock's yaw re-base (`crates/jc3vr-view/src/vr/recenter.rs:254-310`). It turns the baseline by the head's heading at the latest follow bank, which `service_follow_bank` records at `recenter.rs:225`. Since 5b6cd60f it waits for the steps to settle and expects their bank. A bank happens only when `pending_bank` finds a frozen offset above `BANK_MIN_RAD` (`crates/jc3vr-view/src/headpose/xr.rs:356-363`, `:381`).
- After the clip, the steps ride the body's turn (`follow.rs:198`). The last step therefore lands exactly on the body, and the frozen offset at the settle (`follow.rs:149`) is zero. That means no bank, no `LAST_BANK`, and no re-base (`recenter.rs:258-275`).
- When the last step lands while the clip still runs, as for the F1 car at 476.25, the body's drift leaves a small offset, and the bank and the re-base happen. Hijacks and most motorcycle entries step past their clips, and lose the re-base every time.

This regresses the 14 November analysis's "the seat lock's yaw re-base is spread over about a second", which that README lists as fixed. 5b6cd60f ("seat-lock after the steps", 15 November) introduced the gap.

### Fix

1. Step toward the player's facing. The steps' target is the body's heading minus the player's heading in the cockpit: the torso estimate's (`FollowSettings::torso`) when there is one, otherwise the head's yaw, read at each step. The steps settle within a few degrees of that target, which needs a new settled band in `data/view/view.toml`, since a head is never still. The steps then end with the player facing the vehicle's forward. The settle's frozen offset is the player's own, and its bank folds it into the baseline, which leaves the seat re-base nothing to do.
2. Publish the settle in any case. When the steps end, record the head's heading for the seat re-base even when the frozen offset is under `BANK_MIN_RAD`: a settle signal from `BodyFollow` that `service_follow_bank` acts on. Log a skipped re-base and its reason.

The alternative is the second change alone. Rejected as the main fix: the steps would still overshoot, and the re-base would then turn the view back about 46 degrees over a second. A smooth yaw turn of that size is what the steps exist to avoid. The second change stays as the safety net.

Tests: `follow.rs` already steps a 70 degree entry. Add a case where the player faces 45 degrees off in the cockpit and check that the steps stop with the player facing the body, and a case where a settle after the clip still records the bank.

## The flip at 632.6

### What happened

- Rico was running along a road at 5.5 m/s when an oncoming roadster hit him. The log's door table names the model at 632.570, and the frames at 632.3 to 632.62 show the car coming. `S_FULL_RAGDOLL` began at 632.604.
- At 632.634 the right hand's grip latched the car's hood. The latch gave at 632.676, and the hood was torn from the hand at 632.702.
- 25 ms into the ragdoll (632.629) the rule state changed to one the recording does not name, and the procedural case read "jump". The log has "the view's heading is released from the thrown body" at 632.673.
- Rico went over the hood. His tilt was 44 degrees at 632.668, 89 at 632.735, 145 at 632.802, and 168 at 632.869.
- As the tilt passed 90 degrees, the body's heading jumped from −106 to +51 degrees between 632.735 and 632.802. The view followed, from −91 to +108 degrees within one 67 ms sample. In the frames at 632.80 and 632.87, the view looks back up the road, then down it, with Rico lying on the hood.
- `S_FULL_RAGDOLL` began again at 633.47, and the get-up at 635.23.

The window has no stunt state, no stunt-position log line, and no seat phase other than out. This was not a stunt position.

### Root cause

Off foot, the view rides the body's heading with a frozen offset (`xr.rs:167-185`). The exception is while the body is thrown (`register_head_pose.rs:47-52`), which means the `Ragdoll`, `GettingUp`, or `Dead` case. The case reads a ragdoll from [`Character::m_CurrentMotionState`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##field-m_CurrentMotionState) being `MOTION_STATE_RAGDOLL`, or from [`StateBitFlag::SB_IN_RAGDOLL`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/state::StateBitFlag##variant-SB_IN_RAGDOLL) (`procedural/state.rs:125`). The state from 632.629 has neither, so it read as a jump.

A heading read from a body tipped past vertical reverses, because the ground projection of the body's forward axis flips. Riding that heading turned the view about 180 degrees. The 14 November fix d0402249 holds the view through the three thrown cases only.

The hood grab is not the cause. Rico had already tipped 44 degrees by 632.668, and the hood was torn away at 632.702, before the heading flipped.

### Fix

1. Hold the view's heading whenever the body's up axis is more than about 70 degrees from world up, whatever the case. Do this in `advance_body_yaw`, or fold the test into the `body_thrown` participant. The heading means nothing there. The threshold is new tuning in `data/view/view.toml`.
2. Reverse-engineering needed: identify the rule state at 632.629 (its hash is in the recording's `body_state` event) and its motion state. If it is the tumble after a vehicle impact, add it to the thrown cases, and add its name to `data/tooling/rule_state_names.toml`.

## Stepping onto the jeep (821.4–821.5)

### What happened

- Rico climbed onto a parked jeep with the hands from 818.76 to 821.42 ("mantled onto the ledge").
- At 821.450 the log has "stunt positions: the mantle took the player into the vehicle's stunt area" with `distance_m=0.34`, the distance from the feet to the nearest area.
- In that tick the character moved 1.0 m, from (8060.38, 1403.61, −2659.51) to (8061.24, 1403.31, −2659.01). He turned from −132.3 to −75.9 degrees; the jeep faced −66.
- The view rode the body and turned 56 degrees in one frame. Between the frames at 821.38 and 821.43, the roof rack swings round to straight ahead.
- From 821.48 to 821.67 the body turned back to −132.2 at 10 degrees a frame, and the view rode that turn too.
- The left stick was held forward-right through the entry. The turns at 821.78 to 822.06 and 822.39 to 822.56 come from the right stick's smooth turn.

The grapple's reel onto a car roof at 699.7 kept the heading exactly: the body stayed at −119.9 degrees through `standing on a vehicle`.

### Root cause

The roof mantle enters the stunt position through `engine::enter` (`crates/jc3vr-physical/src/controllers/physical_hands/stunt/engine.rs:164-196`, called from `stunt/mod.rs:153`). It tries two entries in turn:

1. [`Character::AutoAttachToStuntAreaOnVehicleBelow`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-AutoAttachToStuntAreaOnVehicleBelow), which keeps the heading.
2. [`Character::AutoAttachToClosestStuntAreaOnVehicle`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-AutoAttachToClosestStuntAreaOnVehicle), which turns the character and its proxy to the vehicle's orientation. From outside an area, it places the character at the node's centre (`docs/engine/gameplay/stunt-positions.md`, "Entering").

The log does not say which entry ran. The turn to within 10 degrees of the jeep's heading, and the 1.0 m move from feet that were 0.34 m outside the area, fit the second.

On a roof the view rides the body, because the yaw tick's on-foot path does not run there (`xr.rs:167`), so the game's turn reached the view. The stunting task then turned Rico back toward the body's target heading at `turn_step_deg` (10 degrees a frame, `data/locomotion/input.toml:14`), and the view rode that turn back.

### Fix

1. In `enter`, pass the feet projected onto the nearest area as the position (the nearest point [`GetNearestStuntArea_World`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/vehicle::stunt_areas##func-GetNearestStuntArea_World) finds, which `stunt_area_distance` already computes) rather than the feet themselves. The nearest entry then places Rico at the climbed point, not at the node's centre.
2. Hold the view's heading across the entry tick and the turn back, as the hold path does for a thrown body, so only the body turns. Alternatively, write the pre-entry heading back to the character after the entry. Log the entry used (`Entry::label`) and the change in heading and position.
3. The general fix: give a body standing on a vehicle the on-foot following path, with the view on the turn accumulator and the body turning under it. Then no game turn of a body on a roof reaches the view. This is the larger change, since it moves the yaw ownership of the stunt-standing case.

The first two changes are the targeted fix; the third removes the class of problem.

## The backflip on the way out of the car (731–731.9)

### What happened

The player was driving a car at about 10 m/s.

1. At 729.374 the right A, the seat's stunt-or-exit button, was pressed for 158 ms. That is under `long_press_s` (0.5 s, `data/input/controls.toml:11`), so it counted as a tap, and a tap takes the stunt position (`crates/jc3vr-gameplay/src/controllers/bindings/tables/declare.rs:266-289`). `JUMP` and `STUNT_JUMP` were injected at 729.588, and Rico climbed to the roof (`S_DRIVER_UP_TO_STUNT_AREA_VEHICLE` from 729.640). The action set changed to on foot at 729.74, where A is `JUMP` and `STUNT_JUMP` (`declare.rs:67`).
2. From 730.639 to 731.158 A was held for 0.52 s during the climb's second part, `S_DRIVER_UP_TO_STUNT_AREA_VEHICLE_P2`, which did not act on it. Rico was on the roof (`S_IDLE`) at 731.133.
3. A third press at 731.253 injected a `JUMP` at 731.295, and `S_STUNT_BACKFLIP_JUMP_EXIT_VEHICLE` began at 731.309.
4. `_DETACHED` followed at 731.576, `S_FALLING` at 732.574, and the landing at 732.800. A fourth press at 731.53 came during the flip.

Through the flip the view's heading held at −125 degrees. The camera, however, stayed within 0.03 to 0.10 m of Rico's head bone while his spine was tipped 150 to 162 degrees (731.48 to 731.76). The head was upside down, 0.4 to 0.6 m below the hips, so the view was inside the torso. In the frames at 731.4 to 731.7 the jacket and the pack fill both eyes, differently in each.

### Root cause

- The game's jump from a roof is this backflip. The engine doc names `S_STUNT_TO_JUMP_EXIT_VEHICLE` as the roof jump, but this take shows the backflip. Which of the two the graph picks, and on what condition, is not established.
- The roof was reached by a tap. If the player meant to exit, the tap-or-hold split on one button sent them to the roof instead, and the presses after it reached the roof's jump.
- Through an exit (the seat tables' exiting phase, `seat.rs:354-355`), the camera follows Rico's animated head, with no guard for an inverted body.

### Fix

1. Reverse-engineering needed: find the transitions out of the roof's stunt idle on the jump act in Rico's graph, and the conditions that pick `S_STUNT_BACKFLIP_JUMP_EXIT_VEHICLE` over `S_STUNT_TO_JUMP_EXIT_VEHICLE` (the stick's direction, the vehicle's speed, or a modifier). Under the controllers scheme, inject whatever picks the jump that does not flip. If no such exit exists, refuse the jump on a roof, so the player steps off or uses the exit, and say so in the controls summary.
2. Keep a press that began in the seat, or one made during the climb to the roof, from reaching the roof's jump. Arm A on a roof only after it has been released once while Rico stands there: an edge latch across the action-set change.
3. Whatever plays, keep the view off an inverted head. When Rico's spine tips more than about 60 degrees during a vehicle exit, keep the view's position on the root's path at the player's eye height, as the held view escapes to the root on landings, until the body is upright again.

## Questions for the reviewer

1. At 729.4 the first press of the right A lasted 158 ms. That is a tap, which climbs onto the roof; a hold exits. Did you mean to exit? If a tap is how you naturally exit, should a tap exit and a hold take the roof, or should the roof get a button of its own?
2. Should any jump off a roof that does not invert Rico (a hop forward or to the side) remain, or should A on a roof do nothing, leaving you to step off?
3. When you take a seat, would you rather the view steps so that you face the vehicle's forward from wherever you physically face, which is the proposed fix? Or would you rather the view stays put, you turn yourself, and one re-base runs at the seat lock?
4. After a hand climb onto a roof, should you stay exactly where you climbed even at the edge of the standing area, or is a small snap inward acceptable as long as the view does not turn?

## Reviewer's answers

Given on 15 December, after the questions above.

- 731 s: keep the seat's binding. The roof jump stays, since jumping off cars must still work, but without the backflip.
- Entry alignment: step the view so the player faces the vehicle's forward from wherever they face.
- After a hand climb onto a roof, a small inward snap is fine if the view does not turn.

## Logging gaps

The logs and the recording were enough to settle every item here, but two root causes rest on inference where a direct record would have settled them at once:

- **The torso capsules.** Their creation is logged without the system group, their removal is not logged, and the recording's bodies sample holds dynamic bodies only, so the keyframed capsules and their contacts never appear.
  - Log the group at creation and the reason at removal.
  - Add the mod's keyframed bodies, with their filter words, to `BodiesSample` or to a new `mod_bodies` event.
  - Warn once when a body of the mod's own is in a system group other than the player's.
- **Contacts between the mod's bodies and vehicles.** Add an event for a contact between one of the mod's bodies and a vehicle part, with the impulse, so that a ram shows as one.
- **The vehicle's health and destruction.** The controller state's `vehicle` block has no health and no velocities, and nothing in the log or the recording marks a burning or destroyed vehicle. Add the health and the velocities to the block, and log a line when the occupied vehicle starts burning or is destroyed.
- **The steps and the seat re-base.** Steps, the settle, and banks are not logged (banks reach the recording only as recenter events), and a seat re-base that does not happen is silent.
  - Log each step (target, applied, and remaining), the settle, and a skipped re-base with its reason: no bank, a bank older than the window, or one under the minimum.
  - Add the head's offset from the body to the seat-lock line.
- **The follow state.** Whether the view follows, steps, holds, or rides the body, and its offset, are not in the recording; I derived them from the view against the body. Add them to the controller state's `view` block.
- **Mode against seat.** For 1 s at 475.7 the mode read `on_foot` while the seat tracker read `entering`. A one-time warning when the seat phase is not out but the mode is not a vehicle, with the state's name, would have pointed straight at 476.5.
- **Rule-state names.** The recording names states only from the seat tables and `data/tooling/rule_state_names.toml`. The states at 475.42, 477.0, 632.629, 821.013, 821.48, and 821.68 are unnamed. Add the shipped graphs' full state-name list to the names file.
- **The stunt entry.** Log which entry ran (`Entry::label`), and the character's heading and position before and after.

Status. The mod's keyframed torso capsules are now sampled per simulation step as the `mod_bodies` event, with their collision-filter words, poses, orientations, and velocities, and the controller state's `vehicle` block carries `incapacitated` and the vehicle body's linear velocity. Contacts between the mod's bodies and vehicle parts remain parked: the contact queue and its impulse events are private to `jc3vr-physical`'s `physics::contact`, so recording them needs an additive public readout there (the recent contacts with their bodies, impulses, and the other body's owner) before a `mod_contact` event can be written in the diagnostics sampler.

## Outside this area

- Hands: at 632.634 the right hand latched the hood of the car that was hitting Rico, and drove the hood at 12.9 m/s (the `force` event at 632.659) until it was torn away 70 ms later.
- Weapons: at 821.622, just after the roof entry, the hip refused the right hand's SMG ("the animation forbids it"), and the gun dropped to the world.
- Body: the motorcycle hijack (`S_ENTER_KICK_OFF_LEFT_MOTORBIKE`) reads as "seated in a vehicle" at torso weight 1 from 664.170, so the procedural torso follows the head through the kick, not the clip.
- Body: `S_ENTER_STUNT_TO_DRIVER_SIDE_VEHICLE` (700.2) also reads as "a fall past the jump's grace": the same classification gap as at 476.5.
