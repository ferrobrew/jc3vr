#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The sky, the weather, and the fog of the world (`CAtmosphere`).
pub struct Atmosphere {
    _field_0: [u8; 1056],
    pub m_Fog: crate::landscape_manager::FogManager,
}
fn _Atmosphere_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x518], Atmosphere>([0u8; 0x518]);
    }
    unreachable!()
}
impl Atmosphere {}
impl std::convert::AsRef<Atmosphere> for Atmosphere {
    fn as_ref(&self) -> &Atmosphere {
        self
    }
}
impl std::convert::AsMut<Atmosphere> for Atmosphere {
    fn as_mut(&mut self) -> &mut Atmosphere {
        self
    }
}
#[repr(C, align(8))]
/// The fog of the air and of the water (`CFogManager`). `CFogManager::Update` hands both to the render engine
/// once a frame, which stages the water's among its fragment constants: the colour in row 13, whose last
/// component is the density, and the colour's direction in row 44.
pub struct FogManager {
    _field_0: [u8; 192],
    /// The colour of the water's fog while the camera is above the water, waves and all. Black in the shipped
    /// environments.
    pub m_WaterFogAboveColor: [f32; 3],
    /// The colour of the water's fog while the camera is under it.
    pub m_WaterFogBelowColor: [f32; 3],
    pub m_LatestAirFogColor: [f32; 3],
    /// Whichever of the two colours of the water's fog the last update chose.
    pub m_LatestWaterFogColor: [f32; 3],
    /// What the colours are multiplied by for the scene's range of light.
    pub m_HdrMultiplier: f32,
    _field_f4: [u8; 4],
}
fn _FogManager_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xF8], FogManager>([0u8; 0xF8]);
    }
    unreachable!()
}
impl FogManager {}
impl std::convert::AsRef<FogManager> for FogManager {
    fn as_ref(&self) -> &FogManager {
        self
    }
}
impl std::convert::AsMut<FogManager> for FogManager {
    fn as_mut(&mut self) -> &mut FogManager {
        self
    }
}
#[repr(C, align(8))]
/// The landscape manager (`CLandscapeManager`, a `Base::CSingle` singleton), which owns the atmosphere, the
/// terrain, and the vegetation.
pub struct LandscapeManager {
    _field_0: [u8; 288],
    pub m_Atmosphere: *mut crate::landscape_manager::Atmosphere,
}
fn _LandscapeManager_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x128], LandscapeManager>([0u8; 0x128]);
    }
    unreachable!()
}
impl LandscapeManager {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5418079816usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl LandscapeManager {}
impl std::convert::AsRef<LandscapeManager> for LandscapeManager {
    fn as_ref(&self) -> &LandscapeManager {
        self
    }
}
impl std::convert::AsMut<LandscapeManager> for LandscapeManager {
    fn as_mut(&mut self) -> &mut LandscapeManager {
        self
    }
}
