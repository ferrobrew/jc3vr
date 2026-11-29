//! Starts the injected payload through its `run` export, handing it the install root.
//!
//! `re_utilities_injector::call_remote_export` starts the export's thread without an argument, so
//! the call is made here: the path is written into the target process as a NUL-terminated UTF-16
//! string, and the thread's parameter is the address it landed at. The payload copies it before
//! it does anything else, and the buffer is freed once the thread has finished.

use std::{os::windows::ffi::OsStrExt, path::Path, ptr::NonNull, time::Duration};

use anyhow::Context;
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HANDLE, HMODULE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::{
            Diagnostics::Debug::WriteProcessMemory,
            LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, GetProcAddress, LoadLibraryExW},
            Memory::{
                MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx,
            },
            Threading::{CreateRemoteThread, WaitForSingleObject},
        },
    },
    core::{HSTRING, Owned, s},
};

/// The export that starts the payload.
const RUN_EXPORT: &str = "run";

/// Calls the payload's `run` export in `process` with `install_root` as its argument and waits up to
/// `timeout` for it to return.
///
/// `payload_path` is the payload's loaded copy, whose mapped image sits at `payload_base` in the
/// target.
pub(crate) fn run_payload(
    process: HANDLE,
    payload_base: NonNull<u8>,
    payload_path: &Path,
    install_root: &Path,
    timeout: Duration,
) -> anyhow::Result<()> {
    let export = remote_export(payload_base, payload_path)?;
    let buffer = RemoteString::write(process, install_root)?;

    // SAFETY: `export` is the address of `run` in the target's mapped image, whose signature takes
    // one pointer and returns nothing; a thread start routine takes one pointer and returns a
    // `u32`, and the payload's routine returns without reading the result.
    let thread = unsafe {
        CreateRemoteThread(
            process,
            None,
            0,
            Some(std::mem::transmute::<
                *const u8,
                unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
            >(export)),
            Some(buffer.address.as_ptr().cast_const()),
            0,
            None,
        )
    }
    .context("injector: could not start the payload's thread")?;
    let thread = unsafe { Owned::new(thread) };

    let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: `thread` is a live thread handle.
    let result = unsafe { WaitForSingleObject(*thread, millis) };
    match result {
        WAIT_OBJECT_0 => {
            buffer.free();
            Ok(())
        }
        // The thread may still read the buffer, so it stays allocated.
        WAIT_TIMEOUT => {
            std::mem::forget(buffer);
            anyhow::bail!("injector: the payload did not finish starting within {timeout:?}")
        }
        other => {
            std::mem::forget(buffer);
            anyhow::bail!(
                "injector: waiting for the payload's thread failed with code {}",
                other.0
            )
        }
    }
}

/// The address of the `run` export in the target: the export's offset in a local copy of the image,
/// added to the image's base in the target.
fn remote_export(payload_base: NonNull<u8>, payload_path: &Path) -> anyhow::Result<*const u8> {
    // SAFETY: the image is mapped without resolving its imports or running any of its code, and
    // only to read an export's offset.
    let local = unsafe {
        LoadLibraryExW(
            &HSTRING::from(payload_path),
            None,
            DONT_RESOLVE_DLL_REFERENCES,
        )
    }
    .with_context(|| {
        format!(
            "injector: could not map {} to find the {RUN_EXPORT} export",
            payload_path.display()
        )
    })?;
    let offset = export_offset(local);
    // SAFETY: `local` was just mapped here and nothing refers to it. Keeping it mapped would hold
    // the loaded copy open against the next reload.
    unsafe { FreeLibrary(local) }.ok();
    let offset = offset?;
    Ok((payload_base.as_ptr() as usize + offset) as *const u8)
}

fn export_offset(local: HMODULE) -> anyhow::Result<usize> {
    // SAFETY: `local` is a mapped module and the name is NUL-terminated.
    let address = unsafe { GetProcAddress(local, s!("run")) }
        .with_context(|| format!("injector: the payload has no {RUN_EXPORT} export"))?;
    Ok(address as usize - local.0 as usize)
}

/// A NUL-terminated UTF-16 string in the target process.
struct RemoteString {
    process: HANDLE,
    address: NonNull<std::ffi::c_void>,
}

impl RemoteString {
    fn write(process: HANDLE, text: &Path) -> anyhow::Result<Self> {
        let units: Vec<u16> = text.as_os_str().encode_wide().chain(Some(0)).collect();
        let bytes = units.len() * size_of::<u16>();
        // SAFETY: a fresh allocation in the target.
        let address = unsafe {
            VirtualAllocEx(
                process,
                None,
                bytes,
                MEM_RESERVE | MEM_COMMIT,
                PAGE_READWRITE,
            )
        };
        let address = NonNull::new(address)
            .context("injector: could not allocate the install root's path in the target")?;
        let buffer = Self { process, address };
        // SAFETY: `units` holds `bytes` bytes, and the allocation is that large.
        unsafe {
            WriteProcessMemory(
                process,
                address.as_ptr(),
                units.as_ptr().cast(),
                bytes,
                None,
            )
        }
        .context("injector: could not write the install root's path into the target")?;
        Ok(buffer)
    }

    fn free(self) {
        drop(self);
    }
}

impl Drop for RemoteString {
    fn drop(&mut self) {
        // SAFETY: the allocation is ours and nothing in the target reads it any more.
        unsafe { VirtualFreeEx(self.process, self.address.as_ptr(), 0, MEM_RELEASE) }.ok();
    }
}
