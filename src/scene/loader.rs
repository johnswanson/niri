//! Reads Scene files on a thread of their own, so that niri does not wait for them.

use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::thread;

use anyhow::anyhow;
use calloop::channel::{Channel, Sender};

use super::{reader, SceneFile};

/// Starts the loads of Scene files and tells which results are still wanted.
///
/// Each load reads and parses one file on its own thread and sends a [`Loaded`] through the
/// channel that [`Loader::new`] returns. Every load that starts sends one, also when its thread
/// cannot be started or panics: the result is then an error. Nothing waits for these threads: a
/// thread whose result is no longer wanted runs to its end, and its result is dropped.
#[derive(Debug)]
pub struct Loader {
    /// The file that was last asked for.
    file: Option<SceneFile>,
    /// The number of the load whose result is wanted.
    wanted: u64,
    /// Whether the load whose result is wanted has started and has not delivered it.
    awaited: bool,
    /// How many loads have started and have not delivered their result.
    #[cfg(test)]
    running: usize,
    to_niri: Sender<Loaded>,
    /// Reads a Scene file.
    read: Reader,
}

type Reader = fn(&Path) -> anyhow::Result<reader::Scene>;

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
        Self::with_reader(super::read_file)
    }

    /// Returns a loader that reads files with `read`.
    fn with_reader(read: Reader) -> (Self, Channel<Loaded>) {
        let (to_niri, from_loads) = calloop::channel::channel();
        let loader = Self {
            file: None,
            wanted: 0,
            awaited: false,
            #[cfg(test)]
            running: 0,
            to_niri,
            read,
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
        let read = self.read;
        let to_niri = self.to_niri.clone();
        let res = thread::Builder::new()
            .name("Scene Loader".to_owned())
            .spawn({
                let path = path.to_owned();
                move || {
                    // A panic must not end the thread without a result, for which niri would wait
                    // without end.
                    let result = panic::catch_unwind(AssertUnwindSafe(|| read(&path)))
                        .unwrap_or_else(|panic| {
                            Err(anyhow!("the reader panicked: {}", text(&*panic)))
                        });
                    // The receiver is gone when niri is shutting down.
                    let _ = to_niri.send(Loaded { load, path, result });
                }
            });
        if let Err(err) = res {
            // The file is not tried again until it changes.
            let result = Err(anyhow!("error spawning the Scene loader thread: {err}"));
            let path = path.to_owned();
            let _ = self.to_niri.send(Loaded { load, path, result });
        }
        #[cfg(test)]
        {
            self.running += 1;
        }
        self.awaited = true;
        Request::Started
    }

    /// Takes a result that arrived through the channel.
    ///
    /// Returns the path of the file and what the reader made of it, or `None` when a later
    /// request made this result unwanted.
    pub fn finish(&mut self, loaded: Loaded) -> Option<(PathBuf, anyhow::Result<reader::Scene>)> {
        #[cfg(test)]
        {
            self.running = self.running.saturating_sub(1);
        }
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
    #[cfg(test)]
    pub fn is_loading(&self) -> bool {
        self.running > 0
    }
}

/// Returns the message of a panic.
fn text(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or(panic.downcast_ref::<&str>().copied())
        .unwrap_or("no message")
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::TryRecvError;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_load_whose_reader_panics_ends_in_an_error() {
        let (mut loader, results) = Loader::with_reader(|_| panic!("the reader broke"));
        let path = Path::new("/nowhere/hall.glb");

        assert_eq!(loader.request(Some(path)), Request::Started);
        assert!(loader.awaits_result());

        let deadline = Instant::now() + Duration::from_secs(10);
        let loaded = loop {
            match results.try_recv() {
                Ok(loaded) => break loaded,
                Err(TryRecvError::Empty) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(1))
                }
                Err(err) => panic!("the load sent no result: {err}"),
            }
        };

        let (loaded_path, result) = loader.finish(loaded).unwrap();
        assert_eq!(loaded_path, path);
        let error = result.unwrap_err().to_string();
        assert_eq!(error, "the reader panicked: the reader broke");
        assert!(!loader.awaits_result());
        assert!(!loader.is_loading());
    }
}
