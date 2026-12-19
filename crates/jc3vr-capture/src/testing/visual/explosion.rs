//! A deterministic explosion for a staged scene: the blast a thrown explosive sets off, placed at a
//! world position with no player input, so the scene's single-pass and multipass captures show the
//! same fire, smoke, and debris.
//!
//! The game sets an explosive off by creating a fresh blast ([`ForcePulse`]) through the game
//! world, copying the throwing weapon's template blast into it, placing it, and calling
//! [`ForcePulse::Explode`]. [`detonate`] does the same with the template of a weapon the player
//! carries ([`ExplosionWeapon`]): the effect, the sound, the debris, and the damage are the game's
//! own. A stage's `[[explosion]]` tables ([`ExplosionTable`]) name where and when; the stage fires
//! each from the game thread's update, which runs outside the effect system's simulation.

use glam::Vec3;
use jc3gi::{
    character::{character::Character, inventory::WeaponSlot},
    force_pulse::ForcePulse,
    game::GameObject,
    game_world::GameWorld,
    types::{
        math::Matrix4,
        shared_ptr::{ReleaseSharedPtrGameObject, SharedPtr, WeakPtrGameObject},
    },
};
use serde::Deserialize;

/// A stage's `[[explosion]]` table, before validation.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplosionTable {
    position: [f32; 3],
    /// How long before the settle ends the blast goes off, seconds, so the configuration that
    /// follows the stage freezes the explosion at about that age.
    before_end_s: f32,
    #[serde(default)]
    weapon: ExplosionWeapon,
}

/// Whose template blast an explosion copies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExplosionWeapon {
    /// The hand grenade's.
    #[default]
    Grenade,
    /// The planted explosive's (C4): a larger blast.
    PlantedExplosive,
}

impl ExplosionWeapon {
    fn slot(self) -> WeaponSlot {
        match self {
            Self::Grenade => WeaponSlot::E_SLOT_HAND_GRENADE,
            Self::PlantedExplosive => WeaponSlot::E_SLOT_PLANTED_EXPLOSIVE,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Grenade => "the hand grenade",
            Self::PlantedExplosive => "the planted explosive",
        }
    }
}

/// A checked explosion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExplosionRequest {
    /// Where the blast is centred, world metres.
    pub position: Vec3,
    /// How long before the settle ends the blast goes off.
    pub before_end: std::time::Duration,
    pub weapon: ExplosionWeapon,
}

/// Why an explosion is invalid, or could not be set off.
#[derive(Debug, Clone, PartialEq)]
pub enum ExplosionError {
    NonFinite(&'static str),
    BeforeEndOutOfRange(f32),
    NoPlayer,
    NoWeapon(ExplosionWeapon),
    NoTemplate(ExplosionWeapon),
    NoWorld,
    NotCreated,
}

impl std::fmt::Display for ExplosionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonFinite(field) => write!(f, "explosion: {field} is not finite"),
            Self::BeforeEndOutOfRange(seconds) => write!(
                f,
                "explosion: before_end_s {seconds} is outside [0, {MAX_BEFORE_END_S}]"
            ),
            Self::NoPlayer => write!(f, "explosion: there is no player character"),
            Self::NoWeapon(weapon) => {
                write!(f, "explosion: the player does not carry {}", weapon.label())
            }
            Self::NoTemplate(weapon) => write!(
                f,
                "explosion: {} has no blast to copy, or its blast has no settings",
                weapon.label()
            ),
            Self::NoWorld => write!(f, "explosion: the game world does not exist"),
            Self::NotCreated => write!(f, "explosion: the game world created no blast"),
        }
    }
}

impl std::error::Error for ExplosionError {}

impl TryFrom<ExplosionTable> for ExplosionRequest {
    type Error = ExplosionError;

    fn try_from(table: ExplosionTable) -> Result<Self, Self::Error> {
        if !table.position.iter().all(|v| v.is_finite()) {
            return Err(ExplosionError::NonFinite("position"));
        }
        if !table.before_end_s.is_finite() {
            return Err(ExplosionError::NonFinite("before_end_s"));
        }
        if !(0.0..=MAX_BEFORE_END_S).contains(&table.before_end_s) {
            return Err(ExplosionError::BeforeEndOutOfRange(table.before_end_s));
        }
        Ok(Self {
            position: Vec3::from(table.position),
            before_end: std::time::Duration::from_secs_f32(table.before_end_s),
            weapon: table.weapon,
        })
    }
}

/// Set `request`'s blast off now. Game thread, outside the effect system's simulation (the top of
/// the game's update).
pub fn detonate(request: &ExplosionRequest) -> Result<(), ExplosionError> {
    // SAFETY: the local player and its inventory are live on the game thread; the weapon is read
    // through its strong reference, which the inventory holds for the duration of this call.
    let template = unsafe {
        let player = Character::GetLocalPlayerCharacter()
            .as_ref()
            .ok_or(ExplosionError::NoPlayer)?;
        let weapon = player.m_Inventory.m_Weapons[request.weapon.slot() as usize]
            .as_ref()
            .ok_or(ExplosionError::NoWeapon(request.weapon))?;
        weapon
            .m_ForcePulse
            .as_ref()
            .filter(|pulse| !pulse.m_Tuning.is_null())
            .ok_or(ExplosionError::NoTemplate(request.weapon))?
    };
    // SAFETY: the game world singleton is live on the game thread.
    let world = unsafe { GameWorld::get() }.ok_or(ExplosionError::NoWorld)?;
    let mut created = SharedPtr::<GameObject> {
        px: std::ptr::null_mut(),
        pn: std::ptr::null_mut(),
    };
    // SAFETY: `CreateGameObject` writes a strong reference into `created`, which is released below
    // on every path; the class hash comes from the template's own class.
    unsafe {
        world.CreateGameObject(&mut created, template.GetClassHash(), true);
    }
    let result = (|| {
        // SAFETY: `created` holds a strong reference to the new object, or null.
        let object = unsafe { created.px.as_mut() }.ok_or(ExplosionError::NotCreated)?;
        // SAFETY: the type id is the game's own; the object is live.
        if !unsafe { object.IsType(ForcePulse::TYPE_ID()) } {
            return Err(ExplosionError::NotCreated);
        }
        // The blast's game object is its first base, so the object is the blast.
        let pulse = std::ptr::from_mut(object).cast::<ForcePulse>();
        let world_matrix = placement(request.position);
        let mut damager = WeakPtrGameObject {
            px: std::ptr::null_mut(),
            pn: std::ptr::null_mut(),
        };
        // SAFETY: `pulse` is the live new blast and `template` the weapon's; the matrix and the
        // null weak pointer outlive the calls, and `Explode` releases the weak pointer it is
        // handed, which holds nothing.
        unsafe {
            (*pulse).CopyDataFrom(template);
            (*pulse).SetTransform(&world_matrix);
            (*pulse).Explode(&mut damager, EXPLODE_DT_S, false);
        }
        tracing::info!(
            target: "visual",
            position = ?request.position.to_array(),
            weapon = request.weapon.label(),
            // SAFETY: the template is live; its radius is a plain float.
            radius_m = template.m_ForceRadius,
            "explosion: set off a blast"
        );
        Ok(())
    })();
    // SAFETY: `created` is the strong reference `CreateGameObject` wrote, released once.
    unsafe { ReleaseSharedPtrGameObject(&mut created) };
    result
}

/// The latest a blast may go off before the settle ends, seconds.
const MAX_BEFORE_END_S: f32 = 60.0;

/// The tick the blast is told it went off in; [`ForcePulse::Explode`] does not read it.
const EXPLODE_DT_S: f32 = 1.0 / 30.0;

/// The blast's world matrix: upright, at `position`, in the engine's row-major layout.
fn placement(position: Vec3) -> Matrix4 {
    let mut matrix = Matrix4::IDENTITY;
    matrix.data[12..15].copy_from_slice(&position.to_array());
    matrix
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn parse(text: &str) -> Result<ExplosionRequest, String> {
        let table: ExplosionTable = toml::from_str(text).map_err(|e| e.to_string())?;
        ExplosionRequest::try_from(table).map_err(|e| e.to_string())
    }

    #[test]
    fn an_explosion_parses_with_the_grenade_by_default() {
        let request = parse("position = [1.0, 2.0, 3.0]\nbefore_end_s = 0.5").unwrap();
        assert_eq!(request.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(request.before_end, std::time::Duration::from_millis(500));
        assert_eq!(request.weapon, ExplosionWeapon::Grenade);
        let planted =
            parse("position = [0.0, 0.0, 0.0]\nbefore_end_s = 0.0\nweapon = 'planted_explosive'")
                .unwrap();
        assert_eq!(planted.weapon, ExplosionWeapon::PlantedExplosive);
    }

    #[test]
    fn invalid_explosions_are_rejected() {
        for text in [
            "position = [nan, 0.0, 0.0]\nbefore_end_s = 0.5",
            "position = [0.0, 0.0, 0.0]\nbefore_end_s = -0.1",
            "position = [0.0, 0.0, 0.0]\nbefore_end_s = 61.0",
            "position = [0.0, 0.0, 0.0]\nbefore_end_s = inf",
            "position = [0.0, 0.0, 0.0]\nbefore_end_s = 1.0\nweapon = 'rocket'",
            "position = [0.0, 0.0, 0.0]",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn the_blast_stands_upright_at_its_position() {
        let matrix = placement(Vec3::new(10.0, 20.0, 30.0));
        assert_eq!(&matrix.data[12..16], &[10.0, 20.0, 30.0, 1.0]);
        assert_eq!(&matrix.data[4..8], &[0.0, 1.0, 0.0, 0.0]);
    }
}
