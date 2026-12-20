//! The example Scene: a hall of columns and colored windows, with six Viewpoints. Also the
//! tiles, a small textured Scene that the tests draw.
//!
//! The files are generated and not stored, so that the repo holds no binary and the examples can
//! change with the renderer.

use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::io::Cursor;
use std::iter::zip;

use glam::{Mat3, Quat, Vec3};
use gltf::binary::{Glb, Header};
use gltf::json::accessor::{ComponentType, GenericComponentType, Type};
use gltf::json::buffer::{Stride, Target};
use gltf::json::mesh::Semantic;
use gltf::json::scene::UnitQuaternion;
use gltf::json::texture::{MagFilter, MinFilter, WrappingMode};
use gltf::json::validation::Checked::Valid;
use gltf::json::{self, Index};
use image::codecs::jpeg::JpegEncoder;
use image::{ImageFormat, Rgb, RgbImage};

/// The names of the hall's Viewpoints, in the order of the loop that they form: down the nave,
/// around the apse, and back along the aisles.
pub const HALL_VIEWPOINTS: [&str; 6] = [
    "entrance",
    "nave",
    "choir",
    "apse",
    "right-aisle",
    "left-aisle",
];

/// Generates the hall as the bytes of a binary glTF file.
pub fn hall() -> Vec<u8> {
    let mut hall = Boxes::default();
    add_hall(&mut hall);
    to_glb(&hall)
}

/// The position of each Viewpoint and the point that it looks at, in the order of
/// [`HALL_VIEWPOINTS`].
const VIEWPOINTS: [([f32; 3], [f32; 3]); 6] = [
    ([0., 3., 12.], [0., 7., -40.]),
    ([0., 3., -30.], [0., 9., -90.]),
    ([0., 4., -72.], [0., 10., -105.]),
    ([9.5, 3., -90.], [-5., 9., -102.]),
    ([10., 3., -55.], [-7., 8., -28.]),
    ([-10., 3., -16.], [5., 7., -62.]),
];

/// The vertical field of view of every Viewpoint, in radians.
const FOV_Y: f32 = 1.05;
const Z_NEAR: f32 = 0.3;
const Z_FAR: f32 = 300.;

/// The height of the hall, from the floor to the underside of the ceiling.
const HEIGHT: f32 = 22.;

const STONE: Vec3 = Vec3::new(0.62, 0.58, 0.52);
const DARK_STONE: Vec3 = Vec3::new(0.5, 0.47, 0.42);
const WALL: Vec3 = Vec3::new(0.36, 0.34, 0.33);

/// The geometry of the hall: boxes, as indexed triangles with a color per vertex.
#[derive(Default)]
struct Boxes {
    positions: Vec<Vec3>,
    /// Colors as they are to appear on screen, which is to say in sRGB.
    colors: Vec<Vec3>,
    indices: Vec<u16>,
}

impl Boxes {
    /// Adds a box of stone, shaded by the light of the hall.
    fn stone(&mut self, center: [f32; 3], size: [f32; 3], color: Vec3) {
        self.add(center, size, |position, normal| {
            shade(color, position, normal)
        });
    }

    /// Adds a pane of a colored window. It glows, so the light of the hall does not shade it.
    fn window(&mut self, center: [f32; 3], size: [f32; 3], color: Vec3) {
        self.add(center, size, |_, _| color * 1.5);
    }

    fn add(&mut self, center: [f32; 3], size: [f32; 3], color: impl Fn(Vec3, Vec3) -> Vec3) {
        let center = Vec3::from(center);
        let half = Vec3::from(size) / 2.;

        for axis in 0..3 {
            for sign in [1., -1.] {
                let mut normal = Vec3::ZERO;
                normal[axis] = sign;
                // Two more axes that, with the normal, make a right-handed set, so that the
                // corners go counterclockwise as seen from outside the box.
                let mut u = Vec3::ZERO;
                u[(axis + 1) % 3] = sign;
                let mut v = Vec3::ZERO;
                v[(axis + 2) % 3] = 1.;

                let first = self.positions.len() as u16;
                for (su, sv) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                    let position = center + half * (normal + su * u + sv * v);
                    self.positions.push(position);
                    self.colors
                        .push(color(position, normal).clamp(Vec3::ZERO, Vec3::ONE));
                }
                self.indices
                    .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
            }
        }
    }
}

/// The color of a point of a stone surface: the shading and the tint that the prototype computed
/// on each frame, baked.
///
/// One light from above and a little to the side, on top of an ambient part. The tint runs
/// through the hues along the length of the hall, as if cast by the colored windows. Stone is
/// darker near the floor.
fn shade(color: Vec3, position: Vec3, normal: Vec3) -> Vec3 {
    let to_light = Vec3::new(0.35, 0.8, 0.45).normalize();
    let light = 0.3 + 0.7 * normal.dot(to_light).max(0.);
    let tint = 0.55 + 0.75 * hue(position.z / -100.);
    let height = (position.y / HEIGHT).clamp(0., 1.);
    color * light * tint * (0.75 + (1.1 - 0.75) * height)
}

/// A color that runs once through the hues as `t` goes from 0 to 1.
fn hue(t: f32) -> Vec3 {
    Vec3::new(0., 0.33, 0.67).map(|offset| 0.5 + 0.5 * (TAU * (t + offset)).cos())
}

fn add_hall(hall: &mut Boxes) {
    // The floor, in tiles of two shades.
    for ix in 0..7 {
        for iz in 0..34 {
            let shade = if (ix + iz) % 2 == 1 { 0.5 } else { 0.38 };
            let center = [-12. + ix as f32 * 4., -0.1, 22. - iz as f32 * 4.];
            hall.stone(center, [4., 0.2, 4.], shade * Vec3::new(1., 0.95, 0.9));
        }
    }

    // The ceiling and its ribs.
    hall.stone(
        [0., 22.2, -44.],
        [28., 0.4, 136.],
        Vec3::new(0.3, 0.28, 0.27),
    );
    for k in 0..15 {
        hall.stone([0., 21.4, -4. - 8. * k as f32], [28., 1.2, 0.8], STONE);
    }

    // The two rows of columns of the nave, each column with a base and a capital.
    for k in 0..12 {
        for x in [-6., 6.] {
            let z = -4. - 8. * k as f32;
            hall.stone([x, 11., z], [1.2, 22., 1.2], STONE);
            hall.stone([x, 1., z], [2., 2., 2.], DARK_STONE);
            hall.stone([x, 18., z], [2., 0.8, 2.], DARK_STONE);
        }
    }

    // The side walls with their tall colored windows.
    for x in [-14., 14.] {
        hall.stone([x, 11., -44.], [0.6, 22., 136.], Vec3::new(0.4, 0.37, 0.35));
        for k in 0..13 {
            let z = -8. * k as f32;
            let center = [x - x.signum() * 0.4, 10., z];
            hall.window(center, [0.2, 13., 3.4], hue(-z / 100.));
        }
    }

    // The back wall and its window.
    hall.stone([0., 11., 24.], [28., 22., 0.6], WALL);
    hall.window([0., 13., 23.6], [5., 5., 0.2], hue(0.85));

    // The apse: a half ring of walls, each with a window, and a half ring of columns before it.
    for k in 0..=8 {
        let angle = PI * k as f32 / 8.;
        let x = angle.cos() * 13.5;
        let z = -98. - angle.sin() * 13.;
        hall.stone([x, 11., z], [5.6, 22., 0.6], WALL);
        let color = hue(0.55 + k as f32 * 0.045);
        hall.window([x * 0.97, 10., z + 0.5], [2.2, 14., 0.2], color);
    }
    for k in 1..6 {
        let angle = PI * k as f32 / 6.;
        let center = [angle.cos() * 8., 11., -98. - angle.sin() * 7.5];
        hall.stone(center, [1., 22., 1.], STONE);
    }

    // The altar.
    hall.stone([0., 1., -100.], [5., 2., 2.4], Vec3::new(0.75, 0.7, 0.6));
}

/// Converts a color component from sRGB to the linear value that glTF stores.
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A view of `len` bytes of the binary buffer of a file, from `offset` on.
fn view(
    offset: usize,
    len: usize,
    stride: Option<Stride>,
    target: Option<Target>,
) -> json::buffer::View {
    json::buffer::View {
        buffer: Index::new(0),
        byte_length: len.into(),
        byte_offset: Some(offset.into()),
        byte_stride: stride,
        name: None,
        target: target.map(Valid),
        extensions: None,
        extras: Default::default(),
    }
}

/// An accessor of `count` items of the given type, from `offset` on in a buffer view.
fn accessor(
    view: u32,
    offset: usize,
    count: usize,
    component: ComponentType,
    type_: Type,
) -> json::Accessor {
    json::Accessor {
        buffer_view: Some(Index::new(view)),
        byte_offset: Some(offset.into()),
        count: count.into(),
        component_type: Valid(GenericComponentType(component)),
        extensions: None,
        extras: Default::default(),
        type_: Valid(type_),
        min: None,
        max: None,
        name: None,
        normalized: false,
        sparse: None,
    }
}

/// A node with a perspective camera at `position` that looks at `target`, both named `name`.
///
/// `index` is the index that the camera will have in the file.
fn camera_node(
    index: usize,
    name: &str,
    position: [f32; 3],
    target: [f32; 3],
    fov_y: f32,
) -> (json::Node, json::Camera) {
    // A glTF camera looks along its own -Z axis, with its +Y axis up.
    let back = (Vec3::from(position) - Vec3::from(target)).normalize();
    let right = Vec3::Y.cross(back).normalize();
    let up = back.cross(right);
    let rotation = Quat::from_mat3(&Mat3::from_cols(right, up, back));

    let node = json::Node {
        camera: Some(Index::new(index as u32)),
        name: Some(name.to_owned()),
        translation: Some(position),
        rotation: Some(UnitQuaternion(rotation.to_array())),
        ..Default::default()
    };
    let camera = json::Camera {
        name: Some(name.to_owned()),
        orthographic: None,
        perspective: Some(json::camera::Perspective {
            aspect_ratio: None,
            yfov: fov_y,
            zfar: Some(Z_FAR),
            znear: Z_NEAR,
            extensions: None,
            extras: Default::default(),
        }),
        type_: Valid(json::camera::Type::Perspective),
        extensions: None,
        extras: Default::default(),
    };
    (node, camera)
}

/// Packs a glTF document and its binary buffer into the bytes of a binary glTF file.
fn pack(root: &json::Root, bin: Vec<u8>) -> Vec<u8> {
    let glb = Glb {
        header: Header {
            magic: *b"glTF",
            version: 2,
            // The length is computed when the file is written.
            length: 0,
        },
        json: json::serialize::to_vec(root).unwrap().into(),
        bin: Some(bin.into()),
    };
    glb.to_vec().unwrap()
}

/// Writes the hall as a binary glTF file: one mesh of unlit, vertex-colored triangles, and a node
/// with a perspective camera for each Viewpoint.
fn to_glb(hall: &Boxes) -> Vec<u8> {
    // The binary buffer: positions and colors interleaved, then the indices.
    const VERTEX_SIZE: usize = 24;
    let mut bin = Vec::new();
    for (position, color) in zip(&hall.positions, &hall.colors) {
        let color = color.map(srgb_to_linear);
        for component in position.to_array().into_iter().chain(color.to_array()) {
            bin.extend(component.to_le_bytes());
        }
    }
    let vertices_len = bin.len();
    for index in &hall.indices {
        bin.extend(index.to_le_bytes());
    }
    let indices_len = bin.len() - vertices_len;
    bin.resize(bin.len().next_multiple_of(4), 0);

    let vertex_count = hall.positions.len();
    let min = hall.positions.iter().copied().reduce(Vec3::min).unwrap();
    let max = hall.positions.iter().copied().reduce(Vec3::max).unwrap();
    let positions = json::Accessor {
        min: Some(json::Value::from(min.to_array().to_vec())),
        max: Some(json::Value::from(max.to_array().to_vec())),
        ..accessor(0, 0, vertex_count, ComponentType::F32, Type::Vec3)
    };
    let colors = accessor(0, 12, vertex_count, ComponentType::F32, Type::Vec3);
    let indices = accessor(1, 0, hall.indices.len(), ComponentType::U16, Type::Scalar);

    let primitive = json::mesh::Primitive {
        attributes: BTreeMap::from([
            (Valid(Semantic::Positions), Index::new(0)),
            (Valid(Semantic::Colors(0)), Index::new(1)),
        ]),
        extensions: None,
        extras: Default::default(),
        indices: Some(Index::new(2)),
        material: Some(Index::new(0)),
        mode: Valid(json::mesh::Mode::Triangles),
        targets: None,
    };
    let mesh = json::Mesh {
        extensions: None,
        extras: Default::default(),
        name: Some("hall".to_owned()),
        primitives: vec![primitive],
        weights: None,
    };

    // The lighting is baked into the colors, so a viewer must not light the hall again.
    let material = json::Material {
        name: Some("baked".to_owned()),
        extensions: Some(json::extensions::material::Material {
            unlit: Some(json::extensions::material::Unlit {}),
        }),
        ..Default::default()
    };

    let mut nodes = vec![json::Node {
        mesh: Some(Index::new(0)),
        name: Some("hall".to_owned()),
        ..Default::default()
    }];
    let mut cameras = Vec::new();
    for (name, (position, target)) in zip(HALL_VIEWPOINTS, VIEWPOINTS) {
        let (node, camera) = camera_node(cameras.len(), name, position, target, FOV_Y);
        nodes.push(node);
        cameras.push(camera);
    }

    let root = json::Root {
        accessors: vec![positions, colors, indices],
        buffers: vec![json::Buffer {
            byte_length: bin.len().into(),
            name: None,
            uri: None,
            extensions: None,
            extras: Default::default(),
        }],
        buffer_views: vec![
            view(
                0,
                vertices_len,
                Some(Stride(VERTEX_SIZE)),
                Some(Target::ArrayBuffer),
            ),
            view(
                vertices_len,
                indices_len,
                None,
                Some(Target::ElementArrayBuffer),
            ),
        ],
        cameras,
        extensions_used: vec!["KHR_materials_unlit".to_owned()],
        materials: vec![material],
        meshes: vec![mesh],
        scene: Some(Index::new(0)),
        scenes: vec![json::Scene {
            extensions: None,
            extras: Default::default(),
            name: Some("hall".to_owned()),
            nodes: (0..nodes.len() as u32).map(Index::new).collect(),
        }],
        nodes,
        ..Default::default()
    };

    pack(&root, bin)
}

/// The name of the one Viewpoint of the tiles.
pub const TILES_VIEWPOINTS: [&str; 1] = ["room"];

/// Generates the tiles, the textured test model, as the bytes of a binary glTF file.
///
/// It is a room with one mesh of each kind that a Scene can hold. The floor has a PNG texture
/// of tiles that repeats, and vertex colors that darken it toward the wall. The wall has a JPEG
/// texture that is stretched over it once, and white vertex colors. A block has vertex colors
/// and no texture.
///
/// The Viewpoint stands at (0, 1.5, 4) and looks along -Z with a vertical field of view of 90°.
pub fn tiles() -> Vec<u8> {
    // Two by two tiles of 16 pixels, light at the top left.
    let tiles = RgbImage::from_fn(32, 32, |x, y| {
        let light = (x / 16 + y / 16) % 2 == 0;
        Rgb([if light { 200 } else { 90 }; 3])
    });
    let mut png = Cursor::new(Vec::new());
    tiles.write_to(&mut png, ImageFormat::Png).unwrap();

    // Orange on the left and teal on the right.
    let painting = RgbImage::from_fn(32, 16, |x, _| {
        Rgb(if x < 16 {
            [230, 120, 30]
        } else {
            [30, 140, 160]
        })
    });
    let mut jpeg = Vec::new();
    painting
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 95))
        .unwrap();

    let floor = Part {
        positions: [[-6., 0., 6.], [6., 0., 6.], [6., 0., -10.], [-6., 0., -10.]]
            .map(Vec3::from)
            .to_vec(),
        colors: [1., 1., 0.25, 0.25].map(Vec3::splat).to_vec(),
        // A tile is one unit of the floor wide, and the picture holds two tiles each way.
        tex_coords: vec![[-3., 3.], [3., 3.], [3., -5.], [-3., -5.]],
        indices: vec![0, 1, 2, 0, 2, 3],
        material: 0,
    };
    let wall = Part {
        positions: [
            [-6., 0., -10.],
            [6., 0., -10.],
            [6., 6., -10.],
            [-6., 6., -10.],
        ]
        .map(Vec3::from)
        .to_vec(),
        colors: vec![Vec3::ONE; 4],
        tex_coords: vec![[0., 1.], [1., 1.], [1., 0.], [0., 0.]],
        indices: vec![0, 1, 2, 0, 2, 3],
        material: 1,
    };
    let mut block = Boxes::default();
    block.add([3.5, 1., -2.5], [1., 2., 1.], |_, _| {
        Vec3::new(0.6, 0.1, 0.1)
    });
    let block = Part {
        positions: block.positions,
        colors: block.colors,
        tex_coords: Vec::new(),
        indices: block.indices,
        material: 2,
    };

    // The binary buffer: the attributes and the indices of each part, each in a view of its
    // own, and then the two pictures.
    let mut bin = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut primitives = Vec::new();
    for part in [floor, wall, block] {
        let mut attributes = BTreeMap::new();
        let mut add = |semantic, floats: Vec<f32>, type_, bounds: Option<[Vec3; 2]>| {
            let start = bin.len();
            bin.extend(floats.iter().flat_map(|float| float.to_le_bytes()));
            let count = part.positions.len();
            let mut accessor = accessor(views.len() as u32, 0, count, ComponentType::F32, type_);
            if let Some([min, max]) = bounds {
                accessor.min = Some(json::Value::from(min.to_array().to_vec()));
                accessor.max = Some(json::Value::from(max.to_array().to_vec()));
            }
            attributes.insert(Valid(semantic), Index::new(accessors.len() as u32));
            views.push(view(
                start,
                bin.len() - start,
                None,
                Some(Target::ArrayBuffer),
            ));
            accessors.push(accessor);
        };

        let flat = |vectors: &[Vec3]| vectors.iter().flat_map(|v| v.to_array()).collect();
        let min = part.positions.iter().copied().reduce(Vec3::min).unwrap();
        let max = part.positions.iter().copied().reduce(Vec3::max).unwrap();
        add(
            Semantic::Positions,
            flat(&part.positions),
            Type::Vec3,
            Some([min, max]),
        );
        add(Semantic::Colors(0), flat(&part.colors), Type::Vec3, None);
        if !part.tex_coords.is_empty() {
            add(
                Semantic::TexCoords(0),
                part.tex_coords.iter().flatten().copied().collect(),
                Type::Vec2,
                None,
            );
        }

        let start = bin.len();
        bin.extend(part.indices.iter().flat_map(|index| index.to_le_bytes()));
        let index_accessor = accessor(
            views.len() as u32,
            0,
            part.indices.len(),
            ComponentType::U16,
            Type::Scalar,
        );
        views.push(view(
            start,
            bin.len() - start,
            None,
            Some(Target::ElementArrayBuffer),
        ));
        bin.resize(bin.len().next_multiple_of(4), 0);

        primitives.push(json::mesh::Primitive {
            attributes,
            extensions: None,
            extras: Default::default(),
            indices: Some(Index::new(accessors.len() as u32)),
            material: Some(Index::new(part.material)),
            mode: Valid(json::mesh::Mode::Triangles),
            targets: None,
        });
        accessors.push(index_accessor);
    }

    let mut images = Vec::new();
    for (name, mime_type, bytes) in [
        ("tiles", "image/png", png.into_inner()),
        ("painting", "image/jpeg", jpeg),
    ] {
        images.push(json::Image {
            buffer_view: Some(Index::new(views.len() as u32)),
            mime_type: Some(json::image::MimeType(mime_type.to_owned())),
            name: Some(name.to_owned()),
            uri: None,
            extensions: None,
            extras: Default::default(),
        });
        views.push(view(bin.len(), bytes.len(), None, None));
        bin.extend(bytes);
        bin.resize(bin.len().next_multiple_of(4), 0);
    }

    let sampler = |wrap| json::texture::Sampler {
        mag_filter: Some(Valid(MagFilter::Linear)),
        min_filter: Some(Valid(MinFilter::LinearMipmapLinear)),
        wrap_s: Valid(wrap),
        wrap_t: Valid(wrap),
        ..Default::default()
    };
    let texture = |index| json::Texture {
        name: None,
        sampler: Some(Index::new(index)),
        source: Index::new(index),
        extensions: None,
        extras: Default::default(),
    };
    // The lighting is baked, so a viewer must not light the room again.
    let material = |name: &str, texture: Option<u32>| json::Material {
        name: Some(name.to_owned()),
        pbr_metallic_roughness: json::material::PbrMetallicRoughness {
            base_color_texture: texture.map(|index| json::texture::Info {
                index: Index::new(index),
                tex_coord: 0,
                extensions: None,
                extras: Default::default(),
            }),
            ..Default::default()
        },
        extensions: Some(json::extensions::material::Material {
            unlit: Some(json::extensions::material::Unlit {}),
        }),
        ..Default::default()
    };

    let [name] = TILES_VIEWPOINTS;
    let (camera_node, camera) = camera_node(0, name, [0., 1.5, 4.], [0., 1.5, -10.], FRAC_PI_2);

    let root = json::Root {
        accessors,
        buffers: vec![json::Buffer {
            byte_length: bin.len().into(),
            name: None,
            uri: None,
            extensions: None,
            extras: Default::default(),
        }],
        buffer_views: views,
        cameras: vec![camera],
        extensions_used: vec!["KHR_materials_unlit".to_owned()],
        images,
        materials: vec![
            material("floor", Some(0)),
            material("wall", Some(1)),
            material("block", None),
        ],
        meshes: vec![json::Mesh {
            extensions: None,
            extras: Default::default(),
            name: Some("room".to_owned()),
            primitives,
            weights: None,
        }],
        samplers: vec![
            sampler(WrappingMode::Repeat),
            sampler(WrappingMode::ClampToEdge),
        ],
        scene: Some(Index::new(0)),
        scenes: vec![json::Scene {
            extensions: None,
            extras: Default::default(),
            name: Some("tiles".to_owned()),
            nodes: vec![Index::new(0), Index::new(1)],
        }],
        nodes: vec![
            json::Node {
                mesh: Some(Index::new(0)),
                name: Some("room".to_owned()),
                ..Default::default()
            },
            camera_node,
        ],
        textures: vec![texture(0), texture(1)],
        ..Default::default()
    };

    pack(&root, bin)
}

/// A part of the tiles: indexed triangles of one material.
struct Part {
    positions: Vec<Vec3>,
    /// Linear colors, one per position.
    colors: Vec<Vec3>,
    /// One per position, or none for a part without a texture.
    tex_coords: Vec<[f32; 2]>,
    indices: Vec<u16>,
    /// The index of the material in the file.
    material: u32,
}

#[cfg(test)]
mod tests {
    use glam::{Vec3, Vec4};

    use super::*;
    use crate::scene::reader::{self, Mesh, Scene, TextureData, Wrap};

    fn read_hall() -> Scene {
        reader::read(&hall()).unwrap()
    }

    /// The triangles of all meshes, each as the positions and the colors of its three corners.
    fn triangles(scene: &Scene) -> impl Iterator<Item = [(Vec3, Vec4); 3]> + '_ {
        scene.meshes.iter().flat_map(|mesh: &Mesh| {
            mesh.indices.as_chunks::<3>().0.iter().map(|corners| {
                corners.map(|index| {
                    let vertex = mesh.vertices[index as usize];
                    (Vec3::from(vertex.position), Vec4::from(vertex.color))
                })
            })
        })
    }

    #[test]
    fn the_hall_has_the_six_viewpoints_of_the_prototype() {
        let scene = read_hall();

        // Name, position, and the point looked at, as in the prototype.
        let expected = [
            ("entrance", [0., 3., 12.], [0., 7., -40.]),
            ("nave", [0., 3., -30.], [0., 9., -90.]),
            ("choir", [0., 4., -72.], [0., 10., -105.]),
            ("apse", [9.5, 3., -90.], [-5., 9., -102.]),
            ("right-aisle", [10., 3., -55.], [-7., 8., -28.]),
            ("left-aisle", [-10., 3., -16.], [5., 7., -62.]),
        ];
        assert_eq!(scene.viewpoints.len(), expected.len());

        for (viewpoint, (name, position, target)) in std::iter::zip(&scene.viewpoints, expected) {
            assert_eq!(viewpoint.name, name);
            let position = Vec3::from(position);
            assert!(viewpoint.position.abs_diff_eq(position, 1e-5), "{name}");

            let to_target = Vec3::from(target) - position;
            let off_line = viewpoint.direction.cross(to_target).length() / to_target.length();
            assert!(off_line < 1e-5, "{name} looks {off_line} off its target");
            assert!(viewpoint.direction.dot(to_target) > 0., "{name} looks away");

            assert_eq!(viewpoint.fov_y, 1.05, "{name}");
        }

        let names: Vec<_> = scene.viewpoints.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, HALL_VIEWPOINTS);
    }

    #[test]
    fn the_hall_has_the_extent_and_the_boxes_of_the_prototype() {
        let scene = read_hall();

        // 380 boxes of 12 triangles each.
        assert_eq!(triangles(&scene).count(), 4560);

        let corners = || triangles(&scene).flatten().map(|(position, _)| position);
        let min = corners().reduce(Vec3::min).unwrap();
        let max = corners().reduce(Vec3::max).unwrap();
        // From the floor to the ceiling, from the last rib of the ceiling, which lies behind the
        // apse, to the back wall, and as wide as the apse.
        assert!(
            min.abs_diff_eq(Vec3::new(-16.3, -0.2, -116.4), 1e-4),
            "{min}"
        );
        assert!(max.abs_diff_eq(Vec3::new(16.3, 22.4, 24.3), 1e-4), "{max}");
    }

    /// The color of a corner of a face, where the face is given by a point that all of its
    /// corners share one coordinate with.
    fn color_at(scene: &Scene, corner: Vec3, axis: usize) -> Vec4 {
        let on_face = |position: Vec3| (position[axis] - corner[axis]).abs() < 1e-4;
        triangles(scene)
            .filter(|triangle| triangle.iter().all(|(position, _)| on_face(*position)))
            .flatten()
            .find(|(position, _)| position.abs_diff_eq(corner, 1e-4))
            .map(|(_, color)| color)
            .unwrap()
    }

    #[test]
    fn the_shading_and_the_tint_of_the_prototype_are_baked_into_the_colors() {
        let scene = read_hall();

        // The expected values are the prototype's vertex shader worked by hand for the corner,
        // and then converted from sRGB to the linear values that glTF stores.

        // A corner of the top of the altar: lit from above, tinted by its place along the hall.
        let altar = color_at(&scene, Vec3::new(2.5, 2., -98.8), 1);
        let expected = Vec4::new(0.39667, 0.11059, 0.07024, 1.);
        assert!(altar.abs_diff_eq(expected, 1e-4), "{altar}");

        // A corner of the window in the back wall, on the face that looks into the hall. A
        // window glows: its color does not depend on the light.
        let window = color_at(&scene, Vec3::new(2.5, 15.5, 23.5), 2);
        let expected = Vec4::new(1., 1., 0.00046, 1.);
        assert!(window.abs_diff_eq(expected, 1e-4), "{window}");
    }

    #[test]
    fn the_tiles_have_a_png_and_a_jpeg_texture_and_a_mesh_of_each_kind() {
        let bytes = tiles();
        let scene = reader::read(&bytes).unwrap();

        let names: Vec<_> = scene.viewpoints.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, TILES_VIEWPOINTS);

        // The pictures are in the file in their two formats.
        let contains = |magic: &[u8]| bytes.windows(magic.len()).any(|window| window == magic);
        assert!(contains(b"\x89PNG\r\n\x1a\n"));
        assert!(contains(b"\xff\xd8\xff"));

        // The floor: its tiles repeat, and its vertex colors darken them toward the wall.
        let [floor, wall, block] = &scene.meshes[..] else {
            panic!("expected three meshes, got {}", scene.meshes.len());
        };
        let tiles = &scene.textures[floor.texture.unwrap()];
        assert_eq!((tiles.width, tiles.height), (32, 32));
        assert_eq!(tiles.wrap, [Wrap::Repeat; 2]);
        let TextureData::Rgba8(pixels) = &tiles.data;
        assert_eq!(pixels[..4], [200, 200, 200, 255]);
        assert_eq!(pixels[16 * 4..][..4], [90, 90, 90, 255]);
        let colors =
            |mesh: &Mesh| -> Vec<f32> { mesh.vertices.iter().map(|v| v.color[0]).collect() };
        assert!(colors(floor).contains(&1.) && colors(floor).contains(&0.25));

        // The wall: a painting that does not repeat, with nothing baked into the vertices.
        let painting = &scene.textures[wall.texture.unwrap()];
        assert_ne!(wall.texture, floor.texture);
        assert_eq!((painting.width, painting.height), (32, 16));
        assert_eq!(painting.wrap, [Wrap::ClampToEdge; 2]);
        assert!(colors(wall).iter().all(|c| *c == 1.));

        // The block has vertex colors and no texture.
        assert_eq!(block.texture, None);
        assert!(colors(block).iter().all(|c| *c == 0.6));
    }
}
