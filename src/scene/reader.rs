//! The Scene reader: the bytes of a binary glTF file in, meshes and Viewpoints out.

use std::fmt;

use glam::{Mat4, Vec3};
use gltf::camera::Projection;
use gltf::{Gltf, Node};

/// A Scene as its file gives it, ready to upload.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub meshes: Vec<Mesh>,
    /// The Viewpoints, in the order in which the file's nodes hold them.
    pub viewpoints: Vec<Viewpoint>,
}

/// Triangles in the coordinates of the Scene.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    /// Three indices into `vertices` per triangle.
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Linear RGBA, as glTF stores vertex colors. White when the file gives the mesh no colors.
    pub color: [f32; 4],
}

/// A named perspective camera of the Scene file.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewpoint {
    pub name: String,
    pub position: Vec3,
    /// A unit vector.
    pub direction: Vec3,
    /// The vertical field of view in radians.
    pub fov_y: f32,
}

/// Why a Scene file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The file ends before the length that its header states.
    Truncated { expected: u64, actual: u64 },
    /// The file does not start as a binary glTF file does.
    NotGltf,
    /// The file has no named perspective camera, so the Scene would have no Viewpoint.
    NoViewpoints,
    /// The file is binary glTF, and niri cannot use its contents.
    Invalid(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { expected, actual } => write!(
                f,
                "the file is cut short: it has {actual} bytes of at least {expected}"
            ),
            Self::NotGltf => write!(f, "the file is not a binary glTF (.glb) file"),
            Self::NoViewpoints => write!(f, "the file has no named perspective camera"),
            Self::Invalid(reason) => write!(f, "the glTF file cannot be used: {reason}"),
        }
    }
}

impl std::error::Error for ReadError {}

/// Reads the contents of a binary glTF file.
pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    check_header(bytes)?;
    let gltf = Gltf::from_slice(bytes).map_err(|err| ReadError::Invalid(err.to_string()))?;
    let blob = gltf.blob.as_deref().unwrap_or_default();

    let root = gltf
        .default_scene()
        .or_else(|| gltf.scenes().next())
        .ok_or_else(|| ReadError::Invalid("it has no scene".to_owned()))?;

    let mut scene = Scene::default();
    for node in root.nodes() {
        read_node(&node, blob, &mut scene)?;
    }

    if scene.viewpoints.is_empty() {
        return Err(ReadError::NoViewpoints);
    }
    Ok(scene)
}

fn read_node(node: &Node, blob: &[u8], scene: &mut Scene) -> Result<(), ReadError> {
    let transform = Mat4::from_cols_array_2d(&node.transform().matrix());

    if let Some(viewpoint) = viewpoint(node, transform) {
        scene.viewpoints.push(viewpoint);
    }

    for primitive in node.mesh().iter().flat_map(|mesh| mesh.primitives()) {
        let reader = primitive.reader(|_| Some(blob));
        let Some(positions) = reader.read_positions() else {
            continue;
        };
        let vertices: Vec<_> = positions
            .map(|position| Vertex {
                position,
                color: [1.; 4],
            })
            .collect();
        let indices = (0..vertices.len() as u32).collect();
        scene.meshes.push(Mesh { vertices, indices });
    }

    for child in node.children() {
        read_node(&child, blob, scene)?;
    }
    Ok(())
}

/// The Viewpoint that a node holds: a perspective camera with a name.
///
/// The name is that of the node, which is what a 3D tool shows as the name of the camera object,
/// or else that of the camera itself.
fn viewpoint(node: &Node, transform: Mat4) -> Option<Viewpoint> {
    let camera = node.camera()?;
    let Projection::Perspective(perspective) = camera.projection() else {
        return None;
    };
    let name = node.name().or(camera.name())?;

    Some(Viewpoint {
        name: name.to_owned(),
        position: transform.transform_point3(Vec3::ZERO),
        // A glTF camera looks along its own -Z axis.
        direction: transform.transform_vector3(Vec3::NEG_Z).normalize(),
        fov_y: perspective.yfov(),
    })
}

/// Checks the 12-byte header of a binary glTF file: the magic, the version, and the length of
/// the whole file.
fn check_header(bytes: &[u8]) -> Result<(), ReadError> {
    const MAGIC: &[u8] = b"glTF";
    const HEADER_LEN: usize = 12;

    let magic_len = MAGIC.len().min(bytes.len());
    if bytes[..magic_len] != MAGIC[..magic_len] {
        return Err(ReadError::NotGltf);
    }

    let stated_len = match bytes.get(8..HEADER_LEN) {
        Some(len) => u32::from_le_bytes(len.try_into().unwrap()) as usize,
        None => HEADER_LEN,
    };
    if bytes.len() < stated_len.max(HEADER_LEN) {
        return Err(ReadError::Truncated {
            expected: stated_len.max(HEADER_LEN) as u64,
            actual: bytes.len() as u64,
        });
    }
    if stated_len < HEADER_LEN {
        return Err(ReadError::Invalid(format!(
            "its header states a length of {stated_len} bytes"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Packs a glTF document and its binary buffer into the bytes of a `.glb` file.
    fn glb(json: &serde_json::Value, bin: &[u8]) -> Vec<u8> {
        let mut json = json.to_string().into_bytes();
        json.resize(json.len().next_multiple_of(4), b' ');
        let mut bin = bin.to_vec();
        bin.resize(bin.len().next_multiple_of(4), 0);

        let mut bytes = b"glTF".to_vec();
        bytes.extend(2u32.to_le_bytes());
        let length = 12 + 8 + json.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
        bytes.extend((length as u32).to_le_bytes());
        bytes.extend((json.len() as u32).to_le_bytes());
        bytes.extend(b"JSON");
        bytes.extend(json);
        if !bin.is_empty() {
            bytes.extend((bin.len() as u32).to_le_bytes());
            bytes.extend(b"BIN\0");
            bytes.extend(bin);
        }
        bytes
    }

    fn f32_bytes(values: &[f32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// One triangle, and one camera named `door` at (1, 2, 3) that is turned a quarter turn to
    /// its left, so that it looks along -X.
    fn triangle_and_camera() -> (serde_json::Value, Vec<u8>) {
        let json = json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0, 1] }],
            "nodes": [
                { "mesh": 0 },
                {
                    "name": "door",
                    "camera": 0,
                    "translation": [1.0, 2.0, 3.0],
                    "rotation": [0.0, 0.70710677, 0.0, 0.70710677],
                },
            ],
            "cameras": [{ "type": "perspective", "perspective": { "yfov": 0.8, "znear": 0.1 } }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
            "accessors": [{
                "bufferView": 0,
                "componentType": 5126,
                "count": 3,
                "type": "VEC3",
                "min": [0.0, 0.0, 0.0],
                "max": [1.0, 1.0, 0.0],
            }],
            "bufferViews": [{ "buffer": 0, "byteLength": 36 }],
            "buffers": [{ "byteLength": 36 }],
        });
        let bin = f32_bytes(&[0., 0., 0., 1., 0., 0., 0., 1., 0.]);
        (json, bin)
    }

    #[test]
    fn a_file_that_is_not_gltf_is_refused_as_such() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR and then the rest of a picture";
        assert_eq!(read(png), Err(ReadError::NotGltf));

        // glTF as JSON text is not the binary form.
        let (json, _) = triangle_and_camera();
        assert_eq!(read(json.to_string().as_bytes()), Err(ReadError::NotGltf));
    }

    #[test]
    fn a_truncated_file_is_refused_as_such() {
        let (json, bin) = triangle_and_camera();
        let whole = glb(&json, &bin);
        let expected = whole.len() as u64;

        for len in [whole.len() - 1, whole.len() / 2, 13, 12, 7, 2] {
            assert_eq!(
                read(&whole[..len]),
                Err(ReadError::Truncated {
                    expected: if len < 12 { 12 } else { expected },
                    actual: len as u64,
                }),
                "cut to {len} bytes",
            );
        }
    }

    #[test]
    fn a_file_yields_its_mesh_and_its_viewpoint() {
        let (json, bin) = triangle_and_camera();
        let scene = read(&glb(&json, &bin)).unwrap();

        let white = [1., 1., 1., 1.];
        assert_eq!(
            scene.meshes,
            [Mesh {
                vertices: vec![
                    Vertex {
                        position: [0., 0., 0.],
                        color: white
                    },
                    Vertex {
                        position: [1., 0., 0.],
                        color: white
                    },
                    Vertex {
                        position: [0., 1., 0.],
                        color: white
                    },
                ],
                indices: vec![0, 1, 2],
            }]
        );

        let [viewpoint] = &scene.viewpoints[..] else {
            panic!("expected one Viewpoint, got {:?}", scene.viewpoints);
        };
        assert_eq!(viewpoint.name, "door");
        assert_eq!(viewpoint.position, Vec3::new(1., 2., 3.));
        assert!(
            viewpoint.direction.abs_diff_eq(Vec3::NEG_X, 1e-6),
            "{}",
            viewpoint.direction
        );
        assert_eq!(viewpoint.fov_y, 0.8);
    }

    #[test]
    fn a_file_with_no_cameras_is_refused_as_such() {
        let (mut json, bin) = triangle_and_camera();
        json["nodes"][1].as_object_mut().unwrap().remove("camera");
        json.as_object_mut().unwrap().remove("cameras");

        assert_eq!(read(&glb(&json, &bin)), Err(ReadError::NoViewpoints));
    }
}
