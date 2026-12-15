# Stunt positions

A stunt position keeps a character on a moving vehicle outside its seats: on a car's roof, a boat's deck, or a plane's wing, or hanging from a helicopter. The character is attached through the vehicle's interaction graph, as a seated one is, and the vehicle carries it. The chief defs are [`Character`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character), [`Vehicle`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/vehicle::vehicle::Vehicle), and the `vehicle::stunt_areas` module.

## Stunt areas

A vehicle's stunt areas ([`Vehicle::m_StuntAreas`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/vehicle::vehicle::Vehicle##field-m_StuntAreas), a [`StuntAreas`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/vehicle::stunt_areas::StuntAreas)) are where a character can stand. Each [`StuntArea`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/vehicle::stunt_areas::StuntArea) is a small triangulated patch in one part's space, with its edges, which edges are valid to step off, and its centre, welded to its neighbours at shared edges. The vehicle loads them from its module data, deactivates a broken-off part's areas, and moves their vertices with the part's deformation. Each area names, by hash, a stunt-area node of the interaction graph (`CInteractionGraph::GetFirstNodeWithStuntArea`), which a character standing there occupies.

[`GetNearestStuntArea_World`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/vehicle::stunt_areas##func-GetNearestStuntArea_World) finds the area nearest a world position: one the position projects onto straight down its plane wins, otherwise the nearest point on any active area's edges. It needs the vehicle's physics body, since an area reaches the world through its part's root-space transform and the vehicle's transform at the end of the step.

A helicopter has no areas; its stunt position is a hang from the airframe, through the hang interaction of the vehicle's interaction context.

## Entering

There are three ways in, all on the game update:

1. Landing on a vehicle. The on-foot locomotion task, the stunting task, and the NPC path-follow and on-spot tasks call [`AutoAttachToStuntAreaOnVehicleBelow`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-AutoAttachToStuntAreaOnVehicleBelow) each update while the character is not attached. With the character's vehicle-below flag set and that vehicle not upside down, it projects the character onto the nearest area and, when close enough, joins the area's node as an active user there, pulled in from an edge toward the node's centre. The flag and its vehicle are unbound character fields; what sets them is not established, though the name and readers point at the proxy's ground tracking.
2. A graph script. `NGSONodes::TryAttachToClosestStuntArea` takes a vehicle, a character (the local player by default), and an optional position, and calls [`AutoAttachToClosestStuntAreaOnVehicle`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-AutoAttachToClosestStuntAreaOnVehicle). On a helicopter that runs the hang interaction's components; on another vehicle it runs the stunt interaction, enters the nearest area's node, turns the character and its proxy to the vehicle's orientation, and places it at the nearest point of the area, or at the node's centre from outside it. It fails for a helicopter without a hang interaction, a vehicle without areas, an area without a node, or a context without the stunt interaction.
3. The driver's seat and the grapple. The seat's stunt input moves the driver onto the roof (`S_DRIVER_TO_STUNT_VEHICLE`), and a reel onto a vehicle ends in a stunt position ([`GHS_REELED_STUNT`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::GrapplingHookState##variant-GHS_REELED_STUNT), after the unbound `CGrapplingHook::CheckBlockedPositionForRoofStunt` checks the roof for room). Which entry these use underneath is not established.

Both attach functions hand the character's velocity to the game (an unbound flag of the proxy's physics input state) and set the interaction user's local matrix and the move action's capsule position to the point, where the vehicle carries it from the next update.

## Holding

The interaction user's local matrix is the character's place, so the vehicle carries it rigidly, not the proxy's support or velocity. Standing, [`NStateTask_MovementStuntingTask::Update`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/input::locomotion::NStateTask_MovementStuntingTask##func-Update) moves it over the area with the stick, projecting and clamping onto the edges, stepping onto the next node across a welded edge, and inheriting the vehicle's speed. The rule system stays in the on-foot states, and the ordered-modifier variants selected by `STUNT_COMBAT_MODIFIER` and `STUNT_NONCOMBAT_MODIFIER` ([animation-graph.md, "The on-foot idle"](../character/animation-graph.md#the-on-foot-idle)) swap in the stunt idle, movement, turn, and stop clips while a vehicle carries the character or the stunt mode is forced. The shipped Rico graphs' only stunt state is the helicopter's hang (`S_IDLE_HANG_STUNT` and its aimed variants); `S_IDLE_STUNT`, its fire variants, and `S_STUNT_FWD/RIGHT/LEFT/BWD` appear in the engine's checks but not in the shipped graphs. A stunt traversal is the vehicle's animation.

## The predicates

| Predicate | Reads |
| --- | --- |
| [`IsInStuntPosition`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-IsInStuntPosition) | attached to a vehicle, and in `S_IDLE_HANG_STUNT`, on a stunt-area node, or upside down on the grapple |
| [`IsInStuntArea`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-IsInStuntArea) | attached to a vehicle, on a stunt-area node |
| [`IsStuntHanging`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-IsStuntHanging) | the attached vehicle is a [`Helicopter`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/vehicle::vehicle::Helicopter) and the rule system is in a stunt idle, which on a helicopter is the hang |
| [`IsStuntTraversing`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-IsStuntTraversing) | one of the four stunt traversal states |

None is a vehicle attach state ([`IsInVehicleAttachState`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##func-IsInVehicleAttachState) lists only the riding, entry, exit, seat-switch, and mounted-gun states). All walk the rule system or the interaction graph, so they are read on the game update thread.

## Leaving

A character leaves through the rule system: the jump from the roof (the backflip exit `S_STUNT_BACKFLIP_JUMP_EXIT_VEHICLE` when the vehicle's ground-relative speed at the character, the character's stillness and its facing select it, and the non-inverting target-relative `S_STUNT_JUMP_*` states otherwise), the move into the driver's seat (`S_STUNT_TO_DRIVER_VEHICLE`), a stunt traversal off a valid edge, a hit reaction that throws it off ([`m_HitReaction_StuntFallOffImpactWeight`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::Character##field-m_HitReaction_StuntFallOffImpactWeight), whose reader is not established), or the automatic exit while [`m_IsStuntAutoExitEnabled`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::AbilityFlags##flag-m_IsStuntAutoExitEnabled) is set (`CIsStuntAutoExitEnabledCondition`).

The helicopter's hang, `S_IDLE_HANG_STUNT` in Rico's base graph ([animation-graph.md](../character/animation-graph.md)), is left through the grapple's acts, not the on-foot jump: `ACT_GRPL_JUMP_AWAY_0`, `_120L`, and `_120R` lead to the upside-down jump-aways, and `ACT_GRPL_RELEASE` and `ACT_GRPL_FORCE_RELEASE` to the upside-down release into a fall, whose free-fall branch is gated on a segment that never plays. `C_FORCE_RELEASE_HEIGHTOVERGROUND` forces the same release on `ACT_UPDATE`. `ACT_ENTER_VEHICLE` takes the hang to the driver's side of a helicopter not locked for the player and without authority passengers (`C_CURRENT_GRAPH_HAS_AUTHORITY_PASSENGERS` false). The hang's other transitions are the upside-down grapple and tether fires, grenade throws, rotations (barred while the planted explosive is wielded), and the planted explosive's draw.

## Unverified

- What sets the vehicle-below flag, and whether a proxy standing on a moving vehicle's body sets it.
- Which input queues the hang's jump-away and release acts, and whether the hang has an entry of its own from a grab rather than the interaction's components.
- Where on a helicopter the hang interaction places the character: it takes no position, so the hang is likely at a fixed point of the airframe.
