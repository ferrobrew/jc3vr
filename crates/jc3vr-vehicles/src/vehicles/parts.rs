//! A vehicle's parts and their names, as its breakable physics body holds them.

use std::ffi::CStr;

use jc3gi::vehicle::parts::{AdfHashString, PartInstance, PfxBreakable};

/// One of a vehicle's parts.
#[derive(Copy, Clone)]
pub(crate) struct NamedPart<'a> {
    pub(crate) index: u32,
    pub(crate) instance: &'a PartInstance,
    /// The address of the part's [`PartInstance::m_PartProperties`], which identifies it across
    /// ticks and is only compared.
    pub(crate) properties: usize,
    pub(crate) name: &'a str,
    pub(crate) behavior: &'a str,
}

/// The valid parts of `pfx` that have a name.
///
/// # Safety
///
/// `pfx` must be a live vehicle's physics body, on the game thread outside the world update, for as long
/// as the parts are used.
pub(crate) unsafe fn named_parts(pfx: &PfxBreakable) -> impl Iterator<Item = NamedPart<'_>> {
    let present = !pfx.m_PartInstances.is_null() && !pfx.m_ValidPartIndices.is_null();
    let indices = if present {
        // SAFETY: per this function's contract, the body's index array holds as many as it counts.
        unsafe {
            std::slice::from_raw_parts(pfx.m_ValidPartIndices, pfx.m_NumberOfValidParts as usize)
        }
    } else {
        &[]
    };
    indices.iter().filter_map(move |&index| {
        // SAFETY: per this function's contract; every valid index is of a live instance, whose
        // properties are the vehicle's loaded resource's.
        unsafe {
            let instance = &*pfx.m_PartInstances.add(index as usize);
            let properties = instance.m_PartProperties.as_ref()?;
            Some(NamedPart {
                index,
                instance,
                properties: std::ptr::from_ref(properties) as usize,
                name: adf_str(&properties.m_name)?,
                behavior: adf_str(&properties.m_behavior).unwrap_or(""),
            })
        }
    })
}

/// The string of an ADF hash string, `None` when it is null or not UTF-8.
///
/// # Safety
///
/// `s` must belong to a live, loaded ADF resource.
unsafe fn adf_str(s: &AdfHashString) -> Option<&str> {
    if s.m_string.is_null() {
        return None;
    }
    // SAFETY: per this function's contract, the string is terminated.
    unsafe { CStr::from_ptr(s.m_string.cast()) }.to_str().ok()
}
