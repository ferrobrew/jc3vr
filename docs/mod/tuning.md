# Data files and tuning

Everything the mod ships as data lives in TOML files in the top-level `data/` directory, and every one of them behaves the same way: it is declared once in code as a typed file, loaded strictly at startup, reloaded live when it is edited, and checked against the docs of the structs that read it. The loader is `jc3vr_core::data`.

There are three kinds of file, and they differ only in where their contents come from. Tuning is the numbers that decide how the mod feels and behaves, written and changed by hand. A table is extracted from the game's own files by a script in `tools/` (the sight lines, the reload wells and guides, the door handles, the spawn definitions). A list is something the mod offers, written by hand (the spawn presets, the rule state names), and the cockpit table is measured, then adjusted by hand. The loader does not tell them apart.

None of it is the player's own data ([settings.md](settings.md)). The settings are per-user, saved by the mod, and under the configuration directory; `data/` is versioned with the code and read from the install root, so a bookmark or a setting never writes into the install. The mod writes a data file only through the one write path below, when someone asks it to: a save in the editor, or a capture in the headset.

## What is tuning

A number is tuning when changing it changes how something feels or behaves and nothing else depends on its exact value. A structural number stays in code: an array length, a bit mask, a format version, a register slot, a test fixture, anything the pyxis defs own, and the bounds a `validate` checks. A boolean or enum that is part of a tuned spec goes in the file beside its numbers; a switch that exists only to turn a feature off is not tuning, so hard-code the shipped behaviour and delete it.

## Where the files live

Files are grouped by subject, not by crate: `data/<subject>/<file>.toml`, where the directory is what someone looking for the file would try (`hands/` holds the body crate's hand placement, fingers, and grip and the physical crate's hand bodies, climbing, and glass; `vehicles/` holds the driving controls, the doors, the door handle table, and the cockpit table). A layer crate owns the files whose roots it declares and reads only its own files and those of crates below it, so a file's directory says nothing about which crate reads it.

## Declaring a file

A file is declared once with `jc3vr_core::data_file!`, which takes the path under the data root and makes a static `DataFile<T>` of the file's root type:

```rust
jc3vr_core::data_file! {
    /// The vehicles' tuning file.
    pub static VEHICLES: VehiclesTuning = "vehicles/driving.toml";
}
```

The root implements `jc3vr_core::data::Data`, whose `validate` range-checks what the types admit but the code cannot use, and rejects what is inconsistent, such as a key that repeats in a table. It has a default that accepts everything, for a file the types fully constrain. Every struct in the file derives `Deserialize` with `deny_unknown_fields` and no `default`, so a missing or misspelt key fails the load instead of being filled in silently; a key a record may leave out is an `Option`, which TOML spells by leaving the key out. A table is a root with one field holding a `Vec` of records, which TOML spells as an array of tables (`[[sight]]`). A value's meaning is documented on the Rust field, and the file mirrors that doc as a comment ([Documenting a value](#documenting-a-value)).

A pure crate shared with the offline tools (`body-rig`) takes its values as parameters, and the layer crate that runs it live owns the file; offline tools parse the repository's file at run time. Recordings do not carry data files, so `tracking-synth` replays a recording against the tuning as the repository has it now ([body/rig.md](body/rig.md#offline-evaluation)).

## Documenting a value

The Rust doc comments are the source for what a value means, and the comments in the data files copy them, so that someone tuning a file sees what each key does without opening the code. Every struct and every field a file reads has a doc, and a tool keeps the files equal to the docs.

The first paragraph of a doc, up to the first blank `///` line, is the text the file carries. Write it for a tuner or a player: plain words, one or two short sentences, saying what the value does in the game, its unit when the key's suffix does not make that obvious, and what raising it does when that is not obvious. It does not name code (no types, functions, modules, paths, or intra-doc links) and does not quote the shipped value. The one exception is the root's doc for a generated table, which says which script wrote the file. Anything a contributor needs, such as why the value is what it is or how the code uses it, goes in later paragraphs, which the files do not copy.

Each place in a file takes its comment from one doc:

- The file's header, the block above the first item, is the first paragraph of the root struct's doc, so the root's doc says what the whole file tunes ("How the grapple pulls, swings, and lets go.").
- A table's comment above its header is the doc on the field that holds it in the parent struct, or, when the field has none, the first paragraph of the table's own struct. A struct used for several tables (the three heft classes) needs a doc on each field, so each table says which it is.
- A key's comment is its field's doc. A table keyed by the variants of an enum (the haptic cues) takes each key's comment from the variant's doc.
- The records of an array of tables are the exception. The comment above the first record's header is the doc of the field that holds the array (or, when it has none, of the record's struct), and nothing inside a record carries a comment, so a list of hundreds of records is not buried in repeated comments and its generator writes only the two comments it can know. Document the record's struct and fields all the same: the check reads them, and a contributor reads them in the code.

`tools/tuning-docs` does the checking and the writing. It reads the docs from rustdoc's JSON output, ties each file to its root through the `data_file!` declarations, and walks the root's fields beside the file's tables and keys. It reports every key or table whose comment is missing or differs from the doc, every field the file lacks and every key no field reads, every struct and field without a doc, every first paragraph that names code, and every file under `data/` that no declaration names.

```
./scripts/tuning_docs.sh check
./scripts/tuning_docs.sh write
```

`check` exits nonzero on any problem and is part of the standard verification (the list in `CONTRIBUTING.md` and the CI workflow). `write` regenerates the comments from the docs and leaves the values and the key order alone, so fixing drift is editing the doc and running it; a missing doc is reported rather than invented. The script generates the JSON for the Windows target through the same xwin setup as the other scripts, since rustdoc only has to type-check the crates, and passes `RUSTC_BOOTSTRAP=1` so that the stable toolchain takes the nightly-only JSON flag.

## Packaging and startup

`data/` is the whole package: it sits in the install root beside the injector, and each data file is `data/<subject>/<file>.toml`. The root, how the injector hands it to the payload, and the module that derives the paths from it are described once in [the architecture's install layout](../architecture.md#install-layout). The payload lists every data file, whatever its kind, in `payload/src/data.rs` and loads exactly that list; a test fails when a file on disk is unlisted or listed twice. The body estimator's weights and their licence are the only other files under `data/`: `jc3vr_core::paths` names them, the estimator loads the weights itself ([body/body-estimator.md](body/body-estimator.md#the-weights)), and the test counts them from there. The scripts in `scripts/` pass the checkout as the root, so the files are read in place, edits apply live, and a worktree reads its own worktree.

The payload loads the files before the crash handler, the settings, and the hooks ([lifecycle.md](lifecycle.md#startup)). Every file is read and validated before any is published, and each failure is logged as `data: <path>: <cause>`, all of them together. Any failure stops startup and unloads the payload; there is no fallback to compiled-in values.

## Reading and hot reload

`DataFile::get` returns the current snapshot as `&'static T` for one atomic load, so hot paths read it freely from any thread. A replaced snapshot is never freed, so a held reference stays valid, and the game thread sees one snapshot per frame. Reading before startup published the file is a programming error and panics.

A watcher thread polls the files (`jc3vr_core::data`), parses and validates a changed one, and stages it for `jc3vr_core::data::tick`, which the payload's update runs first each frame. An invalid edit is logged as a warning and the previous snapshot stays. `DataFile::replace` stages a value in the same way, for code that edits a file's contents in memory without writing it, which the capture harness does to try the temporal resolve's weights. The loader also keeps a record of what each file last held (`jc3vr_core::data::loaded`: its path and the text the current snapshot came from), so an editor can start from the text and tell what changed.

A reference is the snapshot of its time, so code that derives something from a file derives it from the snapshot it just read, on each read, rather than keeping it: the sight lookups scan the table's entries, the door handle lookup scans its entries by part hash, the spawn pools are collected from the definitions, and the state names are hashed when a state first appears. A derived value that must be kept belongs inside the file's root type, built when the file is parsed, so a reload rebuilds it with the snapshot. Nothing holds a reference across frames.

## Saving and the editor

A file is written by one function, `jc3vr_core::data::save`, and everything that writes one goes through it. An edit names a value by its path in the file and gives it a new value. A path is made of steps: a key, an index into an array or a table's records, a record picked by the values of its keys (a weapon by its hash, a cockpit seat by its part and seat number), or an append, which adds an element or a record after the last. A path that ends at a key its table lacks creates the key, so a seat that had no lever can be given one. A value is a boolean, a number, a string, an array written whole, or a table of keys.

A save takes the text the file last loaded (`jc3vr_core::data::loaded`) and applies the edits to it with `toml_edit`, so the file's comments and key order stay and only the edited values change. It then checks the result exactly as a load does, with the same parse, the same strict keys, and the same `validate`, and refuses without writing when that fails. It also refuses when the file on disk is no longer the text the mod loaded: someone edited it by hand since, or edited it into something the mod rejected, so the snapshot in use is older than the file. The refusal says so, and nothing is overwritten. Otherwise the new text goes to the file through a temporary file moved over the original, so a failed write never truncates it. `jc3vr_core::data::preview` runs the same steps without the write, for an editor that wants to show a refusal before the save.

The file is not published by the save. The watcher notices the change and reloads it like any other edit, which is how readers see the saved value, a moment later. The record of what the file holds is updated at the save, so a second save before the reload is compared against the first one's text and is not refused. The path written is the file under the install root, which in a development setup is the checkout, so a save from the game lands in the tracked file and shows up in `git diff`.

The editor is the Data files feature of the debug UI's Tools page ([debug-ui.md](debug-ui.md#data-files)). It lists every file the startup loaded, by directory, and shows the one opened as a tree of tables and keys built from the file's own text, so it needs to know nothing about the types that read it. A boolean is a checkbox, a number a drag value, a string a text box, a short array of numbers a row of drag values, and the records of a table are listed by index and their first values, with a filter box for a long one. An enum is a string, typed in; a variant that does not exist is refused by the check below. The comment above a key, which is the Rust doc written into the file, is its tooltip.

An edit stays pending until the file's Save, and an edited key is marked. As the edits change, the editor checks them as a save would and shows the first problem beside the buttons, so the Save is off until the file would load. A save the file refuses, for the change on disk or a failed write, is shown there too. Revert drops the pending edits. When the file reloads, from a save or from someone's edit, the pending edits are dropped, since they were made against the old text.

Two captures save through the same path. The cockpit capture on the Air page writes the stick's grip, the yoke's hub, and the lever's grip into the seat's entry in `vehicles/cockpits.toml` ([input/cockpit-controls.md](input/cockpit-controls.md)), and the sight tuning tool writes a weapon's line into `weapons/sights.toml`, graded `tuned` ([input/hands-and-aiming.md](input/hands-and-aiming.md#sight-lines)). Neither keeps a copy of its own: the next frame after the reload reads the file.

## Tables and their generators

A table's extractor writes the file under `data/` itself. The shared writer is `tools/common/data_toml.py`, which has no dependencies (Python reads TOML but cannot write it) and writes the layout that the docs check expects: the header, the comment above the first record, and one `[[array]]` table per record, with an absent optional key left out. Each extractor holds the file's header text, which is the first paragraph of the root struct's doc and names the generator, so a file it writes passes the check as it is.

| File | Root | Generator |
| --- | --- | --- |
| `weapons/sights.toml` | `SightFile` | `tools/sights/extract_sights.py`, which keeps the entries tuned in the headset |
| `weapons/wells.toml` | `WellFile` | `tools/sights/extract_wells.py` |
| `weapons/reload_guide.toml` | `GuideFile` | `tools/sights/measure_guide.py`, from the wells table and the game's models |
| `vehicles/door_handles.toml` | `DoorHandleFile` | `tools/door_handles/extract_door_handles.py` |
| `spawn/spawn_defs.toml` | `DefinitionFile` | `tools/spawn_defs/extract_spawn_defs.py` |

The extractors need the game's install, so none runs in CI; regenerating a table and running `./scripts/tuning_docs.sh check` shows whether the generator and the docs still agree.

## Tests

With `jc3vr-core`'s `test-support` feature, which every layer crate's tests enable, the first `get` loads the file from the repository's `data/`. A test that needs a variant overrides fields of the shipped root with struct update syntax.
