//! The payload's bottom layer: what every other layer builds on, naming nothing above it.
//!
//! The crate owns the payload's process-wide plumbing (`docs/architecture.md`, "Crate layering"):
//!
//! - [`lifecycle`]: the retryable shutdown preparation, its participants, the one-shot cleanups,
//!   the shutdown flag ([`is_shutting_down`]), and the build-stamp cell the payload fills at
//!   startup.
//! - [`config`]: the configuration engine, which holds the settings as an erased root behind one
//!   lock, loads and saves `settings.toml`, and hands each subsystem a typed slot. The settings
//!   aggregate itself lives in the payload.
//! - [`data`]: the data loader, which reads every shipped TOML file (the tuning, the tables
//!   extracted from the game, and the lists the directing tools offer) at startup, publishes each
//!   as a snapshot for lock-free reads, refuses to start the payload when one is missing or invalid,
//!   and reloads an edited file live; [`core_tuning`] is this crate's own file.
//! - [`hooks`]: the hook plumbing, which installs a composed hook library under thread suspension
//!   and removes it, the shared `Patcher`, the installation and removal steps other layers
//!   register, and the gameplay predicate.
//! - [`frame_timing`] and [`render_frame`]: the always-on frame breakdown and the per-frame slots.
//! - [`registration`]: the install-time check that every contribution a lower layer reads from the
//!   layers above was registered, which lists every missing one and stops the startup.
//! - [`published`]: the values one stage of the frame publishes for another and their freshness
//!   windows, the wall and physics-step clocks they are stamped on, and the counters, event logs,
//!   re-entry guards, and detour queues the layers above share.
//! - `profiler` (with the `profiler` feature): the puffin scopes, the frame advance, and the trace
//!   capture.
//! - [`session`] and [`logging`]: the session folder and the log.
//! - [`game_tick`]: the token that proves code runs on the game thread at one of the frame's
//!   serial points, which the handles to game objects borrow.
//! - [`game_ptr`]: the typed pointer to a game object, and the conversions between an object's
//!   class, its physics game object, and its `CGameObject` subobject.
//! - [`thread_role`], [`cpu_placement`], [`module`], [`hash`], and [`clean_view`]: small
//!   process-wide services.
//!
//! The `test-support` feature exposes the fixtures other crates' tests use: the configuration
//! fixture, the test configuration root (`test_root!`), and the lifecycle harness.

pub mod clean_view;
pub mod config;
pub mod core_tuning;
pub mod cpu_placement;
pub mod data;
pub mod frame_timing;
pub mod game_ptr;
pub mod game_tick;
pub mod hash;
pub mod hooks;
pub mod lifecycle;
pub mod logging;
pub mod module;
pub mod paths;
#[cfg(feature = "profiler")]
pub mod profiler;
pub mod published;
pub mod registration;
pub mod render_frame;
pub mod session;
pub mod thread_role;

pub use crate::lifecycle::is_shutting_down;
