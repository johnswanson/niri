//! Reads Scene files on a thread of their own, so that niri does not wait for them.

use std::path::{Path, PathBuf};
use std::thread;

use calloop::channel::{Channel, Sender};

use super::{reader, SceneFile};

/// Starts the loads of Scene files and tells which results are still wanted.
///
/// Each load reads and parses one file on its own thread and sends a [`Loaded`] through the
/// channel that [`Loader::new`] returns. Nothing waits for these threads: a thread whose result is
/// no longer wanted runs to its end, and its result is dropped.
#[derive(Debug)]
pub struct Loader {
    /// The file that was last asked for.
    file: Option<SceneFile>,
    /// The number of the load whose result is wanted.
    wanted: u64,
    /// Whether the load whose result is wanted has started and has not delivered it.
    awaited: bool,
    /// How many loads have started and have not delivered their result.
    running: usize,
    to_niri: Sender<Loaded>,
}

/// The result of one load.
#[derive(Debug)]
pub struct Loaded {
    load: u64,
    path: PathBuf,
    result: anyhow::Result<reader::Scene>,
}

/// What [`Loader::request`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// The file is the one that was last asked for, and it has not changed since.
    Unchanged,
    /// No file is wanted. The result of a load that is running will be dropped.
    NoFile,
    /// A load of the file started. The result of an older load that is running will be dropped.
    Started,
}

impl Loader {
    /// Returns the loader, and the channel through which the results arrive.
    pub fn new() -> (Self, Channel<Loaded>) {
        let (to_niri, from_loads) = calloop::channel::channel();
        let loader = Self {
            file: None,
            wanted: 0,
            awaited: false,
            running: 0,
            to_niri,
        };
        (loader, from_loads)
    }

    /// Asks for the Scene file at `path`, or for none.
    ///
    /// Does not read the file. A file that is equal to the one last asked for, in its path and in
    /// its modification time, is not loaded again.
    pub fn request(&mut self, path: Option<&Path>) -> Request {
        let file = path.map(SceneFile::now);
        if self.file == file {
            return Request::Unchanged;
        }
        self.file = file;
        self.wanted += 1;
        self.awaited = false;

        let Some(path) = path else {
            return Request::NoFile;
        };

        let load = self.wanted;
        let path = path.to_owned();
        let to_niri = self.to_niri.clone();
        let res = thread::Builder::new()
            .name("Scene Loader".to_owned())
            .spawn(move || {
                let result = super::read_file(&path);
                // The receiver is gone when niri is shutting down.
                let _ = to_niri.send(Loaded { load, path, result });
            });
        match res {
            Ok(_) => {
                self.running += 1;
                self.awaited = true;
            }
            // No result will arrive, and the file is not tried again until it changes.
            Err(err) => warn!("error spawning the Scene loader thread: {err:?}"),
        }
        Request::Started
    }

    /// Takes a result that arrived through the channel.
    ///
    /// Returns the path of the file and what the reader made of it, or `None` when a later
    /// request made this result unwanted.
    pub fn finish(&mut self, loaded: Loaded) -> Option<(PathBuf, anyhow::Result<reader::Scene>)> {
        self.running = self.running.saturating_sub(1);
        if loaded.load != self.wanted {
            return None;
        }
        self.awaited = false;
        Some((loaded.path, loaded.result))
    }

    /// Whether the file that was last asked for is still being read, so that the Scene that niri
    /// has is not yet the one of that file.
    pub fn awaits_result(&self) -> bool {
        self.awaited
    }

    /// Whether a load has started and has not delivered its result, wanted or not.
    pub fn is_loading(&self) -> bool {
        self.running > 0
    }
}
