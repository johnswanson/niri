//! The Scene reader: the bytes of a binary glTF file in, meshes and Viewpoints out.

use std::iter::zip;
use std::{fmt, mem};

use glam::{Mat4, Vec3};
use gltf::accessor::{DataType, Dimensions};
use gltf::buffer::Source;
use gltf::camera::Projection;
use gltf::mesh::Mode;
use gltf::{Accessor, Gltf, Node, Primitive, Semantic};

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
    let gltf = Gltf::from_slice(bytes).map_err(|err| invalid(err.to_string()))?;
    let blob = gltf.blob.as_deref().unwrap_or_default();

    let root = gltf
        .default_scene()
        .or_else(|| gltf.scenes().next())
        .ok_or_else(|| invalid("it has no scene".to_owned()))?;

    let mut scene = Scene::default();
    let mut seen = vec![false; gltf.nodes().len()];
    for node in root.nodes() {
        read_node(&node, Mat4::IDENTITY, blob, &mut seen, &mut scene)?;
    }

    if scene.viewpoints.is_empty() {
        return Err(ReadError::NoViewpoints);
    }
    Ok(scene)
}

/// Adds the mesh and the Viewpoint of a node and of its descendants to the Scene.
///
/// `seen` has an entry per node of the file. A file whose nodes do not form a tree would
/// otherwise be walked without end.
fn read_node(
    node: &Node,
    parent_transform: Mat4,
    blob: &[u8],
    seen: &mut [bool],
    scene: &mut Scene,
) -> Result<(), ReadError> {
    if mem::replace(&mut seen[node.index()], true) {
        return Err(invalid(format!(
            "node {} has more than one parent, or is its own descendant",
            node.index()
        )));
    }

    let transform = parent_transform * Mat4::from_cols_array_2d(&node.transform().matrix());

    if let Some(viewpoint) = viewpoint(node, transform) {
        scene.viewpoints.push(viewpoint);
    }

    for primitive in node.mesh().iter().flat_map(|mesh| mesh.primitives()) {
        if let Some(mesh) = read_primitive(&primitive, transform, blob)? {
            scene.meshes.push(mesh);
        }
    }

    for child in node.children() {
        read_node(&child, transform, blob, seen, scene)?;
    }
    Ok(())
}

/// Reads one primitive of a glTF mesh, with its positions moved by `transform`.
///
/// Returns `None` for a primitive that is not a list of triangles with positions, since there is
/// nothing in it to draw.
fn read_primitive(
    primitive: &Primitive,
    transform: Mat4,
    blob: &[u8],
) -> Result<Option<Mesh>, ReadError> {
    use DataType::{F32, U16, U32, U8};
    use Dimensions::{Scalar, Vec3 as V3, Vec4 as V4};

    if primitive.mode() != Mode::Triangles {
        return Ok(None);
    }
    let Some(positions) = primitive.get(&Semantic::Positions) else {
        return Ok(None);
    };
    check_accessor(&positions, blob, &[(F32, V3)])?;
    if let Some(colors) = primitive.get(&Semantic::Colors(0)) {
        let types = [
            (U8, V3),
            (U16, V3),
            (F32, V3),
            (U8, V4),
            (U16, V4),
            (F32, V4),
        ];
        check_accessor(&colors, blob, &types)?;
    }
    if let Some(indices) = primitive.indices() {
        check_accessor(
            &indices,
            blob,
            &[(U8, Scalar), (U16, Scalar), (U32, Scalar)],
        )?;
    }

    // The checks above are what makes these reads sure to find their data.
    let reader = primitive.reader(|_| Some(blob));
    let Some(positions) = reader.read_positions() else {
        return Ok(None);
    };
    let mut vertices: Vec<_> = positions
        .map(|position| Vertex {
            position: transform.transform_point3(position.into()).into(),
            color: [1.; 4],
        })
        .collect();

    if let Some(colors) = reader.read_colors(0) {
        for (vertex, color) in zip(&mut vertices, colors.into_rgba_f32()) {
            vertex.color = color;
        }
    }

    let indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..vertices.len() as u32).collect(),
    };
    if let Some(index) = indices.iter().find(|i| **i as usize >= vertices.len()) {
        return Err(invalid(format!(
            "an index of a mesh is {index}, and the mesh has {} vertices",
            vertices.len()
        )));
    }

    Ok(Some(Mesh { vertices, indices }))
}

/// Checks that an accessor has one of the given types and that its data lies inside the binary
/// buffer of the file.
fn check_accessor(
    accessor: &Accessor,
    blob: &[u8],
    types: &[(DataType, Dimensions)],
) -> Result<(), ReadError> {
    let fail = |reason: &str| Err(invalid(format!("accessor {} {reason}", accessor.index())));

    if !types.contains(&(accessor.data_type(), accessor.dimensions())) {
        return fail("has a type that its use does not allow");
    }
    if accessor.sparse().is_some() {
        return fail("is sparse, which niri does not support");
    }
    if accessor.count() == 0 {
        return fail("is empty");
    }
    let Some(view) = accessor.view() else {
        return Ok(());
    };
    if !matches!(view.buffer().source(), Source::Bin) {
        return fail("has its data outside the file");
    }

    let stride = view.stride().unwrap_or(accessor.size());
    let end_in_view = (accessor.count() - 1)
        .checked_mul(stride)
        .and_then(|len| len.checked_add(accessor.size()))
        .and_then(|len| len.checked_add(accessor.offset()));
    let view_end = view.offset().checked_add(view.length());
    let fits = end_in_view.is_some_and(|end| end <= view.length())
        && view_end.is_some_and(|end| end <= blob.len());
    if !fits {
        return fail("reaches past the end of its data");
    }

    Ok(())
}

fn invalid(reason: String) -> ReadError {
    ReadError::Invalid(reason)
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

    fn positions(mesh: &Mesh) -> Vec<[f32; 3]> {
        mesh.vertices.iter().map(|v| v.position).collect()
    }

    #[test]
    fn meshes_and_viewpoints_are_placed_by_their_nodes() {
        let (mut json, bin) = triangle_and_camera();
        // A parent that moves the triangle and the camera by 10 along X and doubles their size.
        json["scenes"][0]["nodes"] = json!([2]);
        json["nodes"].as_array_mut().unwrap().push(json!({
            "children": [0, 1],
            "translation": [10.0, 0.0, 0.0],
            "scale": [2.0, 2.0, 2.0],
        }));

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(
            positions(&scene.meshes[0]),
            [[10., 0., 0.], [12., 0., 0.], [10., 2., 0.]]
        );
        let viewpoint = &scene.viewpoints[0];
        assert_eq!(viewpoint.position, Vec3::new(12., 4., 6.));
        assert!(
            viewpoint.direction.abs_diff_eq(Vec3::NEG_X, 1e-6),
            "{}",
            viewpoint.direction
        );
    }

    #[test]
    fn a_mesh_yields_its_vertex_colors_and_its_indices() {
        let (mut json, mut bin) = triangle_and_camera();
        // Three colors as normalized bytes with no alpha, a byte of padding, then the indices of
        // the triangle in the opposite winding.
        bin.extend([255, 0, 0, 0, 255, 0, 0, 0, 51, 0]);
        bin.extend([0u16, 2, 1].iter().flat_map(|i| i.to_le_bytes()));
        json["buffers"][0]["byteLength"] = json!(52);
        json["bufferViews"].as_array_mut().unwrap().extend([
            json!({ "buffer": 0, "byteOffset": 36, "byteLength": 9 }),
            json!({ "buffer": 0, "byteOffset": 46, "byteLength": 6 }),
        ]);
        json["accessors"].as_array_mut().unwrap().extend([
            json!({
                "bufferView": 1,
                "componentType": 5121,
                "normalized": true,
                "count": 3,
                "type": "VEC3",
            }),
            json!({ "bufferView": 2, "componentType": 5123, "count": 3, "type": "SCALAR" }),
        ]);
        json["meshes"][0]["primitives"][0] = json!({
            "attributes": { "POSITION": 0, "COLOR_0": 1 },
            "indices": 2,
        });

        let scene = read(&glb(&json, &bin)).unwrap();

        let mesh = &scene.meshes[0];
        let expected = [[1., 0., 0., 1.], [0., 1., 0., 1.], [0., 0., 0.2, 1.]];
        assert_eq!(mesh.vertices.len(), expected.len());
        for (vertex, expected) in zip(&mesh.vertices, expected) {
            let color = glam::Vec4::from(vertex.color);
            assert!(color.abs_diff_eq(expected.into(), 1e-6), "{color}");
        }
        assert_eq!(mesh.indices, [0, 2, 1]);
    }

    #[test]
    fn only_a_named_perspective_camera_is_a_viewpoint() {
        let (mut json, bin) = triangle_and_camera();
        json["cameras"] = json!([
            { "type": "perspective", "perspective": { "yfov": 0.8, "znear": 0.1 } },
            {
                "type": "orthographic",
                "orthographic": { "xmag": 1.0, "ymag": 1.0, "znear": 0.1, "zfar": 10.0 },
            },
            {
                "name": "named-as-camera",
                "type": "perspective",
                "perspective": { "yfov": 0.5, "znear": 0.1 },
            },
        ]);
        json["scenes"][0]["nodes"] = json!([0, 1, 2, 3]);
        json["nodes"] = json!([
            { "mesh": 0 },
            { "camera": 0 },
            { "name": "flat", "camera": 1 },
            { "camera": 2 },
        ]);

        let scene = read(&glb(&json, &bin)).unwrap();

        let names: Vec<_> = scene.viewpoints.iter().map(|v| &v.name).collect();
        assert_eq!(names, ["named-as-camera"]);
    }

    #[test]
    fn data_that_lies_outside_the_file_is_refused() {
        let (mut json, bin) = triangle_and_camera();
        json["accessors"][0]["count"] = json!(4);
        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected an error");
        };
        assert!(reason.contains("accessor 0"), "{reason}");

        let (mut json, bin) = triangle_and_camera();
        json["bufferViews"][0]["byteLength"] = json!(48);
        json["buffers"][0]["byteLength"] = json!(48);
        json["accessors"][0]["count"] = json!(4);
        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected an error");
        };
        assert!(reason.contains("accessor 0"), "{reason}");
    }

    #[test]
    fn data_of_the_wrong_type_is_refused() {
        // Positions as bytes.
        let (mut json, bin) = triangle_and_camera();
        json["accessors"][0]["componentType"] = json!(5121);
        assert!(matches!(
            read(&glb(&json, &bin)),
            Err(ReadError::Invalid(_))
        ));

        // Colors as two floats per vertex.
        let (mut json, bin) = triangle_and_camera();
        json["accessors"].as_array_mut().unwrap().push(json!({
            "bufferView": 0,
            "componentType": 5126,
            "count": 3,
            "type": "VEC2",
        }));
        json["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(1);
        assert!(matches!(
            read(&glb(&json, &bin)),
            Err(ReadError::Invalid(_))
        ));

        // Indices as floats.
        let (mut json, bin) = triangle_and_camera();
        json["accessors"].as_array_mut().unwrap().push(json!({
            "bufferView": 0,
            "componentType": 5126,
            "count": 3,
            "type": "SCALAR",
        }));
        json["meshes"][0]["primitives"][0]["indices"] = json!(1);
        assert!(matches!(
            read(&glb(&json, &bin)),
            Err(ReadError::Invalid(_))
        ));

        // An index that names no vertex.
        let (mut json, mut bin) = triangle_and_camera();
        bin.extend([0u16, 1, 3].iter().flat_map(|i| i.to_le_bytes()));
        json["buffers"][0]["byteLength"] = json!(42);
        json["bufferViews"].as_array_mut().unwrap().push(json!({
            "buffer": 0, "byteOffset": 36, "byteLength": 6,
        }));
        json["accessors"].as_array_mut().unwrap().push(json!({
            "bufferView": 1,
            "componentType": 5123,
            "count": 3,
            "type": "SCALAR",
        }));
        json["meshes"][0]["primitives"][0]["indices"] = json!(1);
        assert!(matches!(
            read(&glb(&json, &bin)),
            Err(ReadError::Invalid(_))
        ));
    }

    #[test]
    fn a_node_that_is_its_own_descendant_is_refused() {
        let (mut json, bin) = triangle_and_camera();
        json["nodes"][0]["children"] = json!([1]);
        json["nodes"][1]["children"] = json!([0]);
        json["scenes"][0]["nodes"] = json!([0]);

        assert!(matches!(
            read(&glb(&json, &bin)),
            Err(ReadError::Invalid(_))
        ));
    }

    #[test]
    fn a_primitive_that_is_not_a_list_of_triangles_is_left_out() {
        let (mut json, bin) = triangle_and_camera();
        // Mode 1 is lines.
        json["meshes"][0]["primitives"][0]["mode"] = json!(1);

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.meshes, []);
    }
}
