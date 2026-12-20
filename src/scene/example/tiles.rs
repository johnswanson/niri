//! The tiles: a small textured Scene that the tests draw.

use std::f32::consts::FRAC_PI_2;
use std::io::Cursor;
use std::iter::zip;

use glam::Vec3;
use gltf::json::accessor::{ComponentType, Type};
use gltf::json::buffer::Target;
use gltf::json::mesh::Semantic;
use gltf::json::texture::{MagFilter, MinFilter, WrappingMode};
use gltf::json::validation::Checked::Valid;
use gltf::json::{self, Index};
use image::codecs::jpeg::JpegEncoder;
use image::{ImageFormat, Rgb, RgbImage};

use super::*;
use crate::scene::ktx2::{self, BlockFormat};
use crate::scene::reader::KTX2_EXTENSION;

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
    room(plain_pictures().map(RoomTexture::plain))
}

/// The PNG picture of the floor and the JPEG picture of the wall.
fn plain_pictures() -> [RoomPicture; 2] {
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

    [
        RoomPicture {
            name: "tiles",
            mime_type: "image/png",
            bytes: png.into_inner(),
        },
        RoomPicture {
            name: "painting",
            mime_type: "image/jpeg",
            bytes: jpeg,
        },
    ]
}

/// Generates the tiles with a second picture for the floor that niri cannot use: the room of
/// [`tiles`], whose floor texture also names a KTX2 file of Basis Universal data, image 2 of the
/// file with the name "tiles-basis", through `KHR_texture_basisu`. niri draws the floor from
/// its PNG picture, so the room looks as that of [`tiles`] does.
pub fn tiles_with_an_unusable_ktx2() -> Vec<u8> {
    let [floor, wall] = plain_pictures();
    let basis = ktx2::write(BlockFormat::Bc7, 4, 4, &[bc7_level(4, 4, |_, _| [0; 3])]);
    room([
        RoomTexture {
            plain: Some(floor),
            in_extension: Some(RoomPicture {
                name: "tiles-basis",
                mime_type: "image/ktx2",
                bytes: ktx2::as_basis_universal(basis),
            }),
        },
        RoomTexture::plain(wall),
    ])
}

/// Generates the tiles with their two textures compressed: the room of [`tiles`], whose
/// pictures are KTX2 files of BC7 blocks that the textures name through `KHR_texture_basisu`,
/// with no other picture.
///
/// The floor has every mip level, and the tiles are (201, 201, 201) and (90, 90, 90) in sRGB.
/// The painting has its first level alone, and is (231, 120, 30) on the left and (30, 141, 161)
/// on the right.
pub fn compressed_tiles() -> Vec<u8> {
    // Two by two tiles, light at the top left, as long as a level has a block for each tile,
    // and then their mean in linear light.
    let floor: Vec<Vec<u8>> = (0..6)
        .map(|level| {
            let size = 32 >> level;
            bc7_level(size, size, |x, y| {
                let tile = size / 8;
                match (x / tile.max(1) + y / tile.max(1)) % 2 {
                    _ if tile == 0 => [79; 3],
                    0 => [100; 3],
                    _ => [45; 3],
                }
            })
        })
        .collect();

    // Orange on the left and teal on the right.
    let painting = bc7_level(
        32,
        16,
        |x, _| {
            if x < 4 {
                [115, 60, 15]
            } else {
                [15, 70, 80]
            }
        },
    );

    room([
        RoomTexture::in_extension(RoomPicture {
            name: "tiles",
            mime_type: "image/ktx2",
            bytes: ktx2::write(BlockFormat::Bc7, 32, 32, &floor),
        }),
        RoomTexture::in_extension(RoomPicture {
            name: "painting",
            mime_type: "image/ktx2",
            bytes: ktx2::write(BlockFormat::Bc7, 32, 16, &[painting]),
        }),
    ])
}

/// Returns a BC7 block of one opaque color. The color has seven bits for each of red, green,
/// and blue, and a value `v` of them is `v << 1 | v >> 6` of 255 in sRGB.
pub fn bc7_block(color: [u8; 3]) -> [u8; 16] {
    let [red, green, blue] = color.map(|value| {
        assert!(value < 128);
        u128::from(value)
    });
    // Mode 5, from the lowest bit: the mode in six bits, of which the last is set; a rotation
    // of two bits; the two ends of a line of colors, in seven bits each for red, then for
    // green, then for blue, and in eight bits each for alpha; and for each pixel where on the
    // line it lies. All zero puts every pixel at the first end.
    let block = 1 << 5
        | red << 8
        | red << 15
        | green << 22
        | green << 29
        | blue << 36
        | blue << 43
        | 255 << 50
        | 255 << 58;
    block.to_le_bytes()
}

/// Returns the BC7 blocks of a mip level of the given size in pixels, in rows from the top. The
/// block that is `x` from the left and `y` from the top has the color `color(x, y)`, which is
/// as [`bc7_block`] takes it.
pub fn bc7_level(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut level = Vec::new();
    for y in 0..height.div_ceil(4) {
        for x in 0..width.div_ceil(4) {
            level.extend(bc7_block(color(x, y)));
        }
    }
    level
}

/// A picture of the room, as an image of the file.
struct RoomPicture {
    name: &'static str,
    mime_type: &'static str,
    bytes: Vec<u8>,
}

/// The pictures that a texture of the room names. It names at least one.
struct RoomTexture {
    /// The picture that the texture names as its source, which every reader of glTF finds.
    plain: Option<RoomPicture>,
    /// The picture that the texture names through `KHR_texture_basisu`.
    in_extension: Option<RoomPicture>,
}

impl RoomTexture {
    fn plain(picture: RoomPicture) -> Self {
        Self {
            plain: Some(picture),
            in_extension: None,
        }
    }

    fn in_extension(picture: RoomPicture) -> Self {
        Self {
            plain: None,
            in_extension: Some(picture),
        }
    }
}

/// Builds the room of the tiles with the given textures on its floor and on its wall. The
/// images of the file are the plain pictures of the two, and then those in the extension.
fn room(textures: [RoomTexture; 2]) -> Vec<u8> {
    let any_in_extension = textures.iter().any(|t| t.in_extension.is_some());
    let any_without_plain = textures.iter().any(|t| t.plain.is_none());

    // For each texture, the indices of its images in the file.
    let mut pictures = Vec::new();
    let mut plain = [None; 2];
    let mut in_extension = [None; 2];
    let [floor_texture, wall_texture] = textures;
    let (plains, extensions) = (
        [floor_texture.plain, wall_texture.plain],
        [floor_texture.in_extension, wall_texture.in_extension],
    );
    for (picture, index) in zip(plains, &mut plain).chain(zip(extensions, &mut in_extension)) {
        if let Some(picture) = picture {
            *index = Some(pictures.len() as u32);
            pictures.push(picture);
        }
    }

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
    for RoomPicture {
        name,
        mime_type,
        bytes,
    } in pictures
    {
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
    let texture = |index: usize| {
        let extensions = in_extension[index].map(|image| {
            let mut others = serde_json::Map::new();
            others.insert(
                KTX2_EXTENSION.to_owned(),
                serde_json::json!({ "source": image }),
            );
            json::extensions::texture::Texture { others }
        });
        json::Texture {
            name: None,
            sampler: Some(Index::new(index as u32)),
            // The file states that a texture has no plain picture by leaving the source out.
            source: Index::new(plain[index].unwrap_or(u32::MAX)),
            extensions,
            extras: Default::default(),
        }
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
            ..Default::default()
        }),
        ..Default::default()
    };

    let [name] = TILES_VIEWPOINTS;
    let (camera_node, camera) = camera_node(0, name, [0., 1.5, 4.], [0., 1.5, -10.], FRAC_PI_2);

    let mut extensions_used = vec!["KHR_materials_unlit".to_owned()];
    let mut extensions_required = Vec::new();
    if any_in_extension {
        extensions_used.push(KTX2_EXTENSION.to_owned());
    }
    if any_without_plain {
        // A reader that lacks the extension finds no picture in the textures.
        extensions_required.push(KTX2_EXTENSION.to_owned());
    }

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
        extensions_used,
        extensions_required,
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
