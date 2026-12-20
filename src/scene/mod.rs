//! The Scene: a 3D world behind the workspaces.
//!
//! [`reader`] turns the bytes of a Scene file into meshes and Viewpoints, and knows nothing about
//! GL. [`example`] generates the example Scene.

pub mod example;
pub mod reader;
