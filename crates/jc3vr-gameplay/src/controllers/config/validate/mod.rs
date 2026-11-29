//! Range and consistency checks for the controller settings whose types admit values the
//! subsystems cannot use, the per-weapon sight corrections among them. The tolerant load
//! ([`jc3vr_core::config::load`]) runs them on a loaded configuration through the controller
//! settings' slot ([`reset_invalid`]), and resets the setting a failure names, or the subtree when
//! that does not make it pass. A failure is an [`Invalid`], which the engine owns so that a
//! subsystem's own checks need nothing from this module.
//!
//! The checks are split by config area, one module per subsystem (or the group's own `validate`,
//! where the group's crate owns its checks), each returning the first out-of-range or inconsistent
//! setting in `controllers`' order. They are built from the engine's range checks
//! ([`jc3vr_core::config::range`] and its specializations).

mod aim;
mod haptics;
mod input;
mod physical_hands;
mod weapons;

use jc3vr_core::config::{
    Invalid,
    load::{Reset, reset_named},
};

use crate::controllers::config::ControllersConfig;

/// Check every controller setting, returning the first that is out of range or inconsistent. Paths are relative to `controllers`.
pub fn controllers(c: &ControllersConfig) -> Result<(), Invalid> {
    c.body.rig.validate()?;
    c.body.ik.validate()?;
    input::bindings(&c.bindings)?;
    aim::hands(&c.hands)?;
    aim::aim(&c.aim)?;
    weapons::weapons(&c.weapons)?;
    c.vehicles.validate()?;
    physical_hands::physical_hands(&c.physical_hands)?;
    haptics::haptics(&c.haptics)
}

/// Reset the controller settings at `path` that fail their checks. The checks name the setting
/// that fails, so that setting is reset alone (or the group around it, when its default does not
/// pass either), and the settings are reset whole only when that does not make them pass.
pub(crate) fn reset_invalid(c: &mut ControllersConfig, path: &str, resets: &mut Vec<Reset>) {
    if let Err(error) = reset_named(c, &ControllersConfig::new(), path, controllers, resets) {
        *c = ControllersConfig::new();
        resets.push(Reset {
            path: path.to_owned(),
            reason: error.to_string(),
        });
    }
}
