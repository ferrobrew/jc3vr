#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The parachute's game object (`CParachuteObject`), held in its wearer's inventory
/// ([`Inventory::m_Parachute`](crate::character::inventory::Inventory::m_Parachute)).
pub struct ParachuteObject {
    pub base: crate::skeletal_animated_object::SkeletalAnimatedObject,
}
fn _ParachuteObject_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x568], ParachuteObject>([0u8; 0x568]);
    }
    unreachable!()
}
impl ParachuteObject {}
impl std::convert::AsRef<crate::skeletal_animated_object::SkeletalAnimatedObject>
for ParachuteObject {
    fn as_ref(&self) -> &crate::skeletal_animated_object::SkeletalAnimatedObject {
        &self.base
    }
}
impl std::convert::AsMut<crate::skeletal_animated_object::SkeletalAnimatedObject>
for ParachuteObject {
    fn as_mut(
        &mut self,
    ) -> &mut crate::skeletal_animated_object::SkeletalAnimatedObject {
        &mut self.base
    }
}
impl std::convert::AsRef<ParachuteObject> for ParachuteObject {
    fn as_ref(&self) -> &ParachuteObject {
        self
    }
}
impl std::convert::AsMut<ParachuteObject> for ParachuteObject {
    fn as_mut(&mut self) -> &mut ParachuteObject {
        self
    }
}
#[repr(C, align(8))]
/// A skeletal animated object (`CSkeletalAnimatedObject`): a game object with an animated model of
/// its own. Its render blocks are drawn with each model instance's embedded render-block-instance
/// info, as a character's are. The gear a character wears is such an object: the wingsuit
/// ([`WingsuitObject`](crate::skeletal_animated_object::WingsuitObject)) and the parachute ([`ParachuteObject`](crate::skeletal_animated_object::ParachuteObject)), held in the wearer's inventory and
/// posed from the wearer's skeleton (`NWingsuitObjectControl::SyncBones` and
/// `NParachuteObjectControl::SyncBones`).
pub struct SkeletalAnimatedObject {
    _field_0: [u8; 808],
    /// The object's animated model. `CSkeletalAnimatedObject::Init` loads its models into the
    /// model-instance slots ([`AnimatedModel::m_ModelInstances`](crate::character::character::AnimatedModel::m_ModelInstances)) and marks their general render
    /// blocks skinned, so that they draw through a bone palette.
    pub m_AnimatedModel: crate::character::character::AnimatedModel,
}
fn _SkeletalAnimatedObject_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x568], SkeletalAnimatedObject>([0u8; 0x568]);
    }
    unreachable!()
}
impl SkeletalAnimatedObject {}
impl std::convert::AsRef<SkeletalAnimatedObject> for SkeletalAnimatedObject {
    fn as_ref(&self) -> &SkeletalAnimatedObject {
        self
    }
}
impl std::convert::AsMut<SkeletalAnimatedObject> for SkeletalAnimatedObject {
    fn as_mut(&mut self) -> &mut SkeletalAnimatedObject {
        self
    }
}
#[repr(C, align(8))]
/// The wingsuit's game object (`CWingsuitObject`), held in its wearer's inventory
/// ([`Inventory::m_Wingsuit`](crate::character::inventory::Inventory::m_Wingsuit)). While the wearer flies
/// it, `NWingsuitObjectControl::SyncBones` poses its skeleton from the wearer's: each of its bones
/// takes the transform of the wearer's bone of the same name.
pub struct WingsuitObject {
    pub base: crate::skeletal_animated_object::SkeletalAnimatedObject,
    _field_568: [u8; 1504],
    /// The wingsuit's guns, the boost wingsuit's: `CWingsuitObject::Init` finds the weapon objects
    /// its properties name (two object ids, either of which may be empty) and appends each it
    /// finds, `CWingsuitObject::GetWeapon` indexes it by gun, and the destructor releases it. Empty
    /// for a wingsuit without guns. Each gun is a weapon object of its own, drawn as a weapon's
    /// guns and model parts are.
    pub m_Weapons: crate::types::std_vector::Vector<
        crate::types::shared_ptr::SharedPtr<crate::equipment::weapon::WeaponBase>,
    >,
}
fn _WingsuitObject_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xB68], WingsuitObject>([0u8; 0xB68]);
    }
    unreachable!()
}
impl WingsuitObject {}
impl std::convert::AsRef<crate::skeletal_animated_object::SkeletalAnimatedObject>
for WingsuitObject {
    fn as_ref(&self) -> &crate::skeletal_animated_object::SkeletalAnimatedObject {
        &self.base
    }
}
impl std::convert::AsMut<crate::skeletal_animated_object::SkeletalAnimatedObject>
for WingsuitObject {
    fn as_mut(
        &mut self,
    ) -> &mut crate::skeletal_animated_object::SkeletalAnimatedObject {
        &mut self.base
    }
}
impl std::convert::AsRef<WingsuitObject> for WingsuitObject {
    fn as_ref(&self) -> &WingsuitObject {
        self
    }
}
impl std::convert::AsMut<WingsuitObject> for WingsuitObject {
    fn as_mut(&mut self) -> &mut WingsuitObject {
        self
    }
}
