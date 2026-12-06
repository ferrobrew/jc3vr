//! The injector loads the payload into a running or newly spawned Just Cause 3.
//!
//! Usage: `jc3vr_injector [--eject | --reload | --spawn EXE [--jc3boot DLL]] [--root DIR]`. The
//! payload loads its shipped files from `DIR`, which defaults to the current directory
//! (`docs/mod/tuning.md`, "Install layout").

mod remote_run;

use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    ptr::NonNull,
    time::{Duration, Instant},
};

use anyhow::Context;
use re_utilities_injector as injector;
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        System::{
            Diagnostics::{
                Debug::ReadProcessMemory,
                ToolHelp::{
                    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW,
                    TH32CS_SNAPMODULE,
                },
            },
            Threading::{
                GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
                ResumeThread, TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::Owned,
};

/// The export the injector calls to ask a loaded payload to shut itself down.
const EJECT_EXPORT: &str = "eject";

/// How long the injector waits for a requested ejection to unmap the payload.
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(30);

/// How often the injector re-checks the module list while waiting for the payload to unload.
const UNLOAD_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How long the injector keeps watching the target after the payload's image leaves it.
///
/// The teardown runs on a game thread, and the module leaves the list before the process settles,
/// so a crash caused by that teardown lands shortly after the image is gone. This window only
/// makes the exit visible while the injector is still watching; it says nothing about the
/// process's later lifetime.
const UNLOAD_SETTLE: Duration = Duration::from_millis(250);

/// `STILL_ACTIVE`, the exit code `GetExitCodeProcess` reports for a running process.
const STILL_ACTIVE: u32 = 259;

/// How long a remote export call may take before the injector gives up on it.
const REMOTE_EXPORT_TIMEOUT: Duration = Duration::from_secs(10);

/// The bytes of a PE DOS header that carry the offset of the NT headers.
const DOS_HEADER_LEN: usize = 0x40;

/// Enough of a PE NT header to reach `SizeOfImage`.
const NT_HEADER_LEN: usize = 0x60;

/// How many times a stale module snapshot is retaken before the lookup gives up.
const MODULE_SNAPSHOT_ATTEMPTS: u32 = 3;

/// `ERROR_NO_MORE_FILES`, the end of a `Module32NextW` walk.
const ERROR_NO_MORE_FILES: u32 = 18;

/// `ERROR_BAD_LENGTH`, reported when the module list changed while it was snapshotted.
const ERROR_BAD_LENGTH: u32 = 24;

/// `ERROR_SHARING_VIOLATION`, reported when a file another handle holds is replaced.
const ERROR_SHARING_VIOLATION: i32 = 32;

/// How long the injector retries a sharing violation on the payload's loaded copy.
const SHARING_RETRY_TIMEOUT: Duration = Duration::from_secs(2);

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let options = Options::parse(std::env::args().skip(1))?;

    let install_root = resolve_install_root(options.root.as_deref())?;
    let payload_name = "jc3vr_payload.dll".to_string();
    let file_name = "JustCause3.exe".to_string();

    let payload_path = std::env::current_exe()?
        .parent()
        .context("injector: could not find the injector's directory")?
        .join(payload_name);
    let loaded_path = loaded_payload_path(&payload_path)
        .context("injector: the payload's path has no file stem and extension")?;

    if let Some(executable) = &options.spawn {
        return spawn_game(
            executable,
            options.jc3boot.as_deref(),
            &payload_path,
            &install_root,
        );
    }

    let mut processes = injector::get_processes_by_name(&file_name)?;
    if processes.is_empty() {
        return Err(anyhow::anyhow!("injector: no {file_name} process found"));
    }
    let (pid, handle) = processes.remove(0);

    let loaded_module = remote_module_base(pid, &loaded_path)?;
    let plan = plan(options.action, loaded_module.is_some());

    if plan == Plan::AlreadyLoaded {
        return Err(anyhow::anyhow!(
            "injector: the payload is already loaded in process {pid}; pass --reload to eject and \
             inject it again, or --eject to unload it"
        ));
    }
    if plan == Plan::NothingLoaded {
        tracing::info!("injector: the payload is not loaded in process {pid}; nothing to eject");
        return Ok(());
    }
    if matches!(plan, Plan::EjectThenStop | Plan::EjectThenInject) {
        if let Some(module) = &loaded_module {
            eject_and_wait(*handle, module, pid, &loaded_path)?;
        }
        if plan == Plan::EjectThenStop {
            tracing::info!("injector: ejected the payload from process {pid}");
            return Ok(());
        }
    }

    start_payload(*handle, pid, &payload_path, &loaded_path, &install_root)?;
    drop(handle);
    Ok(())
}

fn start_payload(
    handle: HANDLE,
    pid: u32,
    payload_path: &Path,
    loaded_path: &Path,
    install_root: &Path,
) -> anyhow::Result<()> {
    tracing::info!("injector: injecting into process {pid}");
    let payload_path = inject_retrying_sharing(handle, payload_path)?;

    tracing::info!("injector: running the payload");
    let payload_base = injector::get_remote_module_base(pid, &payload_path)
        .context("injector: could not find the payload's base")?
        .context("injector: the payload's base is null")?;
    remote_run::run_payload(
        handle,
        payload_base,
        &payload_path,
        install_root,
        REMOTE_EXPORT_TIMEOUT,
    )?;
    // A payload that cannot start (a tuning file missing or invalid) unloads itself before the
    // call returns.
    if remote_module_base(pid, loaded_path)?.is_none() {
        anyhow::bail!(
            "injector: the payload stopped its startup and unloaded itself; the session log says \
             why"
        );
    }

    Ok(())
}

fn spawn_game(
    executable: &Path,
    jc3boot: Option<&Path>,
    payload_path: &Path,
    install_root: &Path,
) -> anyhow::Result<()> {
    let executable = std::path::absolute(executable).with_context(|| {
        format!(
            "injector: could not resolve executable {}",
            executable.display()
        )
    })?;
    let game_dir = executable
        .parent()
        .context("injector: the executable has no parent directory")?;
    let jc3boot = jc3boot
        .map(std::path::absolute)
        .transpose()
        .context("injector: could not resolve the jc3boot path")?;
    if let Some(path) = &jc3boot {
        let boot_loaded = loaded_payload_path(path)
            .context("injector: the jc3boot path has no file stem and extension")?;
        let vr_loaded = loaded_payload_path(payload_path)
            .context("injector: the payload path has no file stem and extension")?;
        if boot_loaded
            .file_name()
            .unwrap()
            .to_string_lossy()
            .eq_ignore_ascii_case(&vr_loaded.file_name().unwrap().to_string_lossy())
        {
            anyhow::bail!("injector: jc3boot and jc3vr have conflicting loaded DLL names");
        }
    }
    let pi = injector::spawn::arbitrary_process(
        game_dir,
        &executable,
        std::iter::empty(),
        std::iter::empty(),
        true,
    )
    .with_context(|| format!("injector: could not spawn {}", executable.display()))?;
    let startup = (|| -> anyhow::Result<()> {
        if let Some(path) = &jc3boot {
            tracing::info!("injector: starting jc3boot in process {}", pi.process_id);
            let loaded = inject_retrying_sharing(*pi.process, path)
                .context("injector: could not inject jc3boot")?;
            let module = remote_module_base(pi.process_id, &loaded)?
                .context("injector: jc3boot did not load")?;
            injector::call_remote_export(
                *pi.process,
                module.base,
                "run",
                Some(REMOTE_EXPORT_TIMEOUT),
            )
            .context("injector: could not start jc3boot")?;
            if remote_module_base(pi.process_id, &loaded)?.is_none() {
                anyhow::bail!("injector: jc3boot unloaded during startup");
            }
        }
        let loaded = loaded_payload_path(payload_path)
            .context("injector: the payload path has no file stem and extension")?;
        start_payload(
            *pi.process,
            pi.process_id,
            payload_path,
            &loaded,
            install_root,
        )?;
        if let ProcessStatus::Exited(code) = process_status(*pi.process)? {
            return Err(process_exited(pi.process_id, code, "during startup"));
        }
        // SAFETY: the primary thread handle belongs to the suspended child.
        let previous = unsafe { ResumeThread(*pi.thread) };
        if previous == u32::MAX {
            return Err(windows::core::Error::from_thread())
                .context("injector: could not resume the game");
        }
        if previous != 1 {
            anyhow::bail!("injector: unexpected game thread suspend count {previous}");
        }
        Ok(())
    })();
    match startup {
        Ok(()) => {}
        Err(error) => {
            // SAFETY: this handle refers only to the child created above.
            if let Err(termination) = unsafe { TerminateProcess(*pi.process, 1) }
                && !matches!(process_status(*pi.process), Ok(ProcessStatus::Exited(_)))
            {
                return Err(error.context(format!(
                    "injector: could not terminate spawned process {}: {termination}",
                    pi.process_id
                )));
            }
            // SAFETY: the child process handle remains open until termination completes.
            let wait = unsafe { WaitForSingleObject(*pi.process, INFINITE) };
            if wait != WAIT_OBJECT_0 {
                return Err(error.context(format!(
                    "injector: waiting for terminated process {} failed with code {}",
                    pi.process_id, wait.0
                )));
            }
            return Err(error);
        }
    };
    // The launcher service owns the game container.
    // SAFETY: the child process handle remains open until this wait completes.
    let result = unsafe { WaitForSingleObject(*pi.process, INFINITE) };
    if result != WAIT_OBJECT_0 {
        anyhow::bail!(
            "injector: waiting for spawned process {} failed with code {}",
            pi.process_id,
            result.0
        );
    }
    spawned_exit_result(pi.process_id, process_status(*pi.process))
}

fn spawned_exit_result(pid: u32, status: anyhow::Result<ProcessStatus>) -> anyhow::Result<()> {
    match status {
        Ok(ProcessStatus::Exited(0)) => Ok(()),
        Ok(status) => {
            // The process handle was signalled, so STILL_ACTIVE is an actual exit code here.
            let code = match status {
                ProcessStatus::Alive => STILL_ACTIVE,
                ProcessStatus::Exited(code) => code,
            };
            Err(anyhow::anyhow!(
                "injector: spawned process {pid} exited with code 0x{code:08X}"
            ))
        }
        Err(error) => Err(error),
    }
}

/// Injects the payload, retrying while the copy to its loaded name meets a sharing violation.
///
/// Right after an ejection, Wine can keep the previous image's file open for a moment after the
/// module has left the module list, and the copy that replaces it fails until it lets go.
fn inject_retrying_sharing(handle: HANDLE, payload_path: &Path) -> anyhow::Result<PathBuf> {
    let started = Instant::now();
    loop {
        match injector::inject(handle, payload_path) {
            Ok(path) => return Ok(path),
            Err(injector::Error::Io { source, .. })
                if source.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
                    && started.elapsed() < SHARING_RETRY_TIMEOUT =>
            {
                tracing::info!("injector: the loaded payload's file is still in use; retrying");
                std::thread::sleep(UNLOAD_POLL_INTERVAL);
            }
            Err(error) => return Err(error).context("injector: could not inject"),
        }
    }
}

/// Asks the loaded payload to shut down and waits for its image to leave the process.
///
/// The request is only a signal: the game thread performs the teardown, and the module stays mapped
/// until that thread finishes. The injector never forces the unload itself, because a pinned module
/// has live threads the process would fault on.
fn eject_and_wait(
    handle: HANDLE,
    module: &RemoteModule,
    pid: u32,
    loaded_path: &Path,
) -> anyhow::Result<()> {
    verify_mapped_image(handle, module, pid)?;
    let observer = open_process_observer(pid)?;

    tracing::info!("injector: requesting ejection from process {pid}");
    if let Err(error) = injector::call_remote_export(
        handle,
        module.base,
        EJECT_EXPORT,
        Some(REMOTE_EXPORT_TIMEOUT),
    ) {
        // The export is resolved from the mapped image's own file, so an absent export means the
        // mapped build predates it: the payload's in-game eject hotkey is the only way out.
        if matches!(
            &error,
            injector::Error::Windows(injector::WindowsError::ExportNotFound { .. })
        ) {
            return Err(anyhow::anyhow!(
                "injector: the payload loaded in process {pid} has no {EJECT_EXPORT} export; \
                 press F5 in game to eject it, then run the injector again"
            ));
        }
        return Err(anyhow::anyhow!(
            "injector: could not request the payload's ejection: {error}"
        ));
    }

    tracing::info!("injector: waiting for the payload to unload");
    wait_until_unloaded(
        || {
            if let ProcessStatus::Exited(code) = process_status(*observer)? {
                return Err(process_exited(
                    pid,
                    code,
                    "while waiting for the payload to unload",
                ));
            }
            remote_module_base(pid, loaded_path).map(|module| module.is_some())
        },
        UNLOAD_TIMEOUT,
        UNLOAD_POLL_INTERVAL,
    )?;

    std::thread::sleep(UNLOAD_SETTLE);
    match process_status(*observer)? {
        ProcessStatus::Alive => {
            tracing::info!("injector: process {pid} is still alive after the payload unloaded");
            Ok(())
        }
        ProcessStatus::Exited(code) => Err(process_exited(pid, code, "after the payload unloaded")),
    }
}

/// Whether the target process is still running, and its exit code once it is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcessStatus {
    /// The process is still running.
    Alive,
    /// The process has exited with this code.
    Exited(u32),
}

fn classify_process_status(exit_code: u32) -> ProcessStatus {
    if exit_code == STILL_ACTIVE {
        ProcessStatus::Alive
    } else {
        ProcessStatus::Exited(exit_code)
    }
}

/// Opens a handle that survives the target's exit, so its exit code stays readable.
fn open_process_observer(pid: u32) -> anyhow::Result<Owned<HANDLE>> {
    // SAFETY: the handle is owned and closed on drop; the access right is the least that
    // `GetExitCodeProcess` accepts.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .with_context(|| format!("injector: could not open process {pid} to watch its exit status"))
        .map(|handle| unsafe { Owned::new(handle) })
}

fn process_status(handle: HANDLE) -> anyhow::Result<ProcessStatus> {
    let mut exit_code = 0u32;
    // SAFETY: `handle` is a live process handle with query access, and `exit_code` is a valid
    // out-parameter.
    unsafe { GetExitCodeProcess(handle, &mut exit_code) }
        .context("injector: could not read the target's exit code")?;
    Ok(classify_process_status(exit_code))
}

fn process_exited(pid: u32, code: u32, when: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "injector: process {pid} exited with code 0x{code:08X} {when}; the payload's absence from \
         the module list is not evidence of a clean teardown"
    )
}

/// A module mapped into the target process, with the path the loader recorded for it.
struct RemoteModule {
    base: NonNull<u8>,
    path: PathBuf,
}

/// Resolves the module mapped under `loaded_path`'s name, or `None` if nothing is mapped.
///
/// The module list is authoritative even when the file the image was loaded from is gone, which a
/// path lookup cannot prove: it canonicalizes the path, so a deleted file reads as "not loaded".
fn remote_module_base(pid: u32, loaded_path: &Path) -> anyhow::Result<Option<RemoteModule>> {
    let loaded_name = loaded_path
        .file_name()
        .context("injector: the payload's loaded path has no file name")?
        .to_string_lossy();

    for _ in 0..MODULE_SNAPSHOT_ATTEMPTS {
        match find_remote_module(pid, &loaded_name)? {
            Lookup::Found(module) => return Ok(Some(module)),
            Lookup::Absent => return Ok(None),
            Lookup::Stale => {}
        }
    }
    Err(anyhow::anyhow!(
        "injector: the module list of process {pid} kept changing while it was read"
    ))
}

/// What one pass over the module list found.
enum Lookup {
    /// The payload is mapped here.
    Found(RemoteModule),
    /// The walk reached the end of the list without a match.
    Absent,
    /// The snapshot went stale mid-read, so it must be retaken.
    Stale,
}

/// One pass over the module list.
///
/// Only an exhausted walk counts as absence: any other enumeration failure is propagated, because
/// a list that could not be read says nothing about what is mapped.
fn find_remote_module(pid: u32, loaded_name: &str) -> anyhow::Result<Lookup> {
    // SAFETY: the snapshot handle is owned and closed on drop; each entry is a plain copy filled in
    // by the API before it is read.
    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid) {
            Ok(snapshot) => Owned::new(snapshot),
            Err(error) => return module_list_failure(pid, error),
        };
        let mut entry = MODULEENTRY32W {
            dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        if let Err(error) = Module32FirstW(*snapshot, &mut entry) {
            return module_list_failure(pid, error);
        }
        loop {
            if let Some(module) = matching_module(&entry, pid, loaded_name)? {
                return Ok(Lookup::Found(module));
            }
            if let Err(error) = Module32NextW(*snapshot, &mut entry) {
                return match classify_module_list_error(error.code().0) {
                    ModuleListError::End => Ok(Lookup::Absent),
                    ModuleListError::Stale => Ok(Lookup::Stale),
                    ModuleListError::Other => Err(anyhow::Error::new(error).context(format!(
                        "injector: could not enumerate the modules of process {pid}"
                    ))),
                };
            }
        }
    }
}

/// Maps a snapshot failure to a retry or an error, never to an empty list.
fn module_list_failure(pid: u32, error: windows::core::Error) -> anyhow::Result<Lookup> {
    match classify_module_list_error(error.code().0) {
        ModuleListError::Stale => Ok(Lookup::Stale),
        ModuleListError::End | ModuleListError::Other => Err(anyhow::Error::new(error).context(
            format!("injector: could not read the modules of process {pid}"),
        )),
    }
}

fn matching_module(
    entry: &MODULEENTRY32W,
    pid: u32,
    loaded_name: &str,
) -> anyhow::Result<Option<RemoteModule>> {
    let len = entry
        .szModule
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(entry.szModule.len());
    if !String::from_utf16_lossy(&entry.szModule[..len]).eq_ignore_ascii_case(loaded_name) {
        return Ok(None);
    }
    let Some(base) = NonNull::new(entry.modBaseAddr) else {
        anyhow::bail!(
            "injector: the module list of process {pid} has {loaded_name} without a base address"
        );
    };
    let path_len = entry
        .szExePath
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(entry.szExePath.len());
    let path = PathBuf::from(String::from_utf16_lossy(&entry.szExePath[..path_len]));
    Ok(Some(RemoteModule { base, path }))
}

/// How a failure from the module enumeration is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModuleListError {
    /// The walk reached the end of the list.
    End,
    /// The snapshot changed while it was read and must be retaken.
    Stale,
    /// Any other failure.
    Other,
}

/// Classifies a `windows` error code from the module enumeration.
fn classify_module_list_error(code: i32) -> ModuleListError {
    let code = code as u32;
    // Win32 errors surface as `HRESULT_FROM_WIN32`: `0x8007_0000 | code`.
    if code & 0xFFFF_0000 != 0x8007_0000 {
        return ModuleListError::Other;
    }
    match code & 0xFFFF {
        ERROR_NO_MORE_FILES => ModuleListError::End,
        ERROR_BAD_LENGTH => ModuleListError::Stale,
        _ => ModuleListError::Other,
    }
}

/// Fails unless the image mapped at `module` is the build on disk at the path the loader recorded.
///
/// Remote exports are resolved from that file, so a file replaced under a live image would send the
/// call to an address that means something else in the mapped build.
fn verify_mapped_image(handle: HANDLE, module: &RemoteModule, pid: u32) -> anyhow::Result<()> {
    let local = local_pe_identity(&module.path)?;
    let remote = remote_pe_identity(handle, module.base)?;
    if local.is_some() && local == remote {
        return Ok(());
    }
    Err(anyhow::anyhow!(
        "injector: the payload mapped in process {pid} is not the build at {}; press F5 in game \
         to eject it, then run the injector again (the injector does not call into a mismatched \
         image)",
        module.path.display()
    ))
}

/// The fields that identify a PE build, compared between the mapped image and its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PeIdentity {
    timestamp: u32,
    size_of_image: u32,
}

fn local_pe_identity(path: &Path) -> anyhow::Result<Option<PeIdentity>> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("injector: could not open {}", path.display()))?;
    let mut dos = [0u8; DOS_HEADER_LEN];
    if file.read_exact(&mut dos).is_err() {
        return Ok(None);
    }
    let Some(nt_offset) = nt_offset(&dos) else {
        return Ok(None);
    };
    if file.seek(SeekFrom::Start(nt_offset as u64)).is_err() {
        return Ok(None);
    }
    let mut nt = [0u8; NT_HEADER_LEN];
    if file.read_exact(&mut nt).is_err() {
        return Ok(None);
    }
    Ok(pe_identity(&nt))
}

fn remote_pe_identity(handle: HANDLE, base: NonNull<u8>) -> anyhow::Result<Option<PeIdentity>> {
    let base = base.as_ptr();
    let mut dos = [0u8; DOS_HEADER_LEN];
    read_remote(handle, base, &mut dos)?;
    let Some(nt_offset) = nt_offset(&dos) else {
        return Ok(None);
    };
    let mut nt = [0u8; NT_HEADER_LEN];
    read_remote(handle, base.wrapping_add(nt_offset), &mut nt)?;
    Ok(pe_identity(&nt))
}

fn read_remote(handle: HANDLE, address: *const u8, buffer: &mut [u8]) -> anyhow::Result<()> {
    // SAFETY: the buffer is writable for its whole length, and the API reports an unreadable source
    // range as an error instead of writing past the buffer.
    unsafe {
        ReadProcessMemory(
            handle,
            address.cast(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            None,
        )
        .with_context(|| format!("injector: could not read process memory at {address:p}"))?;
    }
    Ok(())
}

fn nt_offset(dos: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(dos.get(0x3C..0x40)?.try_into().ok()?) as usize)
}

fn pe_identity(nt: &[u8]) -> Option<PeIdentity> {
    if nt.get(..4)? != b"PE\0\0" {
        return None;
    }
    Some(PeIdentity {
        timestamp: u32::from_le_bytes(nt.get(8..12)?.try_into().ok()?),
        // `SizeOfImage` sits at the same offset of the optional header in PE32 and PE32+.
        size_of_image: u32::from_le_bytes(nt.get(80..84)?.try_into().ok()?),
    })
}

/// The path the loader maps the payload from: the injector's copy under a `_loaded` name, which is
/// what a reload can replace while the running image keeps its file.
fn loaded_payload_path(payload_path: &Path) -> Option<PathBuf> {
    let stem = payload_path.file_stem()?.to_str()?;
    let extension = payload_path.extension()?.to_str()?;
    Some(payload_path.with_file_name(format!("{stem}_loaded.{extension}")))
}

/// Polls `is_loaded` until the module is absent, or the timeout expires.
fn wait_until_unloaded(
    mut is_loaded: impl FnMut() -> anyhow::Result<bool>,
    timeout: Duration,
    interval: Duration,
) -> anyhow::Result<()> {
    let started = Instant::now();
    loop {
        if !is_loaded()? {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            return Err(anyhow::anyhow!(
                "injector: the payload is still loaded {timeout:?} after the eject request; \
                 restart the game before injecting again (the injector does not force the unload)"
            ));
        }
        std::thread::sleep(interval);
    }
}

/// The command line.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    /// What to do with the payload.
    action: Action,
    /// The install root to hand the payload, instead of the current directory.
    root: Option<PathBuf>,
    /// Start a new suspended game instead of finding an existing one.
    spawn: Option<PathBuf>,
    /// The optional jc3boot payload to start before jc3vr.
    jc3boot: Option<PathBuf>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> anyhow::Result<Self> {
        let mut options = Self {
            action: Action::Inject,
            root: None,
            spawn: None,
            jc3boot: None,
        };
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--eject" => options.action = choose_action(options.action, Action::Eject)?,
                "--reload" => options.action = choose_action(options.action, Action::Reload)?,
                "--spawn" | "--jc3boot" => {
                    let value = args
                        .next()
                        .filter(|value| !value.is_empty() && !value.starts_with("--"))
                        .with_context(|| format!("injector: {arg} needs a path"))?;
                    let target = if arg == "--spawn" {
                        &mut options.spawn
                    } else {
                        &mut options.jc3boot
                    };
                    if target.replace(PathBuf::from(value)).is_some() {
                        anyhow::bail!("injector: {arg} may only be specified once");
                    }
                }
                "--root" => {
                    let dir = args.next().context("injector: --root needs a directory")?;
                    options.root = Some(PathBuf::from(dir));
                }
                other => anyhow::bail!(
                    "injector: unknown argument {other:?}; usage: jc3vr_injector \
                     [--eject | --reload | --spawn EXE [--jc3boot DLL]] [--root DIR]"
                ),
            }
        }
        if options.spawn.is_some() && options.action != Action::Inject {
            anyhow::bail!("injector: --spawn cannot be combined with --eject or --reload");
        }
        if options.jc3boot.is_some() && options.spawn.is_none() {
            anyhow::bail!("injector: --jc3boot requires --spawn");
        }
        Ok(options)
    }
}

/// The absolute install root the payload loads its shipped files from: `--root`'s directory, or the
/// current directory, which is the workspace under `cargo run` and the folder holding the injector
/// and its `data/` in a shipped package. A relative `--root` is taken from the current directory
/// too. Under wine the current directory is already a Windows path, which the game process opens
/// as it is.
fn resolve_install_root(requested: Option<&Path>) -> anyhow::Result<PathBuf> {
    let requested = requested.unwrap_or(Path::new("."));
    let root = std::path::absolute(requested).with_context(|| {
        format!(
            "injector: could not resolve the install root {}",
            requested.display()
        )
    })?;
    if !root.is_dir() {
        anyhow::bail!(
            "injector: {}: the install root is missing; run the injector from the folder that \
             holds `data`, or pass --root",
            root.display()
        );
    }
    Ok(root)
}

/// The action an `--eject` or `--reload` flag asks for, rejecting a conflicting one.
fn choose_action(current: Action, requested: Action) -> anyhow::Result<Action> {
    if current == requested {
        return Ok(current);
    }
    if current != Action::Inject {
        anyhow::bail!("injector: --eject and --reload are mutually exclusive");
    }
    Ok(requested)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// Inject the payload, refusing if it is already loaded.
    Inject,
    /// Eject the payload, if it is loaded.
    Eject,
    /// Eject the payload if it is loaded, then inject it again.
    Reload,
}

/// What the injector does once it knows whether the payload is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    /// Nothing is loaded; inject.
    Inject,
    /// Something is loaded and a plain inject would collide with it.
    AlreadyLoaded,
    /// An eject was asked for and nothing is loaded.
    NothingLoaded,
    /// Eject and stop there.
    EjectThenStop,
    /// Eject, wait for the unload, then inject.
    EjectThenInject,
}

/// Decides the injector's course from the requested action and whether the payload is loaded.
fn plan(action: Action, loaded: bool) -> Plan {
    match (action, loaded) {
        (Action::Inject, false) | (Action::Reload, false) => Plan::Inject,
        (Action::Inject, true) => Plan::AlreadyLoaded,
        (Action::Eject, false) => Plan::NothingLoaded,
        (Action::Eject, true) => Plan::EjectThenStop,
        (Action::Reload, true) => Plan::EjectThenInject,
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn parse(args: &[&str]) -> anyhow::Result<Options> {
        Options::parse(args.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn the_default_options_inject_and_reject_unknown_arguments() {
        assert_eq!(
            parse(&[]).unwrap(),
            Options {
                action: Action::Inject,
                root: None,
                spawn: None,
                jc3boot: None,
            }
        );
        assert!(parse(&["--frobnicate"]).is_err());
    }

    #[test]
    fn spawn_and_jc3boot_options_are_validated() {
        let options = parse(&[
            "--jc3boot",
            "boot.dll",
            "--spawn",
            "game.exe",
            "--root",
            "mod",
        ])
        .unwrap();
        assert_eq!(options.spawn, Some(PathBuf::from("game.exe")));
        assert_eq!(options.jc3boot, Some(PathBuf::from("boot.dll")));
        for args in [
            &["--spawn"][..],
            &["--jc3boot"],
            &["--spawn", "--reload"],
            &["--spawn", ""],
            &["--jc3boot", "boot.dll"],
            &["--spawn", "game.exe", "--eject"],
            &["--reload", "--spawn", "game.exe"],
            &["--spawn", "a", "--spawn", "b"],
            &["--spawn", "a", "--jc3boot", "a", "--jc3boot", "b"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn the_install_root_defaults_to_the_current_directory_and_can_be_named() {
        assert_eq!(parse(&[]).unwrap().root, None);
        assert_eq!(
            parse(&["--reload", "--root", "D:\\mod"]).unwrap().root,
            Some(PathBuf::from("D:\\mod"))
        );
        assert!(parse(&["--root"]).is_err());
    }

    #[test]
    fn a_missing_install_root_is_named_in_the_error() {
        let missing = std::env::temp_dir().join(format!("jc3vr-no-root-{}", std::process::id()));
        let error = resolve_install_root(Some(&missing))
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with(&format!(
                "injector: {}: the install root is missing",
                missing.display()
            )),
            "{error}"
        );
        let present = std::env::temp_dir();
        assert_eq!(resolve_install_root(Some(&present)).unwrap(), present);
    }

    #[test]
    fn the_eject_and_reload_flags_select_the_action_and_exclude_each_other() {
        assert_eq!(parse(&["--eject"]).unwrap().action, Action::Eject);
        assert_eq!(parse(&["--reload"]).unwrap().action, Action::Reload);
        assert_eq!(
            parse(&["--eject", "--eject"]).unwrap().action,
            Action::Eject
        );
        assert_eq!(
            parse(&["--reload", "--eject"]).unwrap_err().to_string(),
            "injector: --eject and --reload are mutually exclusive"
        );
    }

    #[test]
    fn the_plan_covers_every_action_and_loaded_state() {
        assert_eq!(plan(Action::Inject, false), Plan::Inject);
        assert_eq!(plan(Action::Inject, true), Plan::AlreadyLoaded);
        assert_eq!(plan(Action::Eject, false), Plan::NothingLoaded);
        assert_eq!(plan(Action::Eject, true), Plan::EjectThenStop);
        assert_eq!(plan(Action::Reload, false), Plan::Inject);
        assert_eq!(plan(Action::Reload, true), Plan::EjectThenInject);
    }

    #[test]
    fn spawned_exit_reports_the_game_status() {
        assert!(spawned_exit_result(42, Ok(ProcessStatus::Exited(0))).is_ok());
        let game_error = spawned_exit_result(42, Ok(ProcessStatus::Exited(0xC000_0005)))
            .unwrap_err()
            .to_string();
        assert!(game_error.contains("0xC0000005"), "{game_error}");
        let active = spawned_exit_result(42, Ok(ProcessStatus::Alive))
            .unwrap_err()
            .to_string();
        assert!(active.contains("0x00000103"), "{active}");
        let status_error = spawned_exit_result(42, Err(anyhow::anyhow!("query failed")))
            .unwrap_err()
            .to_string();
        assert!(status_error.contains("query failed"), "{status_error}");
    }

    #[test]
    fn the_process_status_tells_a_running_process_from_an_exited_one() {
        assert_eq!(classify_process_status(STILL_ACTIVE), ProcessStatus::Alive);
        assert_eq!(classify_process_status(0), ProcessStatus::Exited(0));
        assert_eq!(
            classify_process_status(0xC000_0005),
            ProcessStatus::Exited(0xC000_0005)
        );
        let message = process_exited(42, 0xC000_0005, "after the payload unloaded").to_string();
        assert!(message.contains("0xC0000005"), "{message}");
    }

    #[test]
    fn the_unload_wait_returns_once_the_module_is_absent() {
        let probes = std::cell::Cell::new(0);
        wait_until_unloaded(
            || {
                probes.set(probes.get() + 1);
                Ok(probes.get() < 3)
            },
            Duration::from_secs(5),
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(probes.get(), 3);
    }

    #[test]
    fn the_unload_wait_reports_the_timeout_instead_of_forcing_the_unload() {
        let error = wait_until_unloaded(|| Ok(true), Duration::ZERO, Duration::ZERO).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("still loaded"), "{message}");
        assert!(message.contains("restart the game"), "{message}");
    }

    #[test]
    fn the_loaded_copy_is_named_after_the_payload() {
        assert_eq!(
            loaded_payload_path(Path::new("/mods/jc3vr_payload.dll")).unwrap(),
            PathBuf::from("/mods/jc3vr_payload_loaded.dll")
        );
        assert_eq!(loaded_payload_path(Path::new("/mods/payload")), None);
    }

    #[test]
    fn the_pe_identity_reads_the_timestamp_and_image_size() {
        let mut nt = [0u8; NT_HEADER_LEN];
        nt[..4].copy_from_slice(b"PE\0\0");
        nt[8..12].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        nt[80..84].copy_from_slice(&0x00AB_0000u32.to_le_bytes());
        assert_eq!(
            pe_identity(&nt),
            Some(PeIdentity {
                timestamp: 0x1234_5678,
                size_of_image: 0x00AB_0000
            })
        );
        assert_eq!(pe_identity(&nt[..4]), None);
        nt[0] = b'M';
        assert_eq!(pe_identity(&nt), None);
    }

    #[test]
    fn the_nt_header_offset_comes_from_the_dos_header_and_missing_bytes_are_rejected() {
        let mut dos = [0u8; DOS_HEADER_LEN];
        dos[0x3C..0x40].copy_from_slice(&0x100u32.to_le_bytes());
        assert_eq!(nt_offset(&dos), Some(0x100));
        assert_eq!(nt_offset(&dos[..0x3C]), None);
    }

    #[test]
    fn only_an_exhausted_walk_is_absence_and_a_stale_snapshot_is_retried() {
        let hresult = |win32: u32| (0x8007_0000u32 | win32) as i32;
        assert_eq!(
            classify_module_list_error(hresult(ERROR_NO_MORE_FILES)),
            ModuleListError::End
        );
        assert_eq!(
            classify_module_list_error(hresult(ERROR_BAD_LENGTH)),
            ModuleListError::Stale
        );
        assert_eq!(
            classify_module_list_error(hresult(5)),
            ModuleListError::Other
        );
        assert_eq!(
            classify_module_list_error(ERROR_NO_MORE_FILES as i32),
            ModuleListError::Other
        );
    }
}
