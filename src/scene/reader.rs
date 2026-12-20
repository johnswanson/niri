//! The Scene reader: the bytes of a binary glTF file in, meshes, textures, and Viewpoints out.

use std::f32::consts::PI;
use std::io::Cursor;
use std::iter::zip;
use std::{fmt, mem};

use glam::{Mat4, Vec3, Vec4};
use gltf::accessor::{DataType, Dimensions};
use gltf::buffer::Source;
use gltf::camera::Projection;
use gltf::mesh::Mode;
use gltf::texture::WrappingMode;
use gltf::{Accessor, Gltf, Node, Primitive, Semantic};
use image::{ImageFormat, ImageReader};

use super::ktx2::{self, BlockFormat, NOT_KTX2};

/// A Scene as its file gives it, ready to upload.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub meshes: Vec<Mesh>,
    /// The base color textures that the meshes use, each one once.
    pub textures: Vec<Texture>,
    /// The Viewpoints, in the order in which the file's nodes hold them.
    pub viewpoints: Vec<Viewpoint>,
    /// The textures that are drawn from their PNG or JPEG picture, because niri cannot use the
    /// KTX2 file that they also name.
    pub fallbacks: Vec<Fallback>,
}

/// A texture of the file that names two pictures, of which niri took the uncompressed one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    /// The index of the texture in the file.
    pub texture: usize,
    /// Why niri cannot use the KTX2 file, starting with the name of its image:
    /// "image 1 holds Basis Universal data".
    pub reason: String,
}

/// Triangles in the coordinates of the Scene.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    /// Three indices into `vertices` per triangle.
    pub indices: Vec<u32>,
    /// The base color texture, as an index into [`Scene::textures`]. The color of a point of the
    /// mesh is the texture's color there times the vertex color.
    pub texture: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Linear RGBA, as glTF stores vertex colors. White when the file gives the mesh no colors.
    pub color: [f32; 4],
    /// Where the vertex lies in the texture of its mesh: (0, 0) is the top left corner of the
    /// picture and (1, 1) the bottom right one. Zero when the mesh has no texture.
    pub tex_coord: [f32; 2],
}

/// A picture that meshes are painted with.
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// What the texture shows outside the coordinates from 0 to 1, across and down.
    pub wrap: [Wrap; 2],
    pub data: TextureData,
}

/// The pixels of a texture, in the form in which they are uploaded.
#[derive(Clone, PartialEq)]
pub enum TextureData {
    /// Four bytes per pixel in sRGB, as PNG and JPEG store colors: red, green, blue, and alpha.
    /// The rows go from the top of the picture down, with no padding.
    Rgba8(Vec<u8>),
    /// Blocks that the GPU samples without unpacking them, as a KTX2 file stores them. The
    /// colors are sRGB.
    Compressed {
        format: BlockFormat,
        /// The mip levels, the largest first: the first has the size of the texture, and each
        /// halves the width and the height of the one before it, rounded down, and is never
        /// less than one pixel wide or high. There is at least one, and each has the length
        /// that [`BlockFormat::len`] gives for its size. The GPU cannot make a level that the
        /// file lacks.
        levels: Vec<Vec<u8>>,
    },
}

impl Texture {
    /// Whether the texture has every mip level down to the one of one pixel, once it is on the
    /// GPU. The GPU makes the levels of uncompressed pixels.
    pub fn has_all_mip_levels(&self) -> bool {
        match &self.data {
            TextureData::Rgba8(_) => true,
            TextureData::Compressed { levels, .. } => {
                levels.len() as u32 >= ktx2::full_level_count(self.width, self.height)
            }
        }
    }
}

impl fmt::Debug for TextureData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rgba8(pixels) => write!(f, "Rgba8({} bytes)", pixels.len()),
            Self::Compressed { format, levels } => {
                let lens: Vec<usize> = levels.iter().map(Vec::len).collect();
                write!(f, "Compressed({format}, levels of {lens:?} bytes)")
            }
        }
    }
}

/// How a texture continues past its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wrap {
    #[default]
    Repeat,
    MirroredRepeat,
    ClampToEdge,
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

/// The most geometry that a Scene may have: the vertices and the indices of all its meshes
/// together, with a mesh of the file counted once for each node that uses it.
///
/// The bound is on what a file makes niri allocate, which the size of the file does not limit:
/// a small file can use one mesh in any number of nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub vertices: usize,
    pub indices: usize,
}

impl Default for Limits {
    /// 16 million vertices and 16 million triangles, which take 768 MB in each copy that niri
    /// holds of a Scene.
    fn default() -> Self {
        Self {
            vertices: 16_000_000,
            indices: 48_000_000,
        }
    }
}

/// Reads the contents of a binary glTF file.
///
/// Refuses a file whose geometry is over the default [`Limits`].
pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    read_within(bytes, Limits::default())
}

fn read_within(bytes: &[u8], limits: Limits) -> Result<Scene, ReadError> {
    check_header(bytes)?;
    let gltf = Gltf::from_slice(bytes).map_err(|err| invalid(err.to_string()))?;

    // The gltf crate lets these pass together with the one that niri reads.
    let unread = ["EXT_texture_webp", "MSFT_texture_dds"];
    if let Some(extension) = gltf.extensions_required().find(|e| unread.contains(e)) {
        return Err(invalid(format!(
            "it lists {extension} under extensionsRequired, which niri does not read"
        )));
    }

    let root = gltf
        .default_scene()
        .or_else(|| gltf.scenes().next())
        .ok_or_else(|| invalid("it has no scene".to_owned()))?;

    let mut reading = Reading {
        blob: gltf.blob.as_deref().unwrap_or_default(),
        images: gltf.images().collect(),
        seen: vec![false; gltf.nodes().len()],
        textures: vec![None; gltf.textures().len()],
        pictures: vec![Vec::new(); gltf.images().len()],
        left: limits,
        limits,
        scene: Scene::default(),
    };
    reading.read_nodes(root.nodes())?;

    let scene = reading.scene;
    if scene.viewpoints.is_empty() {
        return Err(ReadError::NoViewpoints);
    }
    Ok(scene)
}

/// The state of reading one file.
struct Reading<'a> {
    /// The binary buffer of the file.
    blob: &'a [u8],
    /// The images of the file.
    images: Vec<gltf::Image<'a>>,
    /// Whether each node of the file was visited. A file whose nodes do not form a tree would
    /// otherwise be walked without end.
    seen: Vec<bool>,
    /// For each texture of the file that was read, its index in the Scene.
    textures: Vec<Option<usize>>,
    /// For each image of the file, the textures of the Scene that hold its picture.
    pictures: Vec<Vec<usize>>,
    /// The most geometry that the Scene may have.
    limits: Limits,
    /// How much more geometry the Scene may get.
    left: Limits,
    scene: Scene,
}

impl Reading<'_> {
    /// Adds the meshes and the Viewpoints of the given nodes and of their descendants to the
    /// Scene: each node, then its children in their order, before the node that follows it.
    fn read_nodes<'n>(&mut self, roots: impl Iterator<Item = Node<'n>>) -> Result<(), ReadError> {
        // The nodes that are still to be read, the next one last, each with the transform of its
        // parent. A list and not a function that calls itself, so that a deep chain of nodes
        // cannot overflow the stack.
        let mut pending: Vec<(Node, Mat4)> = roots.map(|node| (node, Mat4::IDENTITY)).collect();
        pending.reverse();

        while let Some((node, parent_transform)) = pending.pop() {
            if mem::replace(&mut self.seen[node.index()], true) {
                return Err(invalid(format!(
                    "node {} has more than one parent, or is its own descendant",
                    node.index()
                )));
            }

            let transform = parent_transform * Mat4::from_cols_array_2d(&node.transform().matrix());

            if let Some(viewpoint) = viewpoint(&node, transform)? {
                self.scene.viewpoints.push(viewpoint);
            }

            for primitive in node.mesh().iter().flat_map(|mesh| mesh.primitives()) {
                if let Some(mesh) = self.read_primitive(&primitive, transform)? {
                    self.scene.meshes.push(mesh);
                }
            }

            let first_child = pending.len();
            pending.extend(node.children().map(|child| (child, transform)));
            pending[first_child..].reverse();
        }
        Ok(())
    }

    /// Reads one primitive of a glTF mesh, with its positions moved by `transform`.
    ///
    /// Returns `None` for a primitive that is not a list of triangles with positions, since
    /// there is nothing in it to draw.
    ///
    /// Of the material, only the base color is read: its texture, and its factor, which is
    /// multiplied into the vertex colors.
    fn read_primitive(
        &mut self,
        primitive: &Primitive,
        transform: Mat4,
    ) -> Result<Option<Mesh>, ReadError> {
        use DataType::{F32, U16, U32, U8};
        use Dimensions::{Scalar, Vec2 as V2, Vec3 as V3, Vec4 as V4};

        let blob = self.blob;

        if primitive.mode() != Mode::Triangles {
            return Ok(None);
        }
        const COUNTED: &str = " together, with a mesh counted once for each node that uses it";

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

        let base_color = primitive.material().pbr_metallic_roughness();
        // A texture without the coordinates that place it on the mesh cannot be drawn.
        let textured = base_color.base_color_texture().and_then(|info| {
            let tex_coords = primitive.get(&Semantic::TexCoords(info.tex_coord()))?;
            Some((info, tex_coords))
        });
        if let Some((_, tex_coords)) = &textured {
            check_accessor(tex_coords, blob, &[(U8, V2), (U16, V2), (F32, V2)])?;
        }

        // Before any of the primitive is copied, so that a file over the bound makes niri
        // allocate nothing for the part that is over.
        let vertex_count = positions.count();
        let index_count = primitive.indices().map_or(vertex_count, |i| i.count());
        self.left.vertices = self
            .left
            .vertices
            .checked_sub(vertex_count)
            .ok_or_else(|| {
                let max = self.limits.vertices;
                invalid(format!("its meshes have more than {max} vertices{COUNTED}"))
            })?;
        self.left.indices = self.left.indices.checked_sub(index_count).ok_or_else(|| {
            let max = self.limits.indices;
            invalid(format!("its meshes have more than {max} indices{COUNTED}"))
        })?;

        // The checks above are what makes these reads sure to find their data.
        let reader = primitive.reader(|_| Some(blob));
        let Some(positions) = reader.read_positions() else {
            return Ok(None);
        };
        let factor = base_color.base_color_factor();
        let mut vertices: Vec<_> = positions
            .map(|position| Vertex {
                position: transform.transform_point3(position.into()).into(),
                color: factor,
                tex_coord: [0.; 2],
            })
            .collect();

        if let Some(colors) = reader.read_colors(0) {
            for (vertex, color) in zip(&mut vertices, colors.into_rgba_f32()) {
                vertex.color = (Vec4::from(color) * Vec4::from(factor)).into();
            }
        }

        let mut texture = None;
        if let Some((info, _)) = textured {
            if let Some(tex_coords) = reader.read_tex_coords(info.tex_coord()) {
                for (vertex, tex_coord) in zip(&mut vertices, tex_coords.into_f32()) {
                    vertex.tex_coord = tex_coord;
                }
                texture = Some(self.texture(&info.texture())?);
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

        Ok(Some(Mesh {
            vertices,
            indices,
            texture,
        }))
    }

    /// Returns the index in the Scene of a texture of the file, which is read on its first use.
    ///
    /// Textures of the file that have the same picture and wrap in the same way are one texture
    /// of the Scene. A picture is decoded once, also when its textures wrap in different ways.
    ///
    /// A texture can name two pictures: a KTX2 file through `KHR_texture_basisu`, and a picture
    /// for the readers that lack the extension. The first is taken if niri can use it. Otherwise
    /// the second is taken, and [`Scene::fallbacks`] records that.
    fn texture(&mut self, texture: &gltf::Texture) -> Result<usize, ReadError> {
        if let Some(index) = self.textures[texture.index()] {
            return Ok(index);
        }

        let in_extension = match texture.extension_value(KTX2_EXTENSION) {
            Some(extension) => {
                let image = extension.get("source").and_then(|source| source.as_u64());
                let image = image.filter(|image| *image < self.images.len() as u64);
                Some(image.ok_or_else(|| {
                    invalid(format!(
                        "texture {} names no image of the file in {KTX2_EXTENSION}",
                        texture.index()
                    ))
                })? as usize)
            }
            None => None,
        };
        let plain = texture.source().map(|image| image.index());
        let wrap = wrap(texture);
        let in_extension =
            in_extension.map(|image| self.texture_of_image(image, Slot::Extension, wrap));
        let index = match (in_extension, plain) {
            (Some(Ok(index)), _) => index,
            (Some(Err(reason)), None) => return Err(invalid(reason)),
            (Some(Err(reason)), Some(plain)) => {
                // Of two pictures that niri cannot use, the fault of the KTX2 file is reported.
                let Ok(index) = self.texture_of_image(plain, Slot::Plain, wrap) else {
                    return Err(invalid(reason));
                };
                self.scene.fallbacks.push(Fallback {
                    texture: texture.index(),
                    reason,
                });
                index
            }
            (None, Some(plain)) => self
                .texture_of_image(plain, Slot::Plain, wrap)
                .map_err(invalid)?,
            (None, None) => {
                let index = texture.index();
                let extensions = texture.extensions().into_iter().flatten();
                let extensions: Vec<&str> = extensions.map(|(name, _)| name.as_str()).collect();
                return Err(invalid(if extensions.is_empty() {
                    format!("texture {index} names no picture")
                } else {
                    format!(
                        "texture {index} names no picture that niri reads: its only \
                         extensions are {}, and niri reads {KTX2_EXTENSION}",
                        extensions.join(", ")
                    )
                }));
            }
        };
        self.textures[texture.index()] = Some(index);
        Ok(index)
    }

    /// Returns the index in the Scene of the texture that holds the picture of the image
    /// `image` of the file and wraps as given. The picture is read if no texture holds it yet.
    ///
    /// `slot` is where the texture of the file names the image. Fails if niri cannot use the
    /// picture there, with what is wrong with it: "image 1 is not a KTX2 file".
    fn texture_of_image(
        &mut self,
        image: usize,
        slot: Slot,
        wrap: [Wrap; 2],
    ) -> Result<usize, String> {
        let with_picture = &self.pictures[image];
        let textures = &self.scene.textures;

        let texture = match with_picture.first() {
            None => read_texture(&self.images[image], slot, wrap, self.blob)?,
            Some(first) => {
                let first = &textures[*first];
                // The picture was read from the plain slot, which let it be a PNG.
                if slot == Slot::Extension && matches!(first.data, TextureData::Rgba8(_)) {
                    return Err(image_fault(&self.images[image], NOT_KTX2));
                }
                if let Some(same) = with_picture.iter().find(|i| textures[**i].wrap == wrap) {
                    return Ok(*same);
                }
                Texture {
                    wrap,
                    ..first.clone()
                }
            }
        };

        let index = self.scene.textures.len();
        self.scene.textures.push(texture);
        self.pictures[image].push(index);
        Ok(index)
    }
}

/// Where a texture of the file names an image as its picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// As its source, where the picture may be a PNG, a JPEG, or a KTX2 file.
    Plain,
    /// In `KHR_texture_basisu`, where the picture must be a KTX2 file.
    Extension,
}

/// The glTF extension through which a texture names a KTX2 file as its picture.
pub(super) const KTX2_EXTENSION: &str = "KHR_texture_basisu";

/// Returns what is wrong with an image of the file that niri cannot use, starting with the name
/// of the image. `fault` follows the name: "is empty".
fn image_fault(image: &gltf::Image, fault: &str) -> String {
    let name = match image.name() {
        Some(name) => format!("image {} ({name:?})", image.index()),
        None => format!("image {}", image.index()),
    };
    format!("{name} {fault}")
}

/// Reads the picture of an image of the file into a texture that wraps as given: a PNG or a
/// JPEG picture is decoded, and a KTX2 file is taken as it is. In [`Slot::Extension`], any
/// picture other than a KTX2 file is refused.
///
/// Fails with what [`image_fault`] returns.
///
/// The filters that the file asks for are not read: every texture is drawn with mipmaps.
fn read_texture(
    image: &gltf::Image,
    slot: Slot,
    wrap: [Wrap; 2],
    blob: &[u8],
) -> Result<Texture, String> {
    let fail = |fault: &str| Err(image_fault(image, fault));

    let gltf::image::Source::View { view, .. } = image.source() else {
        return fail("has its data outside the file");
    };
    if !matches!(view.buffer().source(), Source::Bin) {
        return fail("has its data outside the file");
    }
    let bytes = view
        .offset()
        .checked_add(view.length())
        .and_then(|end| blob.get(view.offset()..end));
    let Some(bytes) = bytes else {
        return fail("reaches past the end of its data");
    };

    // The format is told from the data, and not from the type that the file states.
    if ktx2::is_ktx2(bytes) || slot == Slot::Extension {
        let picture = match ktx2::read(bytes) {
            Ok(picture) => picture,
            Err(reason) => return fail(&reason),
        };
        return Ok(Texture {
            width: picture.width,
            height: picture.height,
            wrap,
            data: TextureData::Compressed {
                format: picture.format,
                levels: picture.levels.iter().map(|level| level.to_vec()).collect(),
            },
        });
    }

    let Ok(reader) = ImageReader::new(Cursor::new(bytes)).with_guessed_format() else {
        return fail("cannot be read");
    };
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png) | Some(ImageFormat::Jpeg)
    ) {
        return fail("is not a PNG or JPEG image, nor a KTX2 file");
    }
    let pixels = match reader.decode() {
        Ok(decoded) => decoded.into_rgba8(),
        Err(err) => return fail(&format!("cannot be decoded: {err}")),
    };
    if pixels.width() == 0 || pixels.height() == 0 {
        return fail("is empty");
    }

    Ok(Texture {
        width: pixels.width(),
        height: pixels.height(),
        wrap,
        data: TextureData::Rgba8(pixels.into_raw()),
    })
}

/// Returns how a texture of the file wraps, across and down.
fn wrap(texture: &gltf::Texture) -> [Wrap; 2] {
    let wrap = |mode| match mode {
        WrappingMode::Repeat => Wrap::Repeat,
        WrappingMode::MirroredRepeat => Wrap::MirroredRepeat,
        WrappingMode::ClampToEdge => Wrap::ClampToEdge,
    };
    let sampler = texture.sampler();
    [wrap(sampler.wrap_s()), wrap(sampler.wrap_t())]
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

/// Returns the Viewpoint that a node holds: a perspective camera with a name.
///
/// The name is that of the node, which is what a 3D tool shows as the name of the camera object,
/// or else that of the camera itself.
///
/// Refuses a Viewpoint from which no picture can be drawn: one at no finite position, one that
/// looks in no direction, as under a node with a scale of zero, and one whose field of view is
/// not between nothing and half a turn.
fn viewpoint(node: &Node, transform: Mat4) -> Result<Option<Viewpoint>, ReadError> {
    let Some(camera) = node.camera() else {
        return Ok(None);
    };
    let Projection::Perspective(perspective) = camera.projection() else {
        return Ok(None);
    };
    let Some(name) = node.name().or(camera.name()) else {
        return Ok(None);
    };
    let fail = |reason: &str| Err(invalid(format!("the camera {name:?} {reason}")));

    let position = transform.transform_point3(Vec3::ZERO);
    if !position.is_finite() {
        return fail("has no finite position");
    }
    // A glTF camera looks along its own -Z axis. A transform that flattens that axis leaves a
    // direction of rounding errors, which is told by its length beside the lengths that the
    // transform gives the axes.
    let direction = transform.transform_vector3(Vec3::NEG_Z);
    let axes = [transform.x_axis, transform.y_axis, transform.z_axis];
    let scale = axes.map(|axis| axis.truncate().length());
    let scale = scale.into_iter().fold(0., f32::max);
    let direction = direction
        .try_normalize()
        .filter(|unit| unit.is_finite() && direction.length() > scale * 1e-4);
    let Some(direction) = direction else {
        return fail("looks in no direction: is a scale of its node, or of a parent, zero?");
    };
    let fov_y = perspective.yfov();
    if !(fov_y > 0. && fov_y < PI) {
        return fail(&format!(
            "has a vertical field of view of {fov_y} radians, which is not between 0 and π"
        ));
    }

    Ok(Some(Viewpoint {
        name: name.to_owned(),
        position,
        direction,
        fov_y,
    }))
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

        let vertex = |position| Vertex {
            position,
            color: [1., 1., 1., 1.],
            tex_coord: [0., 0.],
        };
        assert_eq!(
            scene.meshes,
            [Mesh {
                vertices: vec![
                    vertex([0., 0., 0.]),
                    vertex([1., 0., 0.]),
                    vertex([0., 1., 0.]),
                ],
                indices: vec![0, 1, 2],
                texture: None,
            }]
        );
        assert_eq!(scene.textures, []);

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

    /// Encodes a picture of the given size whose pixel at (x, y) is `pixel(x, y)`.
    fn encode(
        format: image::ImageFormat,
        (width, height): (u32, u32),
        pixel: impl Fn(u32, u32) -> [u8; 3],
    ) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| image::Rgb(pixel(x, y)));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    /// The triangle of [`triangle_and_camera`] with a material whose base color texture is the
    /// picture that `image` holds, and with the texture coordinates (0, 0), (1, 0), and (0, 1).
    fn textured_triangle(image: &[u8]) -> (serde_json::Value, Vec<u8>) {
        let (mut json, mut bin) = triangle_and_camera();
        bin.extend(f32_bytes(&[0., 0., 1., 0., 0., 1.]));
        bin.extend(image);
        json["buffers"][0]["byteLength"] = json!(bin.len());
        json["bufferViews"].as_array_mut().unwrap().extend([
            json!({ "buffer": 0, "byteOffset": 36, "byteLength": 24 }),
            json!({ "buffer": 0, "byteOffset": 60, "byteLength": image.len() }),
        ]);
        json["accessors"].as_array_mut().unwrap().push(json!({
            "bufferView": 1,
            "componentType": 5126,
            "count": 3,
            "type": "VEC2",
        }));
        json["meshes"][0]["primitives"][0] = json!({
            "attributes": { "POSITION": 0, "TEXCOORD_0": 1 },
            "material": 0,
        });
        json["materials"] = json!([{
            "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } },
        }]);
        json["textures"] = json!([{ "source": 0 }]);
        json["images"] = json!([{ "name": "bricks", "bufferView": 2, "mimeType": "image/png" }]);
        (json, bin)
    }

    #[test]
    fn a_png_texture_is_decoded_and_its_mesh_refers_to_it() {
        // Red on the left, blue on the right, and darker in the lower row.
        let pixel = |x, y| match (x, y) {
            (0, 0) => [255, 0, 0],
            (1, 0) => [0, 0, 255],
            (0, _) => [100, 0, 0],
            _ => [0, 0, 100],
        };
        let (json, bin) = textured_triangle(&encode(image::ImageFormat::Png, (2, 2), pixel));

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(
            scene.textures,
            [Texture {
                width: 2,
                height: 2,
                wrap: [Wrap::Repeat, Wrap::Repeat],
                data: TextureData::Rgba8(vec![
                    255, 0, 0, 255, 0, 0, 255, 255, 100, 0, 0, 255, 0, 0, 100, 255,
                ]),
            }]
        );
        let mesh = &scene.meshes[0];
        assert_eq!(mesh.texture, Some(0));
        let tex_coords: Vec<_> = mesh.vertices.iter().map(|v| v.tex_coord).collect();
        assert_eq!(tex_coords, [[0., 0.], [1., 0.], [0., 1.]]);
    }

    #[test]
    fn a_scene_can_be_sent_to_another_thread() {
        fn assert_send<T: Send>() {}
        assert_send::<Scene>();
    }

    #[test]
    fn a_jpeg_texture_is_decoded() {
        let jpeg = encode(image::ImageFormat::Jpeg, (16, 8), |_, _| [200, 40, 40]);
        let (mut json, bin) = textured_triangle(&jpeg);
        json["images"][0]["mimeType"] = json!("image/jpeg");

        let scene = read(&glb(&json, &bin)).unwrap();

        let texture = &scene.textures[0];
        assert_eq!((texture.width, texture.height), (16, 8));
        let TextureData::Rgba8(pixels) = &texture.data else {
            panic!("expected uncompressed pixels, got {:?}", texture.data);
        };
        assert_eq!(pixels.len(), 16 * 8 * 4);
        // JPEG does not keep colors exactly.
        for pixel in pixels.as_chunks::<4>().0 {
            let close = zip(pixel, [200, 40, 40, 255]).all(|(a, e): (&u8, u8)| a.abs_diff(e) <= 4);
            assert!(close, "{pixel:?}");
        }
    }

    #[test]
    fn a_texture_that_cannot_be_decoded_is_refused_by_name() {
        // A PNG that is cut short.
        let png = encode(image::ImageFormat::Png, (8, 8), |x, y| {
            [x as u8, y as u8, 0]
        });
        let (json, bin) = textured_triangle(&png[..png.len() / 2]);
        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected an error");
        };
        assert!(reason.contains(r#"image 0 ("bricks")"#), "{reason}");

        // Bytes that are no picture, in an image without a name.
        let (mut json, bin) = textured_triangle(b"neither a PNG nor a JPEG picture");
        json["images"][0].as_object_mut().unwrap().remove("name");
        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected an error");
        };
        assert!(reason.contains("image 0 is not a PNG or JPEG"), "{reason}");

        // The same file reads when no mesh uses the texture.
        json["meshes"][0]["primitives"][0]
            .as_object_mut()
            .unwrap()
            .remove("material");
        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(scene.textures, []);
        assert_eq!(scene.meshes[0].texture, None);
    }

    #[test]
    fn a_texture_wraps_as_its_sampler_says() {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [0, 0, 0]);
        let (mut json, bin) = textured_triangle(&png);
        // 33648 is mirrored repeat, and 33071 is clamp to edge.
        json["samplers"] = json!([{ "wrapS": 33648, "wrapT": 33071 }]);
        json["textures"][0]["sampler"] = json!(0);

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(
            scene.textures[0].wrap,
            [Wrap::MirroredRepeat, Wrap::ClampToEdge]
        );
    }

    #[test]
    fn a_texture_that_two_meshes_use_is_read_once() {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [0, 0, 0]);
        let (mut json, bin) = textured_triangle(&png);
        let primitive = json["meshes"][0]["primitives"][0].clone();
        json["meshes"][0]["primitives"]
            .as_array_mut()
            .unwrap()
            .push(primitive);

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.textures.len(), 1);
        let textures: Vec<_> = scene.meshes.iter().map(|mesh| mesh.texture).collect();
        assert_eq!(textures, [Some(0), Some(0)]);
    }

    #[test]
    fn a_mesh_without_texture_coordinates_has_no_texture() {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [0, 0, 0]);
        let (mut json, bin) = textured_triangle(&png);
        json["meshes"][0]["primitives"][0]["attributes"] = json!({ "POSITION": 0 });

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.meshes[0].texture, None);
        assert_eq!(scene.textures, []);
    }

    #[test]
    fn the_base_color_factor_is_multiplied_into_the_vertex_colors() {
        // No vertex colors: the factor alone.
        let (mut json, bin) = triangle_and_camera();
        json["meshes"][0]["primitives"][0]["material"] = json!(0);
        json["materials"] = json!([{
            "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.25, 1.0, 1.0] },
        }]);
        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(scene.meshes[0].vertices[0].color, [0.5, 0.25, 1., 1.]);

        // Vertex colors of 1, 1, and 0.5 in the first vertex.
        let (mut json, mut bin) = triangle_and_camera();
        bin.extend(f32_bytes(&[1., 1., 0.5, 0., 0., 0., 0., 0., 0.]));
        json["buffers"][0]["byteLength"] = json!(72);
        json["bufferViews"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "buffer": 0, "byteOffset": 36, "byteLength": 36 }));
        json["accessors"].as_array_mut().unwrap().push(json!({
            "bufferView": 1,
            "componentType": 5126,
            "count": 3,
            "type": "VEC3",
        }));
        json["meshes"][0]["primitives"][0] = json!({
            "attributes": { "POSITION": 0, "COLOR_0": 1 },
            "material": 0,
        });
        json["materials"] = json!([{
            "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.25, 1.0, 1.0] },
        }]);
        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(scene.meshes[0].vertices[0].color, [0.5, 0.25, 0.5, 1.]);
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
    fn a_viewpoint_that_no_camera_can_be_made_of_is_refused_by_name() {
        let refusal = |json: &serde_json::Value, bin: &[u8]| {
            let read = read(&glb(json, bin));
            let Err(ReadError::Invalid(reason)) = read else {
                panic!(
                    "expected an error, got {:?}",
                    read.map(|scene| scene.viewpoints)
                );
            };
            assert!(reason.contains("\"door\""), "{reason}");
            reason
        };

        // A node with a scale of zero looks in no direction.
        let (mut json, bin) = triangle_and_camera();
        json["nodes"][1]["scale"] = json!([0.0, 0.0, 0.0]);
        assert!(refusal(&json, &bin).contains("direction"));

        // So does a camera under a parent that flattens the axis along which it looks, which
        // the quarter turn of this camera makes the parent's X.
        let (mut json, bin) = triangle_and_camera();
        json["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "children": [1], "scale": [0.0, 1.0, 1.0] }));
        json["scenes"][0]["nodes"] = json!([0, 2]);
        assert!(refusal(&json, &bin).contains("direction"));

        // A field of view of half a turn or more shows nothing.
        let (mut json, bin) = triangle_and_camera();
        json["cameras"][0]["perspective"]["yfov"] = json!(3.2);
        assert!(refusal(&json, &bin).contains("field of view"));

        // A position past what a float holds.
        let (mut json, bin) = triangle_and_camera();
        json["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "children": [1], "scale": [3e38, 3e38, 3e38] }));
        json["scenes"][0]["nodes"] = json!([0, 2]);
        assert!(refusal(&json, &bin).contains("position"));

        // A camera that is not a Viewpoint is not looked at.
        let (mut json, bin) = triangle_and_camera();
        json["cameras"][0]["perspective"]["yfov"] = json!(3.2);
        json["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": "window", "camera": 1 }));
        json["nodes"][1].as_object_mut().unwrap().remove("name");
        json["cameras"].as_array_mut().unwrap().push(json!({
            "type": "perspective",
            "perspective": { "yfov": 0.8, "znear": 0.1 },
        }));
        json["scenes"][0]["nodes"] = json!([0, 1, 2]);
        assert!(read(&glb(&json, &bin)).is_ok());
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
    fn a_chain_of_nodes_of_any_depth_is_read() {
        let (mut json, bin) = triangle_and_camera();
        // Under the camera hangs a chain of nodes, each the only child of the one before it,
        // with the triangle at its end, 5 units along the +X of the last node.
        let depth = 200_000;
        let nodes = json["nodes"].as_array_mut().unwrap();
        nodes[1]["children"] = json!([2]);
        for index in 2..depth {
            nodes.push(json!({ "children": [index + 1] }));
        }
        nodes.push(json!({ "mesh": 0, "translation": [5.0, 0.0, 0.0] }));
        json["scenes"][0]["nodes"] = json!([1]);

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.meshes.len(), 1);
        // The camera's quarter turn makes the triangle's +X the Scene's -Z.
        let corner = Vec3::from(positions(&scene.meshes[0])[0]);
        assert!(corner.abs_diff_eq(Vec3::new(1., 2., -2.), 1e-5), "{corner}");
    }

    #[test]
    fn a_primitive_that_is_not_a_list_of_triangles_is_left_out() {
        let (mut json, bin) = triangle_and_camera();
        // Mode 1 is lines.
        json["meshes"][0]["primitives"][0]["mode"] = json!(1);

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.meshes, []);
    }

    #[test]
    fn a_file_that_requires_an_extension_other_than_unlit_is_refused() {
        let (mut json, bin) = triangle_and_camera();
        json["extensionsUsed"] = json!(["KHR_draco_mesh_compression"]);
        json["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected an error");
        };
        assert!(reason.contains("extensionsRequired"), "{reason}");

        // An extension that the file only uses does not stand in the way.
        json["extensionsUsed"] = json!(["KHR_lights_punctual", "KHR_texture_transform"]);
        json["extensionsRequired"] = json!(["KHR_materials_unlit"]);
        assert!(read(&glb(&json, &bin)).is_ok());
    }

    #[test]
    fn only_the_scene_that_the_file_names_as_its_default_is_read() {
        let (mut json, bin) = triangle_and_camera();
        // The triangle and the camera `door` are in the first scene, and the second is the
        // default.
        json["nodes"].as_array_mut().unwrap().extend([
            json!({ "mesh": 0, "translation": [5.0, 0.0, 0.0] }),
            json!({ "name": "window", "camera": 0 }),
        ]);
        json["scenes"] = json!([{ "nodes": [0, 1] }, { "nodes": [2, 3] }]);
        json["scene"] = json!(1);

        let scene = read(&glb(&json, &bin)).unwrap();

        let names: Vec<_> = scene.viewpoints.iter().map(|v| &v.name).collect();
        assert_eq!(names, ["window"]);
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(positions(&scene.meshes[0])[0], [5., 0., 0.]);
    }

    #[test]
    fn a_mesh_that_two_nodes_use_is_read_once_for_each() {
        let (mut json, bin) = triangle_and_camera();
        json["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "mesh": 0, "translation": [5.0, 0.0, 0.0] }));
        json["scenes"][0]["nodes"] = json!([0, 1, 2]);

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.meshes.len(), 2);
        assert_eq!(positions(&scene.meshes[1])[0], [5., 0., 0.]);
    }

    /// The textured triangle with a second primitive, whose material has a second texture of
    /// the same picture.
    fn two_textures_of_one_image() -> (serde_json::Value, Vec<u8>) {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [0, 0, 0]);
        let (mut json, bin) = textured_triangle(&png);
        json["textures"] = json!([{ "source": 0 }, { "source": 0 }]);
        json["materials"].as_array_mut().unwrap().push(json!({
            "pbrMetallicRoughness": { "baseColorTexture": { "index": 1 } },
        }));
        let mut primitive = json["meshes"][0]["primitives"][0].clone();
        primitive["material"] = json!(1);
        json["meshes"][0]["primitives"]
            .as_array_mut()
            .unwrap()
            .push(primitive);
        (json, bin)
    }

    #[test]
    fn a_picture_that_two_textures_use_is_read_once() {
        let (json, bin) = two_textures_of_one_image();

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.textures.len(), 1);
        assert_eq!(scene.meshes[0].texture, Some(0));
        assert_eq!(scene.meshes[1].texture, Some(0));
    }

    #[test]
    fn a_picture_is_read_once_for_each_way_in_which_its_textures_wrap() {
        let (mut json, bin) = two_textures_of_one_image();
        // 33071 is clamp to edge.
        json["samplers"] = json!([{ "wrapS": 33071 }]);
        json["textures"] = json!([
            { "source": 0 },
            { "source": 0, "sampler": 0 },
            { "source": 0, "sampler": 0 },
        ]);
        json["materials"].as_array_mut().unwrap().push(json!({
            "pbrMetallicRoughness": { "baseColorTexture": { "index": 2 } },
        }));
        let mut primitive = json["meshes"][0]["primitives"][0].clone();
        primitive["material"] = json!(2);
        json["meshes"][0]["primitives"]
            .as_array_mut()
            .unwrap()
            .push(primitive);

        let scene = read(&glb(&json, &bin)).unwrap();

        let wraps: Vec<_> = scene.textures.iter().map(|t| t.wrap).collect();
        assert_eq!(
            wraps,
            [
                [Wrap::Repeat, Wrap::Repeat],
                [Wrap::ClampToEdge, Wrap::Repeat]
            ]
        );
        assert_eq!(scene.textures[0].data, scene.textures[1].data);
        let textures: Vec<_> = scene.meshes.iter().map(|mesh| mesh.texture).collect();
        assert_eq!(textures, [Some(0), Some(1), Some(1)]);
    }

    /// The triangle of [`triangle_and_camera`], used by `count` nodes.
    fn instanced_triangle(count: usize) -> (serde_json::Value, Vec<u8>) {
        let (mut json, bin) = triangle_and_camera();
        let nodes = json["nodes"].as_array_mut().unwrap();
        for i in 1..count {
            nodes.push(json!({ "mesh": 0, "translation": [i as f32, 0.0, 0.0] }));
        }
        json["scenes"][0]["nodes"] = json!((0..=count).collect::<Vec<_>>());
        (json, bin)
    }

    #[test]
    fn a_mesh_that_hundreds_of_nodes_use_is_read() {
        let (json, bin) = instanced_triangle(500);

        let scene = read(&glb(&json, &bin)).unwrap();

        assert_eq!(scene.meshes.len(), 500);
    }

    #[test]
    fn a_file_whose_meshes_pass_the_bound_together_is_refused() {
        let (json, bin) = instanced_triangle(3);
        let bytes = glb(&json, &bin);

        // Three nodes with the triangle make nine vertices and nine indices.
        let nine = Limits {
            vertices: 9,
            indices: 9,
        };
        assert!(read_within(&bytes, nine).is_ok());

        let Err(ReadError::Invalid(reason)) = read_within(
            &bytes,
            Limits {
                vertices: 8,
                ..nine
            },
        ) else {
            panic!("expected an error");
        };
        assert!(reason.contains("more than 8 vertices"), "{reason}");

        let Err(ReadError::Invalid(reason)) = read_within(&bytes, Limits { indices: 8, ..nine })
        else {
            panic!("expected an error");
        };
        assert!(reason.contains("more than 8 indices"), "{reason}");
    }

    #[test]
    fn a_texture_whose_only_picture_is_in_an_extension_is_refused() {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [0, 0, 0]);
        let (mut json, bin) = textured_triangle(&png);
        json["extensionsUsed"] = json!(["KHR_texture_basisu"]);
        json["textures"] = json!([{ "extensions": { "KHR_texture_basisu": { "source": 0 } } }]);

        assert!(matches!(
            read(&glb(&json, &bin)),
            Err(ReadError::Invalid(_))
        ));
    }

    #[test]
    fn a_png_in_the_extension_is_refused_also_when_another_texture_has_read_it() {
        let textures = [
            json!({ "source": 0 }),
            json!({ "extensions": { "KHR_texture_basisu": { "source": 0 } } }),
        ];
        // The first primitive has the first texture, so each order reads the PNG first through
        // another of the two.
        for order in [[0, 1], [1, 0]] {
            let (mut json, bin) = two_textures_of_one_image();
            json["extensionsUsed"] = json!(["KHR_texture_basisu"]);
            json["textures"] = json!(order.map(|i| textures[i].clone()));

            let result = read(&glb(&json, &bin));
            let Err(ReadError::Invalid(reason)) = result else {
                panic!("expected the file to be refused with the textures in the order {order:?}");
            };
            assert_eq!(reason, "image 0 (\"bricks\") is not a KTX2 file");
        }
    }

    /// A KTX2 file of BC7 blocks: 8 × 8 pixels, with the mip levels of 4 × 4 and of 2 × 2
    /// pixels, and without the last one. The blocks of a level are filled with its number.
    fn ktx2_picture() -> Vec<u8> {
        let levels = [vec![0; 64], vec![1; 16], vec![2; 16]];
        ktx2::write(BlockFormat::Bc7, 8, 8, &levels)
    }

    /// The triangle whose texture names `image` through `KHR_texture_basisu` and names no other
    /// picture, as a file does that requires the extension.
    fn triangle_with_a_picture_in_the_extension(image: &[u8]) -> (serde_json::Value, Vec<u8>) {
        let (mut json, bin) = textured_triangle(image);
        json["extensionsUsed"] = json!(["KHR_texture_basisu"]);
        json["extensionsRequired"] = json!(["KHR_texture_basisu"]);
        json["textures"] = json!([{ "extensions": { "KHR_texture_basisu": { "source": 0 } } }]);
        json["images"][0]["mimeType"] = json!("image/ktx2");
        (json, bin)
    }

    #[test]
    fn a_ktx2_texture_of_bc7_blocks_is_taken_as_it_is_with_its_mip_levels() {
        let (json, bin) = triangle_with_a_picture_in_the_extension(&ktx2_picture());

        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(
            scene.textures,
            [Texture {
                width: 8,
                height: 8,
                wrap: [Wrap::Repeat; 2],
                data: TextureData::Compressed {
                    format: BlockFormat::Bc7,
                    levels: vec![vec![0; 64], vec![1; 16], vec![2; 16]],
                },
            }]
        );
        assert_eq!(scene.meshes[0].texture, Some(0));
        assert!(!scene.textures[0].has_all_mip_levels());
    }

    #[test]
    fn a_ktx2_file_is_also_read_where_a_png_would_be() {
        let (json, bin) = textured_triangle(&ktx2_picture());

        let scene = read(&glb(&json, &bin)).unwrap();
        assert!(matches!(
            scene.textures[0].data,
            TextureData::Compressed { .. }
        ));
    }

    /// The triangle whose texture names two pictures: `in_extension` through
    /// `KHR_texture_basisu`, and a red PNG of one pixel for readers that lack the extension.
    fn triangle_with_two_pictures(in_extension: &[u8]) -> (serde_json::Value, Vec<u8>) {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [255, 0, 0]);
        let (mut json, mut bin) = textured_triangle(&png);
        let offset = bin.len();
        bin.extend(in_extension);
        json["buffers"][0]["byteLength"] = json!(bin.len());
        json["bufferViews"].as_array_mut().unwrap().push(json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": in_extension.len(),
        }));
        json["images"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": "blocks", "bufferView": 3, "mimeType": "image/ktx2" }));
        json["extensionsUsed"] = json!(["KHR_texture_basisu"]);
        json["textures"] = json!([{
            "source": 0,
            "extensions": { "KHR_texture_basisu": { "source": 1 } },
        }]);
        (json, bin)
    }

    #[test]
    fn of_two_pictures_of_a_texture_the_ktx2_file_is_taken_if_niri_can_use_it() {
        let (json, bin) = triangle_with_two_pictures(&ktx2_picture());
        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(scene.textures.len(), 1);
        assert!(matches!(
            scene.textures[0].data,
            TextureData::Compressed { .. }
        ));

        // A file of Basis Universal data, which is what the extension is for: it has no Vulkan
        // format.
        let mut basis = ktx2_picture();
        basis[12..16].copy_from_slice(&[0; 4]);
        let (json, bin) = triangle_with_two_pictures(&basis);
        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(scene.textures.len(), 1);
        assert_eq!(
            scene.textures[0].data,
            TextureData::Rgba8(vec![255, 0, 0, 255])
        );
    }

    #[test]
    fn a_texture_that_falls_back_to_its_png_is_recorded_with_the_reason() {
        let (json, bin) = triangle_with_two_pictures(&ktx2_picture());
        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(scene.fallbacks, []);

        let basis = ktx2::as_basis_universal(ktx2_picture());
        let (json, bin) = triangle_with_two_pictures(&basis);
        let scene = read(&glb(&json, &bin)).unwrap();
        assert_eq!(
            scene.fallbacks,
            [Fallback {
                texture: 0,
                reason: "image 1 (\"blocks\") holds Basis Universal data (UASTC), which niri \
                         does not transcode: transcode it to BC7, for example with `ktx \
                         transcode --target bc7`"
                    .to_owned(),
            }]
        );
    }

    #[test]
    fn a_ktx2_file_that_niri_cannot_use_and_that_is_the_only_picture_is_refused_by_name() {
        let mut basis = ktx2_picture();
        basis[12..16].copy_from_slice(&[0; 4]);
        let (json, bin) = triangle_with_a_picture_in_the_extension(&basis);

        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected the file to be refused");
        };
        assert!(
            reason.starts_with("image 0 (\"bricks\") holds Basis Universal data (UASTC)"),
            "{reason}"
        );
    }

    #[test]
    fn a_texture_whose_only_picture_is_in_another_extension_is_refused_by_number() {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [0, 0, 0]);
        let (mut json, bin) = textured_triangle(&png);
        json["extensionsUsed"] = json!(["EXT_texture_webp"]);
        json["textures"] = json!([{ "extensions": { "EXT_texture_webp": { "source": 0 } } }]);

        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected the file to be refused");
        };
        assert_eq!(
            reason,
            "texture 0 names no picture that niri reads: its only extensions are \
             EXT_texture_webp, and niri reads KHR_texture_basisu"
        );
    }

    #[test]
    fn a_texture_that_names_no_picture_at_all_is_refused_as_such() {
        let png = encode(image::ImageFormat::Png, (1, 1), |_, _| [0, 0, 0]);
        let (mut json, bin) = textured_triangle(&png);
        json["textures"] = json!([{}]);

        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected the file to be refused");
        };
        assert_eq!(reason, "texture 0 names no picture");
    }

    #[test]
    fn a_texture_that_names_a_missing_image_in_the_extension_is_refused() {
        let (mut json, bin) = triangle_with_a_picture_in_the_extension(&ktx2_picture());
        json["textures"] = json!([{ "extensions": { "KHR_texture_basisu": { "source": 7 } } }]);

        let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
            panic!("expected the file to be refused");
        };
        assert!(reason.contains("texture 0 names no image"), "{reason}");
    }

    #[test]
    fn a_file_that_requires_another_extension_for_pictures_is_refused() {
        for extension in ["EXT_texture_webp", "MSFT_texture_dds"] {
            let (mut json, bin) = triangle_and_camera();
            json["extensionsUsed"] = json!([extension]);
            json["extensionsRequired"] = json!([extension]);

            let Err(ReadError::Invalid(reason)) = read(&glb(&json, &bin)) else {
                panic!("expected the file to be refused");
            };
            assert!(reason.contains("extensionsRequired"), "{reason}");
            assert!(reason.contains(extension), "{reason}");
        }

        let (mut json, bin) = triangle_and_camera();
        json["extensionsUsed"] = json!(["KHR_texture_basisu"]);
        json["extensionsRequired"] = json!(["KHR_texture_basisu"]);
        assert!(read(&glb(&json, &bin)).is_ok());
    }
}
