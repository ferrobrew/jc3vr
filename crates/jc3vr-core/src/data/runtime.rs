//! The data's life in the payload: the startup load, the watcher that reloads edited files, the
//! game thread's publication of what it reloaded, the record of what each file last held, and the
//! watcher's stop at shutdown.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

use parking_lot::Mutex;

use crate::data::{
    error::{DataError, FileCause, StartupError},
    file::{AnyDataFile, Location},
};

/// Loads every file in `files` from the data directory `root`, publishes them, and starts the
/// watcher.
///
/// Every file is read before any is published, and the error lists every file that failed, so a
/// startup that stops says everything that stopped it. Called once, before anything reads a file.
pub fn init(files: &'static [&'static dyn AnyDataFile], root: &Path) -> Result<(), StartupError> {
    let fail = |error| StartupError {
        errors: vec![error],
    };
    if !root.is_dir() {
        return Err(fail(DataError::MissingRoot {
            path: root.display().to_string(),
        }));
    }

    let mut watched = Vec::with_capacity(files.len());
    let mut errors = Vec::new();
    for &file in files {
        let path = file.location().path(root);
        match load(file, &path) {
            Ok(seen) => watched.push(Watched { file, path, seen }),
            Err(error) => errors.push(error),
        }
    }
    if !errors.is_empty() {
        return Err(StartupError { errors });
    }
    for watched in &watched {
        watched.file.commit();
        watched.record();
        tracing::info!(path = %watched.path.display(), "data: loaded {}", watched.file.location());
    }
    FILES.set(files).ok();

    let (stop, stopped) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("jc3vr-data".into())
        .spawn(move || watch(watched, stopped))
        .map_err(|error| fail(DataError::Watcher(error)))?;
    *WATCHER.lock() = Some(Watcher { stop, handle });
    Ok(())
}

/// Publishes the values the watcher reloaded since the last call. Runs on the game thread once per
/// frame, before the frame's other work, so a frame reads one version of each file throughout.
pub fn tick() {
    let Some(files) = FILES.get() else {
        return;
    };
    for file in *files {
        if file.commit() {
            tracing::info!("data: applied the edit to {}", file.location());
        }
    }
}

/// Stops the watcher and waits for it, up to a bounded budget. Returns whether the thread is
/// confirmed stopped (or never ran); `false` means the payload must stay mapped.
#[must_use = "a watcher that did not stop means the payload must stay mapped"]
pub fn shutdown() -> bool {
    let Some(Watcher { stop, handle }) = WATCHER.lock().take() else {
        return true;
    };
    drop(stop);
    let deadline = Instant::now() + SHUTDOWN_BUDGET;
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            tracing::error!(
                "data: the watcher did not stop in time; keeping the payload mapped rather than \
                 unmapping under a live thread"
            );
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = handle.join();
    true
}

/// How often the watcher looks at the files. An edit applies within this of its save.
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// How long [`shutdown`] waits for the watcher: several polls, of which one read is the most the
/// watcher can be in the middle of.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(2);

static FILES: OnceLock<&'static [&'static dyn AnyDataFile]> = OnceLock::new();
static LOADED: Mutex<Option<HashMap<&'static str, Loaded>>> = Mutex::new(None);
static WATCHER: Mutex<Option<Watcher>> = Mutex::new(None);

struct Watcher {
    /// Dropped to stop the watcher.
    stop: Sender<()>,
    handle: JoinHandle<()>,
}

/// What a file last held when it was loaded: where it is and its text. The startup records it, and
/// the watcher updates it whenever an edit loads, so it is always the text the current snapshot
/// came from, or the text staged for the next tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub path: PathBuf,
    pub text: Arc<str>,
}

/// What `location`'s file last held when it was loaded, or none before the startup loaded it (and
/// always in a test, which reads the repository's file without one).
pub fn loaded(location: &Location) -> Option<Loaded> {
    LOADED.lock().as_ref()?.get(location.relative_path).cloned()
}

/// Records `text` as what `location`'s file holds after a save wrote it, so a second save before
/// the watcher reloads the first compares against it and is not refused as a change on disk.
pub(crate) fn record_saved(location: &Location, text: &str) {
    if let Some(loaded) = LOADED
        .lock()
        .as_mut()
        .and_then(|loaded| loaded.get_mut(location.relative_path))
    {
        loaded.text = Arc::from(text);
    }
}

/// Every file the startup loaded, in the order it was given; none before the startup.
pub fn files() -> &'static [&'static dyn AnyDataFile] {
    FILES.get().copied().unwrap_or(&[])
}

/// A file the watcher looks at, and what it saw there last.
pub(crate) struct Watched {
    file: &'static dyn AnyDataFile,
    path: PathBuf,
    seen: Seen,
}

impl Watched {
    fn record(&self) {
        LOADED.lock().get_or_insert_with(HashMap::new).insert(
            self.file.location().relative_path,
            Loaded {
                path: self.path.clone(),
                text: Arc::from(self.seen.text.as_str()),
            },
        );
    }
}

/// What the watcher last saw of a file: its stamp, to notice a change without reading it, and its
/// text, so a save that changes nothing (or only the stamp) is not reloaded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seen {
    stamp: Option<Stamp>,
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
}

fn stamp(path: &PathBuf) -> Option<Stamp> {
    let metadata = fs::metadata(path).ok()?;
    Some(Stamp {
        modified: metadata.modified().ok()?,
        len: metadata.len(),
    })
}

/// Reads and stages `file` from `path` at startup.
fn load(file: &dyn AnyDataFile, path: &PathBuf) -> Result<Seen, DataError> {
    let stamp = stamp(path);
    let text = fs::read_to_string(path).map_err(|error| FileCause::read(error).at(path))?;
    file.stage(&text).map_err(|cause| cause.at(path))?;
    Ok(Seen { stamp, text })
}

fn watch(mut watched: Vec<Watched>, stopped: mpsc::Receiver<()>) {
    loop {
        match stopped.recv_timeout(POLL_INTERVAL) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
        }
        for watched in &mut watched {
            poll(watched);
        }
    }
}

/// Looks at one file and stages its text when it changed. A file that cannot be read or does not
/// hold valid data keeps the values already published; the next change is tried again.
fn poll(watched: &mut Watched) {
    let stamp = stamp(&watched.path);
    if stamp == watched.seen.stamp {
        return;
    }
    watched.seen.stamp = stamp;
    let text = match fs::read_to_string(&watched.path) {
        Ok(text) => text,
        Err(error) => {
            tracing::warn!(
                "{}; keeping the previous values",
                FileCause::read(error).at(&watched.path)
            );
            return;
        }
    };
    if text == watched.seen.text {
        return;
    }
    match watched.file.stage(&text) {
        Ok(()) => {
            tracing::info!(
                "data: reloaded {}; it applies on the next frame",
                watched.file.location()
            );
            watched.seen.text = text;
            watched.record();
        }
        Err(cause) => tracing::warn!("{}; keeping the previous values", cause.at(&watched.path)),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A file as the startup leaves it for the watcher: loaded and staged.
    pub(crate) fn watched(file: &'static dyn AnyDataFile, path: PathBuf) -> Watched {
        let seen = load(file, &path).unwrap();
        let watched = Watched { file, path, seen };
        watched.record();
        watched
    }

    /// Polls as though the file's stamp changed, which a rewrite within the file system's stamp
    /// resolution, to the same length, does not show.
    pub(crate) fn force_poll(watched: &mut Watched) {
        watched.seen.stamp = None;
        poll(watched);
    }
}
