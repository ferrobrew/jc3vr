# Vehicle grips and stunt positions

A grip on a vehicle or helicopter stays at the point the hand grips and carries the player through the moving climb ([hand-climbing.md](hand-climbing.md#moving-bodies)); it never enters the game's animated helicopter hang or snaps onto a roof, and the other hand stays free for a gun. The code is `crates/jc3vr-physical/src/controllers/physical_hands/climb/` and `physical_hands/stunt/`, always on under the controller scheme. The engine side is [stunt-positions.md](../../engine/gameplay/stunt-positions.md).

## Native automatic attachment

The climb writes the gripped body as the proxy's support so the player does not fall, and the game can read that as a vehicle below and call [`Character::AutoAttachToStuntAreaOnVehicleBelow`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-AutoAttachToStuntAreaOnVehicleBelow), snapping the capsule to a stunt area. A detour refuses that entry only for the local character with a fresh physical-grip proof.

The detour runs on a worker thread, so it reads only an immutable proof published by the pre-simulation step, a generation, atomic destruction stamps, and a deadline: no world or body-storage read and no climbing lock. A change of player, proxy, world, or teleport epoch advances the generation, and the destruction hook advances a body's stamp before it goes, so a stale grip can only be conservatively dropped, never kept through destruction.

## Completed roof mantle

A deliberate mantle captures the ledge's owner and follows its frame. On completion the input tick revalidates the landing, and [`Character::IsThisVehicleBelow`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-IsThisVehicleBelow) must confirm the same vehicle; a short-lived claim keeps automatic attachment from picking another vehicle first, and only the owner-checked deliberate entry bypasses the gate. The nearest-area entry passes the feet's nearest point on the area rather than the feet, so the entry sets Rico down at the climbed point (snapping inward only at an edge) instead of at the node's centre. The entry turns the body onto the vehicle's heading and the stunting task turns it back; both turns stay out of the view, because the entry captures the view's heading before it and holds it through them (`headpose::hold_view_heading`, `follow.mount_hold_s`), and the hold ends when the body returns to the heading or its time runs out. The log names the entry that ran and the heading and position change. Once attached, the game owns movement: only a fresh native not-attached observation admits climbing, hand push, or vaulting, which otherwise yield without writing a competing velocity.

## The roof jump

A jump pressed while Rico stands on a vehicle's roof takes the game's non-inverting roof jump. In Rico's base graph the on-foot states' jump act (`ACT_JUMP`) has the backflip exit `S_STUNT_BACKFLIP_JUMP_EXIT_VEHICLE` first: it is chosen when the character is not enclosed, the vehicle's ground-relative speed at the character reaches the graph's backflip-exit minimum, the character is still and faces the vehicle's velocity, and it is attached to the vehicle. The non-inverting target-relative `S_STUNT_JUMP_*` states follow for a slower vehicle and for a moving, turning, or enclosed character. Under the controller scheme the [parent-vehicle speed condition](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/animation::rule_system::GraphParentVehicleSpeedCondition##func-Evaluate) reads false while the local player stands in a stunt area, so a jump on a moving vehicle takes `S_STUNT_JUMP_*` as a parked one does; the detour logs when it declines the backflip transition.

The on-foot jump input is armed on a roof only after its button has read up while Rico stands there: a press that began in the seat or during the climb to the roof cannot jump on arrival. The log names the roof entry, the arming release, and a refused press. The seat's tap-to-roof binding is unchanged.

## Walking on a roof

Walking on a roof is meant to feel like walking on the ground. The game's stunting task moves Rico over the stunt area by the evaluated speed itself, with none of the proxy's easing ([stunt-positions.md, "Holding"](../../engine/gameplay/stunt-positions.md#holding)), so he started at full speed and stopped dead. While that task runs for the local player, the speed detour (`hooks::input::locomotion`) eases the speed at the input tuning's `roof.accel_mps2` while the stick is pushed and runs it down at `roof.decel_mps2` once it is released, until the stop clip clears the speed target and the task stands Rico still. The view holds the root there as it does on foot ([locomotion.md](../body/locomotion.md)), so the stepping clips no longer bob it. The debug UI's Game readout counts the eased ticks (`roof-ramps`).

## Release velocity

The release is the inherited point velocity (with the body's spin at the gripped point) plus the capped difference between the smoothed total and inherited velocities, so the fling cap limits only hand-generated motion and turning the fling off keeps the vehicle's motion. A changed grip set resets both filters, and destruction, stale input, or a teleport drops the grip with no fling.

## Normal helicopter hang

The game's helicopter hang holds Rico inverted under the airframe, which the player's body cannot match. A reel onto a helicopter hangs Rico upright on a line instead ([grapple.md, "The hang"](../grapple/grapple.md#the-hang)), and a helicopter seat's stunt press is the seat's exit (`jc3vr_gameplay::controllers::bindings::bail::stunt_hangs_inverted`). A script's attach ([`Character::AutoAttachToClosestStuntAreaOnVehicle`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-AutoAttachToClosestStuntAreaOnVehicle)) is left to the game, since a mission may wait on the hang; in a native hang, opening every grip requests the release.

The debug UI's Climbing feature has the `Moving climbs` and `Stunt positions` rows, and on a roof the `Roof torso` row reports the stunt clip modifiers dropped there.
