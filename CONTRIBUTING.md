# jc3vr

jc3vr is a VR mod for Just Cause 3. It renders the game in stereo for an HMD via OpenXR, presenting per-eye textures for the world view and a separate composited "floating panel" layer for UI.

## Architecture

jc3vr is a Cargo workspace. The runtime crates sit at the top level:

- **injector**: DLL injection using `re-utilities`. Launches the JC3 process and injects the payload.
- **payload**: The injected DLL (`jc3vr_payload`, the workspace's only `cdylib`). It holds the entry points, the startup and shutdown order, the composition of every layer crate's hooks and shutdown participants, the game's frame entry points and the window procedure, and the settings aggregate. The rest of the mod's code lives in the layer crates below.
- **jc3gi**: Generated Rust bindings to JC3's internal structures. Consumed by the payload and the layer crates to read and write game state.

The mod's code is split into layer crates in `crates/`, each of which may depend only on the crates below it (`docs/architecture.md`, "Crate layering", has the order and what each holds):

- **jc3vr-core**: the lifecycle, the configuration engine, the hook plumbing, frame timing, and the profiler core.
- **jc3vr-input**: the pure controller frame, motion, scheme, haptic mix, and input-capture policy. It depends on no layer crate and builds on any host.
- **jc3vr-view**: the OpenXR runtime, the head pose, the camera, the frame state the render hooks read per draw, the tracking recorder, and the registries the render hooks share with the layers above.
- **jc3vr-render**, beside **jc3vr-body**, **jc3vr-weapons**, **jc3vr-physical**, **jc3vr-vehicles**, **jc3vr-grapple**, and **jc3vr-gameplay** on the view crate with no edge between render and those six: stereo, FSR, the engine-pipeline hooks, and the render diagnostics; the body-bound controllers (the body, hands, aim, grip, locomotion, and roomscale, and the vocabulary and facts the subsystems above share) with the character, animation, and input detours; side by side on the body crate with no edge between them, the weapon handling with the loadout, and the physical hands with the glass; side by side on those two with no edge between them, the vehicles, mounted guns, wingsuit, and parachute, and the grapple with the snatch; and, on all of them, the bindings and the remaining gameplay detours.
- **jc3vr-capture**: the screenshot harness, the visual stage's controls, and the benchmark samplers, on the render crate. The render hooks reach it only through the probe tables it fills at install, and only the tooling crate and the crates above it may depend on it.
- **jc3vr-hud** and **jc3vr-tooling**, siblings with no edge between them: the floating panel and its layers, and the recorder, directing tools, and the capture harness's request file and staging.
- **jc3vr-ui**: the debug UI, the status rows, and the pause menu.

A lower crate reaches a higher one through a registration the higher one makes, never by naming it, and the payload's `composition::install` calls each crate's one `register` in one place; `docs/architecture.md`, "Crate layering", lists the few orders among them that matter.

Libraries shared by the payload and the offline tools live in `crates/` too:

- **body-estimator**: EgoPoser's full-body estimate from head and hand poses, on the CPU and through Direct3D 11 compute shaders.
- **body-rig**: The grounded body rig's pure core (pelvis solver, yaw follow, step commit), run by the payload live and by `tracking-synth` over recordings, and the shared math in `body_rig::math` (headings, rotations, smoothing, axis shaping, the two-bone solve, the shoulder model, `Side`, and the rigid `Pose`).
- **dxbc-stereo**: DXBC bytecode rewriting for single-pass stereo.
- **fsr-sys**: FFI bindings to FSR 2 with its Direct3D 11 backend, built from the submodule in `vendor/`.
- **tracking-format**: The `.jc3trk` tracking recording's data model and codec.

`crates/layering-guard` is not a library but a test crate: Cargo forbids cycles between the layer crates, and the guard checks the rest of the layering (`docs/architecture.md`, "Crate layering"). A dependency that points up the order or across between crates side by side, a layer crate that depends on the payload, a second `cdylib`, or the view and render crates' hooks naming the crates of the gameplay stack (body, weapons, physical, vehicles, grapple, and gameplay) or the HUD crate fails it, and the message says how to fix it. Move the code down or invert the edge with a registration; do not change the order to admit the edge.

Offline tools live in `tools/`: the Rust crates `shadergen` (compiles the committed `.dxbc` shaders), `tracking-synth` (synthesizes, prints, and evaluates tracking recordings), `dxbc-tool`, and `scaleform-gfx-examine`, alongside Python tooling for the capture harness (`tools/rendering/`), session analysis (`tools/analysis/`), and asset extraction. The rest of the root holds `scripts/` (shell entry points for building, testing, and launching under wine and Proton), `vendor/` (third-party source), and `docs/`.

`jc3gi`'s bindings are generated by **pyxis**, a DSL for describing memory layouts. The type definitions live in the **pyxis-defs** monorepo (a git submodule at `jc3gi/pyxis-defs`), which contains `.pyxis` files for multiple games. When you build `jc3gi`, pyxis runs on the Just Cause 3 definitions and emits Rust code into `jc3gi/src`. **Never edit `jc3gi/src` directly** — changes belong in the `.pyxis` files.

### What the pyxis defs are for

The `.pyxis` files are the project's ground-truth record of the game's internals. They serve two purposes at once: they store the **hook points** the payload binds to (function addresses, struct offsets, singletons), and they document the **reverse-engineering findings** behind them. When you RE a function or field for a hook, define it in pyxis — with a proper typed field or signature, not an offset reconstructed from a comment at the call site — so the knowledge is captured where the binding lives.

A def's doc-comments describe the game **as it is**: what a function does, what a field means, which engine systems read or write it, the conditions and mechanisms involved. Write them as if the mod did not exist.

**Docs and comments carry no addresses, offsets, or numeric constants.** Function and global addresses, field offsets, vtable slots of game types, state-bit numbers and masks, name hashes, enum values, and action IDs live only in the pyxis defs, and the defs' own doc comments link to the owning item rather than repeating its number. Code comments in the payload name the pyxis symbol. The docs in `docs/` name the pyxis symbol instead, in a code span using its pyxis name, and link its first mention in each section to the [pyxis viewer](https://ferrobrew.github.io/pyxis/) (`https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/<module::path::Type>##field-<name>`, with `func-`, `vfunc-`, `variant-`, or `flag-` for other members). A number that belongs to a format or API the game does not own (Direct3D constants, the DXBC container, numbers inside shader bytecode) stays in the docs. A finding that has not been verified against the release IDB is not bound, and the docs name it without a number and say it is unverified. Docs and comments describe the one build the defs are for: they do not qualify statements as being about "the release build" or compare it with the symbol dump or any other build.

**Never document a downstream (mod-side) use case in a pyxis def.** How jc3vr *uses* a hook — that it clears a flag for VR, widens a projection to cover both eyes, overrides a field to stabilize the view for the HMD — belongs in the payload code that does it, not in the def. The def says what the game does; the payload comment says what we do about it. Mixing the two rots the ground truth (the mod's intent drifts over time; the game's behavior does not) and couples the shared, multi-game defs to this one consumer.

### pyxis-defs workflow

`pyxis-defs` is a submodule with CI that auto-updates its documentation. After you push, a CI commit will land within a minute or two. This means:

1. Before editing `pyxis-defs`, **always pull** to ensure you're not working against an outdated commit.
2. Commit and push `pyxis-defs` **before** committing the main repo — the submodule pointer must update first.
3. After pushing `pyxis-defs`, wait for the CI commit, then pull again before continuing work.
4. The main repo commit should include both the submodule pointer update and the regenerated `jc3gi` bindings.

### Development workflow

- **Platform**: Targeting the Windows DX11 build of JC3, run through Proton/Wine.
- **Debugging**: Primarily log review via `tracing`. Attaching a debugger is difficult due to the Proton/Wine virtualization layers.
- **A known game crash to ignore**: an access violation in `cudart64_55.dll` under `gfsdk_waveworks.win64.dll` (the WaveWorks ocean's CUDA path), typically shortly after a session's recording stops or the game loses focus, is the game's own fault and recurs with or without the mod's involvement. A crash log or session review that shows it needs no investigation; note it as this known crash and move on.
- **Hook placement**: New hooks should generally follow the `pyxis-defs` hierarchy for a 1:1 connection between defined types and hooked code. A hook lives in the `hooks` module of the layer crate that owns its engine system, and its library is added to `composition::libraries` in the payload, whose order is the enable order.
- **The wine prefix**: every tool that runs a Windows binary on Linux shares one prefix, resolved and provisioned by `scripts/wine_prefix.sh` (source it, call `jc3vr_ensure_wine_prefix`). It lives under `target/`, so it is disposable — delete it and the next run rebuilds it — and it is provisioned with a native `d3dcompiler_47.dll`, because wine's built-in reimplementation mis-parses some of the game's shaders. One prefix rather than one per tool: the requirements differ, and a prefix that satisfies only some of them fails in ways that look like a bug in the caller. The game's own Proton prefix is separate and belongs to Steam; reach it through `scripts/proton_run.sh`.
- **Unit tests**: The workspace's tests run for the x86-64 Windows target on every host. On Linux, `./scripts/xwin_test.sh` cross-compiles them and runs them under wine (forwarding its arguments to `cargo xwin test`); plain `cargo test` does not work for these crates — they do not build for a Linux target. On Windows, and in CI, the same run is `cargo test --workspace`, natively. Much of the mod needs a live game to exercise, so the tests cover the pure logic that does not: projection and viewport math, pose composition, and similar. A test belongs to the crate that owns the code under test; the payload's own tests cover the settings aggregate, the registrations and the hook composition order, the teardown order, and the shipped data files' list. The input crate and the layering guard are host-native and also run alone with `cargo test -p jc3vr-input --target x86_64-unknown-linux-gnu` and `cargo test -p layering-guard --target x86_64-unknown-linux-gnu`.
- **Documentation**: The `docs/` directory is organized by nature, then by subject. The top split is `docs/engine/` for reverse-engineered ground truth about the game as it is, `docs/mod/` for the mod's design and implementation, and `docs/issues/` for issue-scoped investigations; within `engine/` and `mod/`, subject subdirectories mirror each other and the payload's module map (`rendering/`, `performance/`, `stereo/`, `body/`, `input/`, ...), with single-doc subjects staying at the split's root. `docs/README.md` is the index, grouped by nature and subject. Adding, renaming, splitting, or removing a document updates its entry in the same commit, and the top-level `README.md`'s overview of what the mod does is updated when a player-facing capability is added or materially changed. New findings go in the directory matching their nature and subject, and a doc that would mix engine and mod material should be split along the nature line.
- **Reverse-engineering**: Done through IDA Pro with its MCP integration, alongside a folder of decompiler output from a debug build of the game. The IDB and decompiler output locations can be provided on request.
- **Shader compilation**: The mod's shaders (`.hlsl` files in the `shaders/` directory of the crate that draws with them, such as `crates/jc3vr-render/shaders/`) are compiled to `.dxbc` bytecode and committed alongside their sources. After modifying a shader, recompile with:
  - Windows: `cargo run -p shadergen`
  - Linux: `cargo run -p shadergen --target x86_64-unknown-linux-gnu` (requires `wine` on PATH)
- **Settings**: the pause menu's VR pages hold only the essentials a player reaches for in the headset (comfort, display, core controls, and the body calibration). A feature's switch and its diagnostic readouts go in the debug UI, and the feature ships enabled by default. See `docs/mod/settings.md`.
- **Tuning**: a number that sets how something feels or behaves (a gain, threshold, timing, distance, angle, mass, or budget) goes into a TOML file under `data/<subject>/` (the directory names the subject, which may span crates) and is read through its `DataFile`, never written as a `const`, a `static`, or an inline literal. Structural numbers stay in code: array lengths, bit masks, format and protocol versions, shader register slots, and anything the pyxis defs own. Every file under `data/`, whether tuning, a table extracted from the game, or a list, is TOML declared as a `DataFile` and listed in `payload/src/data.rs`, except the body estimator's weights and their licence, which `jc3vr_core::paths` names; see `docs/mod/tuning.md`.
- **Game shader reverse-engineering**: To extract, disassemble, and interpret the game's own shaders (the `.shader_bundle` files), see `docs/engine/rendering/shaders.md` and the tooling in `tools/shaders/`. For how the mod patches them in memory, see `docs/mod/rendering/shader-patching.md`.

---

## General conventions

### Correctness over convenience

- Model the full error space—no shortcuts or simplified error handling.
- Handle all edge cases, including race conditions, signal timing, and platform differences.
- Use the type system to encode correctness constraints.
- Prefer compile-time guarantees over runtime checks where possible.

### User experience as a primary driver

- Provide structured, helpful error messages that can be rendered with an appropriate library at a later stage.
- Make progress reporting responsive and informative.
- Maintain consistency across platforms even when underlying OS capabilities differ. Use OS-native logic rather than trying to emulate Unix on Windows (or vice versa).
- Write user-facing messages in clear, present tense: "Frobnicator now supports..." not "Frobnicator now supported..."

### Pragmatic incrementalism

- "Not overly generic"—prefer specific, composable logic over abstract frameworks.
- Evolve the design incrementally rather than attempting perfect upfront architecture.

### Production-grade engineering

- Use type system extensively: newtypes, builder patterns, type states, lifetimes.
- Use message passing or the actor model to avoid data races in concurrent code.
- Test comprehensively, including edge cases, race conditions, and stress tests.
- Pay attention to what facilities already exist for testing, and aim to reuse them.
- Getting the details right is really important!

### Documentation

- Use inline comments to explain "why," not just "what".
- Don't add narrative comments in function bodies. Only add a comment if what you're doing is non-obvious or special in some way, or if something needs a deeper "why" explanation.
- Module-level documentation should explain purpose and responsibilities.
- **Always** use periods at the end of code comments.
- **Never** use title case in headings and titles. Always use sentence case.
- Always use the Oxford comma.
- Don't omit articles ("a", "an", "the"). Write "the file has a newer version" not "file has newer version".
- Comments describe the present state. Reserve past-tense narration for the rare case where history explains a standing "why".

## Code style

### Rust edition and linting

- Use Rust 2024 edition.
- Ensure the following checks pass at the end of each complete task (you do not need to do this for intermediate steps):
  - `cargo +nightly fmt --all -- --check`
  - `cargo clippy --all --all-targets -- -D warnings` or `./scripts/xwin_clippy.sh` (if on Linux)
  - `./scripts/xwin_test.sh` on Linux, `cargo test --workspace` on Windows (see the unit-test note above)
  - `./scripts/tuning_docs.sh check` (the comments in `data/` match the Rust docs on the tuning structs; `./scripts/tuning_docs.sh write` regenerates them; see `docs/mod/tuning.md`, "Documenting a value")

### Type system patterns

- **Builder patterns** for complex construction (e.g., `TestRunnerBuilder`)
- **Type states** encoded in generics when state transitions matter
- **Lifetimes** used extensively to avoid cloning (e.g., `TestInstance<'a>`)
- **Restricted visibility**: Use `pub(crate)` and `pub(super)` liberally
- **Parameter structs over long argument lists**: when a function approaches the
  `clippy::too_many_arguments` threshold, bundle the cohesive parameters into a struct (a request
  struct, or a shared seam like `Engine { store, graph, clock }` that several call shapes pass
  along) rather than threading more positional arguments. **Never** silence the lint with
  `#[allow(clippy::too_many_arguments)]`; the lint firing means a struct is wanted. The one
  exception is a detour: its signature mirrors the hooked function's ABI and cannot be bundled, so
  there the `allow` is the honest annotation. Recognized
  closed sets of values (relation labels, tags) likewise ride as enums, not bare strings.

### Error handling

- Do not use `thiserror`. Instead, manually implement `std::fmt::Error` for a given error `struct` or `enum`.
- Group errors by category with an `ErrorKind` enum when appropriate.
- Provide rich error context using structured error types.
- Two-tier error model:
  - `ExpectedError`: User/external errors with semantic exit codes.
  - Internal errors: Programming errors that may panic or use internal error types.
- Every error's `Display` leads with a `<context>:` prefix naming the subsystem or operation it belongs to (e.g. `event store: …`, `lua: block commit failed: …`, `could not open the event log at /path: …`), then the cause. Aggregating errors prefix their own layer's context and delegate the inner error, so a chained error reads as nested context (`turn: lua: block commit failed: event store: …`). Add resource context like a path at the layer that has it. Avoid bare "failed to {x}" glue.

### Async patterns

- Do not introduce async to a project without async.
- Use `tokio` for async runtime (multi-threaded).
- Use async for I/O and concurrency, keep other code synchronous.
- Use `parking_lot::Mutex` for synchronous locks (the default); its guard is non-poisoning and must never be held across an `.await`.

### Logging

- Use `tracing` for diagnostic and operational logging throughout, emitting at meaningful points, not noisily.
- Install the subscriber only in binaries, and send logs to stderr.
- The injector and tools are operator/diagnostic programs, so their output goes through `tracing` too — the user-facing surface is the game plus the in-game debug UI. Reserve `stdout`/`println!` for genuine machine-readable command output if a tool ever needs it.

### Module organization

- Use `mod.rs` files to re-export public items.
- Keep module boundaries strict with restricted visibility, but prefer `pub(crate)` and `pub(super)` over `pub(in <path>)`. The `pub(in ...)` form scopes to a named ancestor, which is precise but reads as a smell; reach for it only when neither `pub(crate)` nor `pub(super)` expresses the intended scope.
- Use `#[cfg(unix)]` and `#[cfg(windows)]` for conditional compilation.
- **Always** import types or functions at the very top of the module, with the one exception being `cfg()`-gated functions. Never import types or modules within function contexts, other than this `cfg()`-gated exception.
- It is okay to import enum variants for pattern matching, though.
- When a path is used more than once in a module, import it at the top of the module (the specific items, not the module) rather than repeating the fully-qualified path at each call site. A path used only once may stay fully-qualified — unless it is unwieldy (more than three module segments deep), in which case import it regardless of use count. And when the module already imports a sibling from the same parent, import the new item alongside it rather than writing it inline.
- **Always** anchor intra-crate paths at `crate::`, never `super::`. Write `crate::stereo::config::StereoConfig`, not `super::config::StereoConfig`. The one exception is a test module, where `use super::*;` (pulling the parent module into the `#[cfg(test)]` block) is the idiomatic form and stays.

Within each module, organize code as follows:
1. **Public API first** - all `pub` structs, enums, and functions at the top
2. **Private implementation below** - constants, helper functions, and internal types
3. **Order by use** - private items should appear in the order they're called/used by the public API (topological order)

### Code organization

- **Keep files under the size threshold.** Split a file into multiple files within a folder when it exceeds 1000 lines. Use `mod.rs` to re-export public items so consumers see a stable API. Existing oversized files are grandfathered: split them when a change touches them substantially, not in drive-by churn.
- **Split by concern, not by size alone.** A file should be split along natural seams — distinct data types, feature groups, or functional areas — not arbitrarily at the line limit. A cohesive single-concern file that slightly exceeds the threshold is preferable to a fragmented one.
- **Organize wide folders into subfolders.** When a folder accumulates many direct children, group them by domain or role. A flat folder of 20+ files is a signal that subfolders are needed.
- **Test files follow the same threshold.** A long test file is split by concern group, with shared helpers in the test module's `mod.rs`.

### Reaching through smart pointers

- To borrow the value inside a lock guard, a `Box`, or an `Arc`, prefer `.as_ref()` / `.as_mut()` over a manual double-deref: write `state.lock().as_ref()`, not `&**state.lock()`. The named form reads as "borrow the value" rather than as deref bookkeeping. The same applies to an `Arc<dyn Trait>`: `model.as_ref()`, not `&**model`.

### Memory and performance

- Use `Arc` or borrows for shared immutable data.
- Use `smol_str` for efficient small string storage.
- Careful attention to cloning referencing. Avoid cloning if code has a natural tree structure.
- Stream data (e.g. iterators) where possible rather than buffering.

## Testing

### Testing tools

- **test-case**: For parameterized tests.
- **proptest**: For property-based testing.
- **pretty_assertions**: For better assertion output.

### Testing conventions

- Do not write a test that only exercises serde or a derive. A round-trip earns its place only when it guards a real wire: a versioned payload or a file format.
- No personal names in fixtures. Anonymize every test to invented placeholders; do not seed one from any real person's name, handles, or details, even when live data reproduces the behavior under test — reproduce the *shape* of what you observed, never the actual content.
