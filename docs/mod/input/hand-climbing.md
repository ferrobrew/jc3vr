# Hand climbing

An empty hand whose body touches the static world, or a large enough moving body, grips it, and while it grips the player's body moves against the hand's motion: pulling down lifts the body, and with both hands the body follows their average. Letting go keeps the climbing speed, so a hard pull flings the player up and over, near the top of a gripped ledge the mantle carries the body over, and a jump with only a wall in hand pushes off it.

The code is `crates/jc3vr-physical/src/controllers/physical_hands/climb/`, tuned in the `climb` section of `climb.toml`; it needs the hand bodies ([physical-hands.md](physical-hands.md#hand-bodies)). The engine side is in [root-motion-and-proxy.md, "The proxy's support and the fall"](../../engine/character/root-motion-and-proxy.md#the-proxys-support-and-the-fall).

## Gripping

The palms' tick casts the pickup's reach rays ([physical-hands.md](physical-hands.md#picking-things-up)) from each driven hand's body and keeps the nearest climbable hit: a static body ([`hknpBody::IS_STATIC`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::hknpBody)), a keyframed one such as a moving platform, or a dynamic one heavy enough, such as a vehicle or a helicopter's skids; never a character. A vehicle or another heavy moving body is reached a little further than the static world (`climb.vehicle_reach_m` against `climb.reach_m`), since a vehicle's tyres, steps, and rails can stand proud of the shapes the rays meet: a hand lying on a haul truck's tyre found the truck's body 11 to 14 cm behind the palm's centre, past the world's reach. The reach is offered to the grip as a fallback (`GrabVolume::Climb`, [grip.md](grip.md)) that every other target beats, so a grip near a crate on a ledge takes the crate and one on a closed door's panel opens it; a grip on a shut side door's window frame or top edge is left to the climb ([vehicle-doors.md, "Climbing a vehicle by its doors"](vehicle-doors.md#climbing-a-vehicle-by-its-doors)). The next physics step takes the grip and pins the hand's body where it is, so the rendered hand stays on the wall while the controller moves. The cues are `Event::ClimbGrip`, `Event::ClimbRelease`, `Event::ClimbFling`, and `Sustain::ClimbStrain` ([haptics.md](haptics.md)).

## Climbing

The palms' tick publishes each palm in the rig: its tracking-space place turned by the body's facing and scaled to world metres, but not carried by the head's world position. Each gripping hand wants the body where it was at the grip, moved back by how far the palm has moved in the rig since, and the hands' targets are averaged. The target depends only on the controllers, because a palm composed from the head, smoothed and a tick late, would chase the body it moves and overshoot. A rig jump ([physics-substrate.md, "The rig's jumps"](../body/physics-substrate.md#the-rigs-jumps)) re-takes the grips from where the body is.

The step gives the proxy the velocity that closes a share of the gap, capped, through [`hknpCharacterRigidBody::setLinearVelocity`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::hknpCharacterRigidBody##func-setLinearVelocity). The callback runs after every proxy update, so this replaces the game's velocity, gravity and stick included; collisions still apply. On a face that leans back, a lift also carries the body toward the face by the slope (`solve::slope_follow`), so Rico rises along the rock rather than away from it. A gap past the break distance, or a gripped body that is gone or no longer climbable, lets the grips go.

## Moving bodies

A grip on a moving body is held in that body's frame from the grip on ([item-pickup.md](../../engine/gameplay/item-pickup.md#a-body-in-the-havok-world)): each step carries the gripped point and the hand's pin with the body, and the velocity given adds the gripped point's own (capped), so a player hanging from a truck travels with it and climbs it as a wall. The support written names the moving body as the ground, and a release keeps the carry, so the player leaves a vehicle at its speed.

A vehicle grip stays at the actual handhold ([stunt-positions.md](stunt-positions.md)). While a grip owns locomotion, the climb refuses the game's automatic entry into a roof stunt area (`climb::native`); only a completed mantle onto the vehicle hands over to its roof stunt position.

## Keeping the game on foot

Hanging from a wall, the proxy has no support, so the game would start a fall. It decides from the proxy's support ([`PfxCharacterInstance::m_GroundInformation`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::PfxCharacterInstance##field-m_GroundInformation)), found by the proxy update before the step and read on the next tick. So while a hand grips, the step writes the proxy as supported, level, on the gripped body ([`m_GroundBodyId`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::PfxCharacterInstance##field-m_GroundBodyId)). Every reader until the next proxy update (the ground-contact condition, the fall bookkeeping, the ground raycasts) sees a standing character, so the hands keep acting, the root-fixed view stays anchored ([locomotion.md](../body/locomotion.md#the-steady-view)), and nothing lands when the climb ends; the write never outlives the grip by more than a tick. Which conditions Rico's state machine uses to start a fall is not established from the data, so the log warns if the game ever leaves on foot on the ground while a hand grips.

## The jump and the move stick

While the climb holds Rico (`climb::climbing`: a hand grips, and the game does not hold him in a stunt position), the bindings hold the jump and the move stick back from the game (`Bindings::set_climbing`, in `crates/jc3vr-gameplay/src/controllers/bindings/tables/`). The step already replaces the stick's walk in the proxy's velocity, but the game's state machine still read both: on the 18 December take, six jump presses with the stick held forward at a roof's edge started `S_JUMP_0`, `S_LAND_RUN_0`, and `S_MOVE_NON_COMBAT` under the climb, and the body stopped following the hands for 3.4 s.

- **The jump** goes to the climb instead, on foot and in a fall alike, so it opens no parachute either. Its press starts the mantle when a hand grips a ledge's top ("Letting go and mantling", below), and pushes off the wall when only a wall's face is in hand ("Pushing off a wall", below). Otherwise, hanging too far below a gripped top, from a top with no ground past it, or with nothing in hand that faces sideways, the press is spent and logged with the reason.

  A player who stands and has no mantle to take gets the game's own jump: a palm resting on a wall, a table, or a railing over a drop does not take the jump away. Each step publishes who a jump would go to (`climb::jump_route`), the bindings leave a fresh press to the game where it is the game's (`ClimbHold::jump_is_games`), and the hands let go for it. A jump held back stays so until its button is released, so a press on the wall does not jump or open the parachute once the mantle lands, the push falls, or the hands let go; a fresh press after the climb jumps. The grapple line's lock does not see a jump the climb takes. A helicopter's skid (`vehicles::rail`) lets go for one that carries the body off the airframe, a push or a mantle: holding on, it would draw the body back to the skid on the step after the hands let go.
- **The move stick** reads at rest, so neither the walk nor the run starts. The climb gives the stick no use of its own, and the rig does not step while a hand grips. It reaches the game again the tick the climb ends, so a player holding it forward walks on over a ledge the mantle carried him onto, and the stick reaches the fall a push off a wall starts. The turn stick still turns.

The bindings log when the climb starts and stops holding them back, each jump pressed under it, the first push of the stick in each climb, and the release of a jump held back past the climb's end.

## Letting go and mantling

When the last grip opens, the proxy keeps the smoothed carried velocity plus a share of the relative one, capped; a grip that ends any other way does not fling. The game may take the velocity back before its air handling starts, so for a moment after release the step keeps applying the fling as a throw under gravity, until the proxy finds support or a hand grips again.

A gripped surface facing up is a ledge's top, unless the player stands when gripping and it is near the feet (a floor or a table is never a ledge). Whether he stands is the support the proxy's own update found for the step, for a second hand's grip as for the first's: the update finds it afresh from the body's contacts, over whatever support the climb wrote for the last ([root-motion-and-proxy.md, "When the support is found and when it is read"](../../engine/character/root-motion-and-proxy.md#when-the-support-is-found-and-when-it-is-read)). The grip's log line says whether it counted as a ledge, whether the player stood, and how far its top is above the feet.

The mantle takes over from the highest ledge gripped in any of three ways:

- **Pulling up.** The feet come within `climb.mantle_start_m` of the top (about Rico's hip, where a push-up on straight arms puts the edge) while the hands pull the body up steadily.
- **Pulling over.** The feet are within `climb.mantle_pull_start_m` of the top (the chest at the edge), and the hands on the top draw back toward the body by `climb.mantle_pull_m`, measured in the rig along the way over the ledge (`solve::pull_over`). A climber on a roof's edge pushes down and brings the arms in to pull himself over; the climb alone cannot follow that, since the drawn-back palms ask for the body beyond the wall, which holds it back.
- **Jumping.** The player presses jump while the feet are within `climb.mantle_jump_start_m` of the top (`jump::climb_jump`), as low as a hang at full stretch, where the arms alone cannot help him. It needs neither the pull nor the rise, and the feet may still stand where the climb started, since the press is deliberate and a floor or a low table gripped while standing is never a ledge; standing at a chest-high wall with a hand on its top, a jump vaults onto it. On the 18 December take's roof the feet hung 0.95 to 1.01 m below the top while the jump was pressed, within reach of this start.

Every way needs ground past the edge (`engine::ground_past`): a ray down past the top, where the mantle lets the feet down or where it ends, must meet something from `climb.mantle_ground_rise_m` above the top to `climb.mantle_ground_drop_m` below it. A balcony's floor behind its railing counts, and the drop on the far side of a thin railing does not, so the mantle never carries Rico over into it.

The mantle lifts the feet clear of the grip, carries the body over, and lets it down, releasing every grip once the proxy stands on the ledge, still on foot, so no landing plays. Standing counts only once the feet are past the top along the way over by `climb.mantle_land_past_m` (`Mantle::landed`): beside the wall, the proxy's capsule can rest on the edge's corner level with the top, and a mantle let go there drops the body back down the wall, as one did on the 18 December take. The mantle's start line says which way it started, with the feet's depth below the top, the rise, and the pull, and its landing line how far past the edge the feet stood. A jump that started no mantle and pushed off no wall logs why and how far below the top the feet were.

From a full hang the mantle rises a little over 2 m at `climb.mantle_speed_mps` and takes about a second and a half in all. A body that makes no headway for `climb.mantle_stall_steps` steps, under a lintel or a roof's overhang, gives up (`hand climbing: the mantle could get no further; the hands hold on`): the hands hold on, and hold the body from where it got to.

## Pushing off a wall

A jump pressed with no ledge's top in hand but a wall's face is a deliberate escape from a climb that leads nowhere: the hands let go and Rico springs off the wall (`jump::push_off`). A face is a gripped surface whose normal's level share is at least `climb.min_face_level`, the test the slope follow uses. The push leaves level and straight out along the gripped faces' normal at `climb.push_off_out_mps`, and up at `climb.push_off_up_mps`. With two faces in hand it leaves along the mean of their level directions, so two hands in an inside corner push out along the diagonal. A moving body's face is turned with the body since the hand took hold, and the body's motion is added, as a release keeps it.

Neither the stick nor the head bends the push. While Rico climbs, the head looks at the wall and the hands, so its heading says little about where to go, and a push that does not bend leaves the same wall the same way every time. The stick is held back only while the climb holds Rico: it reaches the game the tick the hands let go, so it steers whatever follows through the game's own fall, parachute, and wingsuit.

The push takes the climb's own release path. The step writes the velocity to the proxy, lets every grip go, and keeps it as a fling's throw under gravity for `climb.fling_carry_s` or until the proxy stands. The game's fall begins from that velocity, and its parachute, wingsuit, and grapple follow as from any fall. The press that pushed stays held back from the game until its button is released ("The jump and the move stick", above), so it neither jumps nor opens the parachute; a fresh press in the fall opens it. The hands pulse as for a fling, scaled by the push's speed.

A ledge's top in hand decides instead. The press asks to go up and over it, so it mantles or does nothing, and never pushes off, even with the other hand on a wall. Hanging further than `climb.mantle_jump_start_m` below the top, or from a top with no ground past it, the press does nothing rather than throw Rico off the ledge he is climbing; letting go is the escape there. Two faces that face opposite ways, as in a chimney, give no way off, and with only an underside in hand the press does nothing.

The push logs `hand climbing: a jump pushed off the wall` with the velocity, the push relative to the wall, the carried motion, and the feet. The switch is `controllers.physical_hands.climb_push_off` (the debug UI's Physical hands feature, `Jump pushes off a climbed wall`, on by default); off, a jump with only a wall in hand does nothing. The climb readout counts the pushes and shows the last one's speed.

## The body

Climbing is a case of its own in the procedural torso's hand-over table ([procedural-body.md](../body/procedural-body.md#the-hand-over-table)): the torso stays procedural on the animation's hips, the IK takes the legs, each foot bracing on the face or hanging ([ik-body.md](../body/ik-body.md#feet-on-the-face)), and the arms reach the pinned hands. The rig does not step while a hand grips ([rig.md, "Who moves the root"](../body/rig.md#who-moves-the-root)). A climb that ends in the air hands over to the game's own fall.

## Releases and threading

Every grip lets go on a teleport, when the palms' tick or the hand input goes stale (the hands stand down: a drawn gun, a vehicle, a lost controller), without a proxy, and when the body could not follow; one hand's grip survives a brief flicker of its body. The game's pause stops the steps and the palms' tick alike, so a grip holds through it. Grips are taken and ended, and the player moved, only in the hand bodies' pre-simulation callback after the proxy updates ([threading.md](../threading.md)), under the climb's own leaf lock, never the hand bodies'.

## Outstanding checks

- That writing the support keeps Rico out of every falling state, and nothing reacts oddly to a character standing on a wall.
- Whether the game keeps a fling's horizontal part without the carried throw.
- Whether walls and ledges are static rather than keyframed, and whether the mantle clears real ledges.
- Whether the ray past the edge meets the ground behind real ledges, balconies, and vehicle roofs, and whether a jump from a full hang clears a real roof's overhang.
- Whether pulling over a roof's edge starts the mantle at the depth and pull players reach for, and whether a jump with a hand on the top mantles from where players press it.
- That with the jump and the move stick held back, no jump, walk, or run state starts under a climb, and nothing else a player reaches for on the wall needs the stick.
- Whether a push off a wall clears it far enough and reads as a deliberate leap, and whether the game's fall keeps the push's speed through its first steps without the air physics' carry.
- Whether a vehicle's tyre is out of the reach's rays because it is drawn proud of its collision or because its collision is on a layer the rays do not see.
- Whether the game accepts a fast-moving support, and whether the climb's pull shoves a light vehicle.
