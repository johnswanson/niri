//! The Scene: a 3D world behind the workspaces.
//!
//! [`reader`] turns the bytes of a Scene file into meshes and Viewpoints, and knows nothing about
//! GL. Neither does [`path`], which gives each workspace position its Viewpoint and moves the
//! camera between them, and [`travel`], which moves the camera when a workspace changes its
//! position without a switch. [`render`] uploads what the reader produced and draws it. [`example`]
//! generates the example Scene.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Context as _;

pub mod check;
pub mod example;
pub mod ktx2;
pub mod loader;
pub mod memory;
pub mod path;
pub mod reader;
pub mod render;
pub mod state;
pub mod travel;

pub use state::{Frame, State};

/// Reads the Scene file at `path`. Uses no GL, so it can run on any thread.
pub fn read_file(path: &Path) -> anyhow::Result<reader::Scene> {
    let _span = tracy_client::span!("scene::read_file");

    let bytes = fs::read(path).context("error reading the file")?;
    let scene = reader::read(&bytes)?;
    Ok(scene)
}

/// A Scene file as it was at one moment: its path and when it was last modified.
///
/// Two equal values mean that the file need not be read again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneFile {
    path: PathBuf,
    modified: Option<SystemTime>,
}

impl SceneFile {
    /// The file at `path` as it is now.
    pub fn now(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            modified: fs::metadata(path).and_then(|m| m.modified()).ok(),
        }
    }
}
