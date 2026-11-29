# Tuning

The tuning is the numbers that decide how the mod feels and behaves: gains, thresholds, timings, distances, masses, and budgets. They live in TOML files in the top-level `data/` directory and ship with the mod. The loader is `jc3vr_core::tuning`.

Unlike the player's settings ([settings.md](settings.md)), tuning is versioned with the code, loaded strictly, never written back, and changed only by editing the file.

## What is tuning

A number is tuning when changing it changes how something feels or behaves and nothing else depends on its exact value. A structural number stays in code: an array length, a bit mask, a format version, a register slot, a test fixture, anything the pyxis defs own, and the bounds a `validate` checks. A boolean or enum that is part of a tuned spec goes in the file beside its numbers; a switch that exists only to turn a feature off is not tuning, so hard-code the shipped behaviour and delete it.

## Where the files live

Files are grouped by subject, not by crate: `data/<subject>/<file>.toml`, where the directory is what a tuner would look for (`hands/` holds the body crate's hand placement, fingers, and grip and the physical crate's hand bodies, climbing, and glass; `vehicles/` holds the driving controls and the doors). A layer crate owns the files whose roots it declares and reads only its own files and those of crates below it, so a file's directory says nothing about which crate reads it. A file is declared once with `jc3vr_core::tuning_file!`, which takes the path under the data root and makes a static `TuningFile<T>`:

```rust
jc3vr_core::tuning_file! {
    /// The vehicles' tuning file.
    pub static VEHICLES: VehiclesTuning = "vehicles/driving.toml";
}
```

Every struct in the file derives `Deserialize` with `deny_unknown_fields` and no `default`, so a missing or misspelt key fails the load instead of being filled in silently. The root implements `jc3vr_core::tuning::Tuning`, whose `validate` range-checks what the types admit but the code cannot use. A value's meaning is documented on the Rust field, and the file mirrors that doc as a comment ([Documenting a value](#documenting-a-value)).

A pure crate shared with the offline tools (`body-rig`) takes its values as parameters, and the layer crate that runs it live owns the file; offline tools parse the repository's file at run time. Recordings do not carry tuning, so `tracking-synth` replays a recording against the tuning as the repository has it now ([body/rig.md](body/rig.md#offline-evaluation)).

## Documenting a value

The Rust doc comments are the source for what a value means, and the comments in the data files copy them, so that someone tuning a file sees what each key does without opening the code. Every tuning struct and every field has a doc, and a tool keeps the files equal to the docs.

The first paragraph of a doc, up to the first blank `///` line, is the text the file carries. Write it for a tuner or a player: plain words, one or two short sentences, saying what the value does in the game, its unit when the key's suffix does not make that obvious, and what raising it does when that is not obvious. It does not name code (no types, functions, modules, paths, or intra-doc links) and does not quote the shipped value. Anything a contributor needs, such as why the value is what it is or how the code uses it, goes in later paragraphs, which the files do not copy.

Each place in a file takes its comment from one doc:

- The file's header, the block above the first item, is the first paragraph of the root struct's doc, so the root's doc says what the whole file tunes ("How the grapple pulls, swings, and lets go.").
- A table's comment above its header is the doc on the field that holds it in the parent struct, or, when the field has none, the first paragraph of the table's own struct. A struct used for several tables (the three heft classes) needs a doc on each field, so each table says which it is.
- A key's comment is its field's doc. A table keyed by the variants of an enum (the haptic cues) takes each key's comment from the variant's doc.

`tools/tuning-docs` does the checking and the writing. It reads the docs from rustdoc's JSON output, ties each file to its root through the `tuning_file!` declarations (two TOML data tables are named in the tool), and walks the root's fields beside the file's tables and keys. It reports every key or table whose comment is missing or differs from the doc, every field the file lacks and every key no field reads, every struct and field without a doc, every first paragraph that names code, and every TOML file under `data/` that no struct reads.

```
./scripts/tuning_docs.sh check
./scripts/tuning_docs.sh write
```

`check` exits nonzero on any problem and is part of the standard verification (the list in `CONTRIBUTING.md` and the CI workflow). `write` regenerates the comments from the docs and leaves the values and the key order alone, so fixing drift is editing the doc and running it; a missing doc is reported rather than invented. The script generates the JSON for the Windows target through the same xwin setup as the other scripts, since rustdoc only has to type-check the crates, and passes `RUSTC_BOOTSTRAP=1` so that the stable toolchain takes the nightly-only JSON flag.

## Packaging and startup

`data/` is the tuning's whole package: it sits in the install root beside the injector, and each file is `data/<subject>/<file>.toml`. The root, how the injector hands it to the payload, and the module that derives the paths from it are described once in [the architecture's install layout](../architecture.md#install-layout). The payload lists every file in `payload/src/tuning.rs` and loads exactly that list; a test fails when a file on disk is unlisted. The scripts in `scripts/` pass the checkout as the root, so the files are read in place, edits apply live, and a worktree reads its own worktree.

The payload loads the tuning before the crash handler, the settings, and the hooks ([lifecycle.md](lifecycle.md#startup)). Each failure is logged as `tuning: <path>: <cause>`. Any failure stops startup and unloads the payload; there is no fallback to compiled-in values.

## Reading and hot reload

`TuningFile::get` returns `&'static T` for one atomic load, so hot paths read it freely from any thread. Replaced versions are never freed, so a held reference stays valid, and the game thread sees one version per frame. Reading before startup published the file is a programming error and panics.

A watcher thread polls the files (`jc3vr_core::tuning::runtime`), parses and validates a changed one, and stages it for `jc3vr_core::tuning::tick`, which the payload's update runs first each frame. An invalid edit is logged as a warning and the previous values stay.

## Tests

With `jc3vr-core`'s `test-support` feature, which every layer crate's tests enable, the first `get` loads the file from the repository's `data/`. A test that needs a variant overrides fields of the shipped root with struct update syntax.

## Data tables

Some shipped files are data rather than tuning: the tables extracted from the game's own files (the sight lines, the reload wells, the door handles, the spawn definitions) and the lists the directing tools offer (the spawn presets, the rule state names). They live in the same `data/<subject>/` directories, are declared with `jc3vr_core::data_table!`, which takes the path and the function that parses the file's text, and are listed per crate in its `data` module and gathered in `payload/src/data.rs`. The payload reads them right after the tuning, strictly: a missing or unparsable file stops the startup and unloads the payload, with `data: <path>: <cause>` in the log, and there is no compiled-in copy. Unlike the tuning they are read once and not watched, so an edit applies at the next start. The test that checks the tuning list also fails when a file under `data/` is in neither list.

The extractors in `tools/` write their tables straight into `data/` (their READMEs say which). The player's own data is not under `data/`: the director's teleport bookmarks are the player's, saved by the director as `teleports.toml` in the per-user configuration directory, so a bookmark never writes into the install.
