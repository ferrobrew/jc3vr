# Scripted hands

A draw, a reload, or a grip on a motorbike's handlebars used to need a headset to try. A rehearsal does it in the capture harness: a script brings the hands to things by name, squeezes, pulls triggers, and presses buttons, and the report says what the mod made of it. It shows that a chain of actions works and which cues play. It does not show how any of it looks or feels, so a rehearsed feature still goes on the headset checklist.

## Running one

`python3 -m tools.rendering rehearse [NAME|FILE ...] [session options]` launches a private session with the controllers on, stages each script, prints its timeline, and compares it with what the script expects. Without a name it runs every script in `tools/rendering/hands/scripts/`; `--list` names them. The names come before the session options. The exit code is 1 when a script did not go as expected, and each script's result is kept as JSON in the output directory.

| Script | What it does |
| --- | --- |
| `holster` | Draws a pistol from the right hip, fires twice, holsters it, draws it again, and hands it to the left hand, which fires. |
| `reload` | Fires a pistol, drops its magazine, takes a fresh one from the pouch, seats it, and fires again. |
| `hydra` | Fires the Hydra's burst of five from one short pull, pushes a new pod in by hand, and fires five more. |
| `handlebars` | Takes the seat of a motorbike and its handlebars in both hands, and turns them from stop to stop. |
| `scope` | Braces the Archangel in both hands and raises it until an eye sees the whole picture through its scope, then slides it aside until the crescent comes in. |
| `scope_arm` | Holds the Archangel out in one hand with its scope between the eyes, where each eye sees a spot of the picture, then before the right eye alone, then aside, where both see only black. |
| `ledge` | Grapples onto a hangar's wall, takes hold of the roof's edge from there, which lets go of the line, and pulls: with a hand on top of the edge, Rico climbs onto the roof. |
| `swing` | Locks the grapple's line into a swing at a viaduct's pier, and catches the pier with the free hand. |
| `footsteps` | Leans and turns until Rico steps on the spot, then walks him sideways, backward, and forward, and says when a foot the mod places lands and when a footstep is heard. |

The scripts are timed to the clock, so a machine busy with other work can fail one: a tap of the grapple button lasts only a few frames, and a frame that takes too long swallows it. Run a failed script again on its own before reading anything into it.

The player cannot be hurt in these sessions, because the script's own rockets would kill them.

## A script

A script is a TOML file with a `[stage]` table ([`stage.rs`](../../../crates/jc3vr-tooling/src/testing/stage.rs)), the ordered lines the report must hold (`expect`), and the lines it must not (`never`). Each is a part of a line. Lines of the same moment match in any order.

`[stage.hands]` has when the script begins within the settle (`start_s`), its steps, `unlimited_ammo`, for a weapon given with no rounds beyond its own, and `hold`, which leaves the hands up once the stage is over so that a visual configuration can capture them. Until the script begins, the hands rest open before the player: the bindings ignore a grip that has been closed since the controllers appeared ([controllers.md](../input/controllers.md)).

Each step has a time `at_s`, in seconds since the script began, and does one of four things:

- **Works a hand** (`hand`, "left" or "right"). `to` names a grab target, `at` gives a point from the head (metres, +X right, +Y up, and -Z ahead), and `by` is an offset from either, or on its own a move from where the hand is. `over_s` is how long the move takes. `aim_deg` turns the hand (pitch up, yaw left, and roll left). `squeeze`, `trigger`, `stick`, and `buttons` (`a`, `b`, `stick`, and `system`) hold from this step until a later one changes them.
- **Moves the head**, over `over_s`: `lean`, from where it was held as the script began, with which the hands that are not on a target go, and `look_deg`, how far up and to the left it looks.
- **Gives a weapon** (`give`, a definition's name in `data/spawn/spawn_defs.toml`), into a `hand` whose grip is closed or onto a `socket`. The weapon can take a few seconds to stream in.
- **Seats the player** (`seat`, "driver" or "passenger") in the nearest vehicle, which is usually one the stage spawned.

A grab target goes by the label the grip's log gives it (`GrabVolume::label`): "right hip socket", "reload pouch", "magazine well", "gun grip", "handlebars". A hand waits for a target that is not there yet, follows it on the way, and stays on it until the hand closes or moves on. The report says when a target never appeared.

The places are the drawn hand's. It is the controller's carried onto Rico's arms ([hands-and-aiming.md](../input/hands-and-aiming.md)), up to a hand's breadth away, and a player moves until the hand they see is there, so the script does too. While a hand holds a round for a gun, the place is the round's top, which is what has to meet the well. The body turns to follow the hands, and a drawn arm reaches no farther than Rico's. A left hand sent to the right hip stops short of it, near the left one. Nothing keeps the two scripted controllers apart, though, as their shells do in the player's hands: a hand sent to a gun the other one holds needs a `by` of about 9 cm.

## How the hands get in

The stage publishes both controllers once a frame ([`scripted.rs`](../../../crates/jc3vr-view/src/vr/input/scripted.rs)). While it does, the frame's input update reads every raw input, every semantic action, and both poses from the script rather than the runtime (`reads.rs`), as a pair of Index controllers with the default bindings and the shipped bound sources. Everything above those reads runs as it does for real controllers: the press thresholds, the published frames, the input history, the recovery, the chords, and the grips. The head stays where it was as the script began, level and facing ahead, but for the script's own moves of it, because the simulated headset sways 15 cm from side to side and Rico's body, with its holsters and pouches, would follow it out from under the hands. The sway would also give each run another gaze, and a gun is only aimed while the head looks along it. The aim pose keeps the offset from the grip that the runtime reports for real Index controllers. The joints of the fingers are absent, so the fingers curl from the inputs.

The runtime's controllers are read again when the stage ends, or after three seconds without a publication. A shorter limit let a stall of the game thread take the hands away for a frame, which puts every weapon back on the body.

The stage also closes the debug panel, which is open when a harness session starts and would keep the controls to itself.

## What the report follows

[`report.rs`](../../../crates/jc3vr-tooling/src/testing/hands/report.rs) writes a line whenever one of these changes: the mode, the body's heading, what each hand holds, its grip and what is in its reach, its gun's magazine and chamber and what holds it from firing, the round in a hand, what each eye sees through a held scope and which eye is at it, where each of the player's items is, the grapple's reel and whether a hand climbs, and how high Rico's feet are. It adds the script's steps, every one-off haptic cue, each landing of a foot the mod places, and each footstep the game is left to play ([ik-body.md, "Footfalls"](../body/ik-body.md#footfalls)). Sustained vibrations are not in it. It looks once a frame, so a state shorter than a frame can be missed.
