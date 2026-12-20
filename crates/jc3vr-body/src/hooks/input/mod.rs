//! Input-area detours, mirroring `jc3gi::input`. The look detour, which lands the bindings' writes
//! on the input tick, lives in the gameplay crate's `hooks::input`, which composes these detours'
//! libraries around it.

pub mod air;
pub mod backward_cap;
pub mod locomotion;
pub mod parachute;
pub mod swim;
pub mod target_speeds;
pub mod tuning;
pub mod wingsuit;
pub mod wingsuit_opening;
