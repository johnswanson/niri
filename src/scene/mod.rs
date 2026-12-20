//! The Scene: a 3D world behind the workspaces.
//!
//! [`reader`] turns the bytes of a Scene file into meshes and Viewpoints, and knows nothing about
//! GL. [`render`] uploads what the reader produced and draws it. [`example`] generates the example
//! Scene.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Context as _;

use self::render::LoadedScene;

pub mod example;
pub mod reader;
pub mod render;

/// Reads the Scene file at `path`.
pub fn load(path: &Path) -> anyhow::Result<LoadedScene> {
    let _span = tracy_client::span!("scene::load");

    let bytes = fs::read(path).context("error reading the file")?;
    let scene = reader::read(&bytes)?;
    Ok(LoadedScene::new(scene))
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
