# Breaking glass

Intact glass stops a free hand as a wall does, with a touch's buzz. A palm or a held gun that strikes a window fast enough cracks it the way a bullet does, from outside a car or inside it, and a hard enough strike, or enough damage, brings the pane down, so breaking glass is a deliberate punch rather than something a reach does. The code is `crates/jc3vr-physical/src/controllers/glass/` and `crates/jc3vr-physical/src/controllers/physical_hands/glass_stop.rs`, tuned in `glass.toml`; the engine side is in [window-glass.md](../../engine/rendering/window-glass.md).

## Why the hands need help

Window glass does not collide with the hand bodies or a held gun, so without help a hand goes straight through a car window. Bullets crack it because its shapes answer ray queries with the glass material ([`EGameMaterialId_Glass`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::GameMaterialId##variant-EGameMaterialId_Glass)) and the bullet's handler ([`Bullet::OnBulletHitGlass`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::weapon::Bullet##func-OnBulletHitGlass)) adds damage there. So strikes are found the bullet's way, with a ray, and damage the glass through the bullet's own path, so a punched crack looks like a shot one.

## The glass stops the hand

Each palms' tick ([physical-hands.md](physical-hands.md#probes)) casts each free palm's probe points against intact glass, as the solid probes are cast against the world: from where each point was last in front of a pane to where it is now, with a second cast from the shoulder to forgive a stale start (`glass_stop::GlassStop`). The casts step past panes brought down, and only glass hits count, so a solid surface is left to the solid probes and the hand bodies. A palm that crossed a pane is held at it: a probed hand is drawn there, and a hand body's goal is kept on the pane's near side (`glass_stop::GlassBoundary`, applied in the hand bodies' step and carried with the player), so the hand slides along the glass rather than through it. Meeting the glass plays a palm touch, `Event::PalmTouch` scaled by how fast the hand came into it, and the touch's impact sound against glass, and logs `palms: intact glass stopped the palm` with the impact speed. A pane that comes down stops nothing from the next tick. A hand that holds something is not stopped.

### In a seat

A free hand in a vehicle's seat is stopped the same way, by the vehicle's own windows and the world's alike (`seated.rs`), so a reach from the seat meets the windshield, a side window, or a canopy rather than passing through it. The seated path has no hand bodies, so the hand is only drawn at the pane, the deeper of that and a press on a door panel. Meeting the glass plays the palm touch and the impact sound and logs the same line, but gives the pane no push, since the glass is the vehicle's that carries the player.

A seated hand's probes are cast in the cockpit frame (`GlassStop::step_in_cockpit`), which the vehicle carries. Each point's last place in front of a pane stays where it was in the vehicle, and only the casts themselves are placed in the world through the tick's cockpit transform. Remembered in the world, a point in a moving vehicle would be cast from where the vehicle was a tick ago, through its own glass. A hand reached out of an open or broken window then stays out as it moves along the outside of the vehicle, even where the line from the shoulder crosses an intact pane, and a hand outside comes back in through intact glass, since the shoulder sees it from inside.

What already works through a missing pane keeps working: a window with no glass, or one brought down, stops nothing, and the casts step past hidden panes. The seat's controls lie inside the glass, and a hand that holds something (a door, a gun, a control) is not probed. The door press reads the palm as the controller holds it, before the glass holds the drawn hand, so it pushes a door as before, and window glass never acquires a door ([vehicle-doors.md](vehicle-doors.md#seated-doors-and-palm-pressure)). A punch from the seat strikes as before, since the strike's sweep does not read the drawn hand the glass holds either; as on foot, a swing from a palm already held at the glass is the hand coming back out, not a strike.

The switch is `controllers.glass.stops_hands` (the debug UI's `Intact glass stops the hands`, on by default).

## Strikes

Each tick has up to four strikers (`strike::Striker`): each empty palm and each held gun's muzzle (measured for a long gun, a fixed reach ahead of the hand for a pistol). A striker's point is kept in the cockpit frame, and a fast enough move between two close ticks is swept as a ray from where it was to where it is, slightly past, both ends placed through this tick's cockpit transform, so in a moving car the sweep is against the car's own glass, not the road covered. A hand resting on or pushed slowly through a window sweeps nothing. The ray is cast as a bullet's ([`PhysicsSystem::QUERY_LAYER`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::PhysicsSystem), the aim's filter), without passing the player's own vehicle, whose windows a hand inside it strikes, and counts only glass hits.

The sweep follows the striker as the hand's composition places it, but a strike lands no faster than the player's own controller moved the striker (`strike::strike_speed`): the runtime's reported velocity of the grip, with its turn at the striker's offset (`strike::point_speed`), and none for a pose the runtime only inferred. On the 18 December take a reach for the jet's canopy carried the drawn palm 7.5 cm in one tick while the controller crept at 0.3 m/s, and the sweep read a 5.8 m/s strike and cracked the pane. A sweep that met glass but whose own swing was too slow logs `glass: a sweep met glass, but the player's own swing was too slow to strike it`, with both speeds. A swing that starts from a palm the glass held is the hand coming back out of the pane, not a strike, and does not count. The slowest strike, `strike.min_speed_mps`, is a deliberate punch, faster than a reach.

The panes a hit names are found as the bullet finds them ([`GetModelInstancesHit`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/physics::GetModelInstancesHit), [`ModelCollection::GetIntersectingDecalModels`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelCollection##func-GetIntersectingDecalModels)), and each takes a damage point through [`MetaWindow::AddWindowDamagePoint`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::window_damage::MetaWindow##func-AddWindowDamagePoint), growing with the swing's speed (`strike::hit_damage`), so light strikes build up as shots do. A striker that hit glass waits a moment, so one swing strikes a pane once.

## Bringing a pane down

The game has no broken-window state: the shader only draws cracks, and nothing hides a pane ([window-glass.md, "What the shader draws"](../../engine/rendering/window-glass.md#what-the-shader-draws)). So the mod hides the pane's model instance ([`ModelInstanceManager::HideModelInstance`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelInstanceManager##func-HideModelInstance)) after one fast enough strike or once its damage reaches a total. A pane's damage is its damage points, each counted up to full as the shader draws it (so shots count), plus what strikes added to points already full, since the game stops adding to a full point and blows on one spot would otherwise never bring it down (`strike::accumulate`). Hiding takes the whole model with it, so a pane is hidden only when its model draws nothing but window blocks; otherwise it stays cracked and the log says why. Nothing on the mod's side shows a hidden pane again, and the sweep steps past hidden panes along the same ray to reach an intact one farther on.

## Bullets through a pane brought down

A hidden pane keeps its glass shapes, so a bullet would still crack it and stop unless its roll against the glass's collide factor let it through ([window-glass.md](../../engine/rendering/window-glass.md#what-a-bullet-does-at-glass)). With `controllers.glass.bullets_pass` on (the default), the bullet's hit handling is detoured (`glass::bullets`): a glass hit naming a pane the mod brought down, still hidden, is passed as the game's own penetration passes an object, the bullet moving on with that object as its ray filter's ignored object and nothing else of the hit running. World glass, which has no object to ignore, is left to the game. The handler runs on the bullets' worker threads under a lock of its own.

The physical hands' own queries step past hidden panes regardless of that switch.

## Feedback

A strike plays `Event::HandStrike` scaled by its damage, full when the pane comes down, and the player's glass melee impact, effect and sound ([impacts.md](impacts.md#impact-sounds) uses the same lookup, sound only), since the bullet's handler plays nothing of its own to reuse.

## Threading and readouts

The tick runs on the game thread at the start of the render update, beside the palms' tick: the thread and phase of the ammunition manager's deferred list ([`AmmunitionManagerHandleDeferredQueue`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::explosive::AmmunitionManagerHandleDeferredQueue)), where bullets add their window damage, because the damage list is written from the main thread while the render thread draws it. The tick adds damage directly, using the panes a hit names within the tick while their metadata is alive. The debug UI's Physical hands feature holds the `stops_hands` and `bullets_pass` switches and the glass readout (sweeps, glass hits, those too slow by the controller, strikes, panes brought down or refused, bullets passed), and the log records each crack, shatter, and refusal under `glass:`.

## Outstanding checks

- Whether the glass's stop holds a hand body without it jittering against the pane, and whether the punch threshold feels deliberate but reachable.
- Whether the cockpit frame follows a moving vehicle closely enough that a seated hand resting on its glass is drawn steadily at the pane, and whether a hand out of an open window stays out at speed.
- What moved the drawn palm 7.5 cm in one tick at the jet's canopy: the reach's limit or the arm's remap is suspected, not established.
- Whether vehicle window instances draw only glass, so they can be hidden.
- Whether anything in the game shows a hidden pane again.
