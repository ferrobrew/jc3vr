#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// An explosion's blast (`CForcePulse`, a `CGameObject` at offset zero): plays the explosion's
/// effect and sound, spawns its debris, and grows a damaging, impulse-applying sphere over the
/// following ticks. A weapon that sets explosives off holds a template pulse
/// ([`WeaponBase::m_ForcePulse`](crate::equipment::weapon::WeaponBase::m_ForcePulse)); a detonation
/// creates a fresh pulse through the game world
/// ([`GameWorld::CreateGameObject`](crate::game_world::GameWorld::CreateGameObject)) under
/// [`GetClassHash`](crate::force_pulse::ForcePulse::GetClassHash), copies the template into it
/// ([`CopyDataFrom`](crate::force_pulse::ForcePulse::CopyDataFrom)), places it ([`SetTransform`](crate::force_pulse::ForcePulse::SetTransform)), and
/// sets it off ([`Explode`](crate::force_pulse::ForcePulse::Explode)).
pub struct ForcePulse {
    _field_0: [u8; 344],
    /// The blast radius before the tuning's minimum. [`Explode`](crate::force_pulse::ForcePulse::Explode) takes the larger
    /// of the two and caps it at 50 m unless the pulse does EMP damage.
    pub m_ForceRadius: f32,
    _field_15c: [u8; 48],
    /// The pulse's world transform; its translation is the blast's centre. Written by
    /// [`SetTransform`](crate::force_pulse::ForcePulse::SetTransform).
    pub m_WorldMatrix: crate::types::math::Matrix4,
    _field_1cc: [u8; 64],
    /// The normal the material explosion effect is oriented by. The constructor sets world up; a
    /// detonation copies the explosive's contact normal into it.
    pub m_ImpactNormal: crate::types::math::Vector3,
    _field_218: [u8; 52],
    /// The faction the blast is credited to; the constructor sets -1.
    pub m_Faction: i32,
    _field_250: [u8; 4],
    /// The game material the explosion effect is chosen for from the effect table. The
    /// constructor sets the default material.
    pub m_InteractionMaterial: u32,
    _field_258: [u8; 176],
    /// The pulse's settings (a resource-cache handle). [`Explode`](crate::force_pulse::ForcePulse::Explode) dereferences
    /// the resolved settings without a null check, so a pulse without them cannot be set off.
    pub m_Tuning: *mut ::std::ffi::c_void,
    _field_310: [u8; 104],
}
fn _ForcePulse_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x378], ForcePulse>([0u8; 0x378]);
    }
    unreachable!()
}
impl ForcePulse {
    pub const TYPE_ID_ADDRESS: usize = 0x14090F1D0;
    /// `CForcePulse::TYPE_ID`: the run-time type id of `CForcePulse`, for
    /// [`GameObject::IsType`](crate::game::GameObject::IsType). Registers it on first use.
    pub unsafe fn TYPE_ID() -> *const u32 {
        unsafe {
            let f: unsafe extern "system" fn() -> *const u32 = ::std::mem::transmute(
                Self::TYPE_ID_ADDRESS,
            );
            f()
        }
    }
    pub const GetClassHash_ADDRESS: usize = 0x140BEB330;
    /// The body of the pulse's `GetClassHash` virtual: the class's hashed name, `CForcePulse`,
    /// cached in a static on first use. It does not read the object.
    pub unsafe fn GetClassHash(&self) -> *const crate::hash::HashString {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
            ) -> *const crate::hash::HashString = ::std::mem::transmute(
                Self::GetClassHash_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const CopyDataFrom_ADDRESS: usize = 0x140BCA780;
    /// Copies a template pulse's settings into this one: the velocity, pressure, radius, faction,
    /// network peer, [`m_Tuning`](crate::force_pulse::ForcePulse::m_Tuning), the effect table, the in-air effect and sound,
    /// the flags, the explode event, and the debris spawner. The transform,
    /// [`m_ImpactNormal`](crate::force_pulse::ForcePulse::m_ImpactNormal), and
    /// [`m_InteractionMaterial`](crate::force_pulse::ForcePulse::m_InteractionMaterial) are not copied.
    pub unsafe fn CopyDataFrom(&mut self, other: *const crate::force_pulse::ForcePulse) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                other: *const crate::force_pulse::ForcePulse,
            ) = ::std::mem::transmute(Self::CopyDataFrom_ADDRESS);
            f(self as *mut Self as _, other)
        }
    }
    pub const SetTransform_ADDRESS: usize = 0x140B87EC0;
    /// The `SetTransform` override: copies `world` into [`m_WorldMatrix`](crate::force_pulse::ForcePulse::m_WorldMatrix)
    /// and resets the local matrix to the identity.
    pub unsafe fn SetTransform(&mut self, world: *const crate::types::math::Matrix4) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                world: *const crate::types::math::Matrix4,
            ) = ::std::mem::transmute(Self::SetTransform_ADDRESS);
            f(self as *mut Self as _, world)
        }
    }
    pub const Explode_ADDRESS: usize = 0x140BFC0A0;
    /// Sets the blast off at once: registers the pulse for the updates that grow its damage and
    /// impulse sphere on the following ticks, schedules its own removal, plays the explosion's
    /// effect and sound (the in-air pair when the pulse is flagged in the air, otherwise the
    /// effect table's entry for [`m_InteractionMaterial`](crate::force_pulse::ForcePulse::m_InteractionMaterial), oriented
    /// by [`m_ImpactNormal`](crate::force_pulse::ForcePulse::m_ImpactNormal)), sends the vegetation shockwave and the
    /// awareness event, shakes the camera and rumbles when the camera is within the radius,
    /// spawns the debris when the camera is near, and fires the explode event. `damager` is a
    /// weak pointer passed by value through its address, which the call releases; a null one
    /// credits no one. `dt` is not read. The game calls it on the game thread inside the
    /// simulation tick, outside the effect system's simulation.
    pub unsafe fn Explode(
        &mut self,
        damager: *mut crate::types::shared_ptr::WeakPtrGameObject,
        dt: f32,
        instantly_grow_explosion: bool,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                damager: *mut crate::types::shared_ptr::WeakPtrGameObject,
                dt: f32,
                instantly_grow_explosion: bool,
            ) = ::std::mem::transmute(Self::Explode_ADDRESS);
            f(self as *mut Self as _, damager, dt, instantly_grow_explosion)
        }
    }
}
impl std::convert::AsRef<ForcePulse> for ForcePulse {
    fn as_ref(&self) -> &ForcePulse {
        self
    }
}
impl std::convert::AsMut<ForcePulse> for ForcePulse {
    fn as_mut(&mut self) -> &mut ForcePulse {
        self
    }
}
