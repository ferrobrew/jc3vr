# The physics substrate

The hands, the weapons, the grapple, and the vehicle handling reach the physics world through one layer, `jc3vr_body::controllers::physics`. Every helper fails with one error, `PhysicsError`, whose message starts `physics:`.

- `bodies` reads a dynamic body's pose, velocities, and mass after checking that it still belongs to the object it was taken from, sets its velocities (`drive`), and applies impulses (`shove`, and `push` for a body a ray hit this tick). The writes go through [`hknpWorld::applyBodyImpulseAt`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::hknpWorld##func-applyBodyImpulseAt) and [`hknpWorld::setBodyVelocity`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::hknpWorld##func-setBodyVelocity) in game-space points.
- `proxy` reads and drives the local player's proxy body; `hold` writes it as supported on a moving body, which is how the vehicle rail carries Rico on a helicopter's skid.
- `vehicles` finds the vehicle behind a hit object or body, including a loosened part's.
- `scan` walks the dynamic bodies by their broad-phase boxes, all at once or a slice per step.

## The rig's jumps

A snap turn, a hard view step through a vehicle's entry or exit ([rig.md](rig.md#the-body-turning-under-the-view)), a recenter, and a follow bank move every palm in the rig at once without the hands moving. The mod makes all four, so each is counted rather than inferred: `headpose::xr::rig_turn_count` counts one-tick turns of the body frame and `vr::rebase_count` counts re-bases of the cockpit frame. `rig::RigWatch` reports, per reader, `Rebase`, `Turn`, `Unannounced` (the facing turned past `rig.unannounced_turn_rad` with no event: a respawn, cutscene, or teleport), or `Settling` for the tick after one of the mod's events, which covers a reader on another thread taking the new count with the old facing. The threshold is a quarter turn per tick, wider than any smooth turn.

The hand bodies, the climb, and the grapple's pump restart their motion on any jump. For release velocities, a re-base or unannounced turn cuts the hand history, while a turn or its settling tick only turns the body frame.

## The wanted velocity

The engine moves the proxy by the wanted velocity its movement task writes each simulation tick. The mod's writers are `wanted::Contributor`s applied through one `wanted::Composition` in a fixed order, each reading the velocity the previous one left:

1. Before the world update: the vehicle rail's entry or step-off, and the grapple lock's release. The movement task carries these into its tick. The release's handback is not among them: the reel's cancel leaves a motion state whose input the character's pre-physics pass rewrites, so the handback gives the proxy body its velocity after that pass ([grapple.md, "The lock"](../grapple/grapple.md#the-lock)).
2. In the character's update, exactly one movement task runs. On foot, the locomotion post-call composes the stick's velocity ([locomotion.md](locomotion.md)), adds the palms' push ([physical-hands.md](../input/physical-hands.md#pushing-off-surfaces)), and, while the player owns the root, adds and caps the step drive ([rig.md](rig.md#who-moves-the-root)). Swimming, the strokes add speed along the facing ([swimming.md](swimming.md#arm-strokes)). Reeling, the reel's arrival hands on the grapple lock's velocity ([grapple.md, "The lock"](../grapple/grapple.md#the-lock)).

A contributor applied out of order is a programming error and stops a debug build.

## Release velocities

Everything a hand lets go of (a prop, a ragdoll, a gun, a grenade, a C4 charge) leaves through `physics::release`, so the same swing gives the same motion.

The hand's share is the peak of the controller's history since the hand took the item (`jc3vr_input::motion::release_velocity`), carried rigidly to the released point (a prop's centre of mass, a gun's world point, a grenade's centre); the spin is the hand's angular velocity. The point's lever on the grip is measured from the history's reading nearest the point within `release.lever_window_s` of the newest, the reading that held it (`estimate::lever_reference`). The point is read a few frames before the newest reading, and measured from the newest the lever took in the hand's travel since: an arm trailing the hand by 0.16 to 0.37 m, on which the wrist's turn tilted the 18 December take's forward throws 45 degrees or more, a 20-degree swing at 431.4 leaving at 77.5 degrees.

The player's own movement, sampled once per input tick by `release::sample`, is added: the character's velocity plus the rig's turn crossed with the offset to the point. Only the hand's share is capped (`release.max_hand_mps`), so a throw from a moving car keeps the car's speed; there is no cap by mass. In slow motion the hand's share per real second becomes the same motion per game second ([slow-motion.md](../input/slow-motion.md#throws)).

### Helping a throw along

A hand in VR feels no weight to throw against, and on the 18 December take the reviewer's throws peaked at 5 to 6 m/s and fell about 4 m short of what he aimed at, up to 25 degrees to the side of it. A deliberate throw is therefore helped where the release is estimated (`release::settle`), the one place every release passes through. How deliberate it is goes by the grip's own speed, not the released point's: a door's middle moves at 8 m/s round a hand that barely moves. Below `assist.from_mps` a toss, a hand-over, or a drop is left as it is, and the help grows to its full share at `assist.full_mps`. What hangs on a hinge (a door, a hatch, an articulated object) is never helped, however fast it swings: the palms' tick marks the hands that hold such a thing round its releases (`release::holding_hinged`).

How much of the help an object takes goes by its weight (`release::Load`, tuned in `release.weight`), since the help gives back what an arm would have given a real object. An arm throws a grenade far faster than a hand in VR moves with nothing in it: 10 m takes about 9 m/s at the best angle, where the take's hand reached 5 to 6, and an arm throws a grenade at two or three times that. It throws a heavy object no faster than the hand moves here. So a grenade, a charge, and anything up to `weight.light_kg` take all of it, an object from `weight.heavy_kg` none, and one between by the ratio of the weights; a gun counts as `weight.gun_kg`, and a ragdoll takes none.

The help has two parts, both by that share. The hand's share is sped up, to `assist.gain` times itself (`ThrowAssist`). Then it is bent onto the ballistic arc that reaches what the player was looking at (`release::aim`, tuned in `release.aim`), once, as it leaves: nothing curves in flight.

- **The look** is the head's from `aim.gaze_before_s` before the release. The arm coming over can tip the head up and turn it: at `t` 713.7 it rose from 15 degrees below level to 4 above in the last 0.3 s, over the target.
- **The target** is searched for with a fan of rays round the look (`aim::fan`), since the head points only near what the eyes are on: at `t` 713.7 the barrels lay 8 degrees below its axis, and at 717.3 seven above it. A target is something standing up from the ground (`aim.upright_max_normal_y`), whichever is nearest the look, nearest the way the hand threw, and least missed; the bare ground under the look's axis is the target when nothing stands near it (`aim.ground_deg`). The rays start past the hands and see through what bullets pass, and through the vehicle the player rides.
- **The arc** (`aim::reach`) is the one nearest the throw the hand made: of all the flight times, the one whose velocity differs least from the hand's. It allows for the player's own movement, and leaves the hand no faster than `aim.gain` times the grip's own speed, less for a heavier object, or `release.max_hand_mps`. A target past that is come nearer to.
- **How much** of the change is made falls off between `aim.aside_full_deg` and `aim.aside_none_deg` off the ways one could throw at the target (any elevation from straight at it to the longest lob, on its heading), and between `aim.far_full_m` and `aim.far_none_m` away. A throw to another side, straight up, or at the feet is left alone, and so is one with only open sky in the look.

The rays run on the game thread, outside the physics step: every release is taken in the input tick's game stage or the palms' tick. Each helped throw logs one line, `release: a throw was helped along`, with the hand's speed, its share before and after, the aim point, its distance, the strength, the miss, and what the search cost. The switch is `controllers.throws.aim_at_gaze` (the debug UI's Physical hands feature, `Throws reach for what you looked at`, on by default); off, only the speed is helped.

Replayed through the code with the take's hands and a rough model of the scene, the charge at 713.7 leaves at 8.3 m/s and 16 degrees up rather than 5.9 at 47 and meets the barrels it fell 3.8 m short of. What stands in the game's physics world for a target's rays to meet, and how it feels, are unverified.

### Without a throw

Without fresh rig motion a release has none: a gun drops at rest and a prop keeps its velocity. An object one hand cannot lift keeps the velocity the hold gave it. A drop that is not a throw uses a hand cap of zero. The climb's fling launches the player rather than an object, so it keeps the climb's own estimate and shares only the shaping ([hand-climbing.md](../input/hand-climbing.md)).
