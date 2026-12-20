//! The Scene renderer: uploads what the reader produced and draws it into an offscreen target.
//!
//! A [`LoadedScene`] is shared by all outputs. Each output has a [`SceneTarget`], which draws the
//! Scene from a [`Camera`] into a texture of its own and gives that texture as a render element.

use std::cell::{Cell, RefCell};
use std::ffi::CStr;
use std::iter::zip;
use std::mem::{offset_of, size_of};
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{bail, ensure, Context as _};
use glam::camera::rh::proj::opengl::perspective;
use glam::camera::rh::view::look_to_mat4;
use glam::{Mat4, Vec3};
use image::imageops::{self, FilterType};
use image::{ImageBuffer, Rgba, RgbaImage};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::{Id, Kind};
use smithay::backend::renderer::gles::ffi::types::{GLenum, GLint, GLuint};
use smithay::backend::renderer::gles::{ffi, link_program, Capability, GlesRenderer, GlesTexture};
use smithay::backend::renderer::utils::CommitCounter;
use smithay::backend::renderer::{ContextId, Offscreen as _, Renderer as _};
use smithay::gpu_span_location;
use smithay::utils::{Buffer, Physical, Rectangle, Scale, Size, Transform};

use super::ktx2::{self, BlockFormat};
pub use super::path::Camera;
use super::reader::{self, Vertex, Viewpoint};
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};

/// The samples per pixel of an antialiased target.
const SAMPLES: i32 = 4;

/// The distances of the near and far clipping planes from the camera, in the units of the Scene.
const Z_NEAR: f32 = 0.1;
const Z_FAR: f32 = 1000.;

impl Camera {
    /// The matrix that takes a point of the Scene to clip coordinates, for a target whose width
    /// is `aspect` times its height.
    ///
    /// The vertical field of view is the camera's, and the horizontal one follows from `aspect`.
    /// The Scene's Y axis points up. Row 0 of the target is the top of the picture, as smithay
    /// expects of a texture, so Y is flipped against the usual GL projection.
    fn clip_from_world(&self, aspect: f32) -> Mat4 {
        // Any up vector serves when the camera looks straight up or down.
        let up = if self.direction.cross(Vec3::Y).length_squared() < 1e-8 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let view = look_to_mat4(self.position, self.direction, up);
        let projection = perspective(self.fov_y, aspect, Z_NEAR, Z_FAR);
        Mat4::from_scale(Vec3::new(1., -1., 1.)) * projection * view
    }
}

/// A Scene that was read from its file, together with its GL objects once it has been drawn.
///
/// The GL objects are made on the first draw, and made again when the GL context changes, so a
/// Scene can be loaded before any renderer exists.
#[derive(Debug)]
pub struct LoadedScene {
    /// Differs between any two Scenes that were loaded, also after one of them is dropped.
    id: u64,
    scene: reader::Scene,
    uploaded: RefCell<Option<Uploaded>>,
}

/// The result of an upload, for the GL context in which it was tried.
#[derive(Debug)]
struct Uploaded {
    context_id: ContextId<GlesTexture>,
    /// `None` when the upload failed. It is not tried again in the same context.
    geometry: Option<Geometry>,
}

/// The triangles of all meshes of a Scene in one vertex buffer and one index buffer, and the
/// programs that draw them.
#[derive(Debug)]
struct Geometry {
    /// Draws a Scene without fog. It is compiled without the fog, and not with a fog of density
    /// 0: so a Scene without fog costs nothing for the fog, and its picture does not depend on
    /// what the GPU makes of `exp(0.0)`.
    plain: Program,
    /// Draws a Scene in fog.
    fogged: (Program, FogUniforms),
    vertices: GLuint,
    indices: GLuint,
    /// The draw calls, which together draw every index once.
    batches: Vec<Batch>,
    /// Whether the textures hold sRGB values that the shader must convert, which is so on GLES 2.
    /// On GLES 3 the GL converts them, before it filters.
    textures_are_srgb: bool,
    _objects: Objects,
}

/// A linked program of the Scene shader, with the places of its inputs.
#[derive(Debug)]
struct Program {
    name: GLuint,
    attrib_position: GLuint,
    attrib_color: GLuint,
    attrib_tex_coord: GLuint,
    uniform_clip_from_world: GLint,
    uniform_brightness: GLint,
    uniform_tex: GLint,
    uniform_tex_is_srgb: GLint,
}

/// The places of the inputs that only the program with fog has.
#[derive(Debug)]
struct FogUniforms {
    camera_position: GLint,
    density: GLint,
    color: GLint,
}

/// Returns the source of a Scene shader with the fog compiled in or left out.
fn shader_source(source: &str, with_fog: bool) -> String {
    let defines = if with_fog { "#define FOG" } else { "" };
    source.replacen("//_DEFINES_", defines, 1)
}

impl Program {
    /// Compiles and links the Scene shader, with the fog or without it.
    unsafe fn link(gl: &ffi::Gles2, objects: &mut Objects, with_fog: bool) -> anyhow::Result<Self> {
        let name = link_program(
            gl,
            &shader_source(include_str!("shaders/scene.vert"), with_fog),
            &shader_source(include_str!("shaders/scene.frag"), with_fog),
        )
        .context("error compiling the Scene shader")?;
        objects.add(Object::Program(name));

        let attrib_position = gl.GetAttribLocation(name, c"position".as_ptr());
        let attrib_color = gl.GetAttribLocation(name, c"color".as_ptr());
        let attrib_tex_coord = gl.GetAttribLocation(name, c"tex_coord".as_ptr());
        ensure!(
            attrib_position >= 0 && attrib_color >= 0 && attrib_tex_coord >= 0,
            "the Scene shader lacks an attribute"
        );

        Ok(Self {
            name,
            attrib_position: attrib_position as GLuint,
            attrib_color: attrib_color as GLuint,
            attrib_tex_coord: attrib_tex_coord as GLuint,
            uniform_clip_from_world: gl.GetUniformLocation(name, c"clip_from_world".as_ptr()),
            uniform_brightness: gl.GetUniformLocation(name, c"brightness".as_ptr()),
            uniform_tex: gl.GetUniformLocation(name, c"tex".as_ptr()),
            uniform_tex_is_srgb: gl.GetUniformLocation(name, c"tex_is_srgb".as_ptr()),
        })
    }
}

impl FogUniforms {
    unsafe fn of(gl: &ffi::Gles2, program: &Program) -> Self {
        Self {
            camera_position: gl.GetUniformLocation(program.name, c"camera_position".as_ptr()),
            density: gl.GetUniformLocation(program.name, c"fog_density".as_ptr()),
            color: gl.GetUniformLocation(program.name, c"fog_color".as_ptr()),
        }
    }
}

/// A run of the index buffer whose triangles have the same texture.
#[derive(Debug)]
struct Batch {
    /// The base color texture, or the white pixel for meshes that have none.
    texture: GLuint,
    first_index: usize,
    index_count: i32,
}

/// How an output shows the Scene in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub camera: Camera,
    pub look: Look,
    /// The opacity of the Scene, from 0 to 1.
    pub alpha: f32,
}

/// What the config does to the colors of the Scene, on every output alike.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    /// How much the Scene is darkened, from 0 to 1. The colors are multiplied by `1. - dimming`
    /// as the screen holds them, in sRGB, so the result is that of a black surface of opacity
    /// `dimming` over the Scene.
    pub dimming: f32,
    pub fog: Option<Fog>,
}

impl Look {
    pub fn from_config(config: &niri_config::Scene) -> Self {
        Self {
            dimming: config.dimming.0 as f32,
            fog: Fog::from_config(&config.fog),
        }
    }
}

/// Fog between the camera and the Scene.
///
/// A surface at the distance `d` from the camera keeps `exp(-density * d)` of its own color and
/// takes the rest from the fog's color. The distance is the length of the straight line from the
/// camera to the surface, in the units of the Scene file, so the fog on a surface does not change
/// when the camera turns. The two colors are mixed as linear colors, as the light of the two
/// would mix. Where the view meets no surface, the picture has the fog's color.
///
/// The dimming darkens the fogged picture, fog color included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fog {
    /// The color in sRGB, each component from 0 to 1.
    pub color: [f32; 3],
    /// Greater than 0.
    pub density: f32,
}

impl Fog {
    /// The fog that the config asks for, which is none when its density is 0.
    pub fn from_config(config: &niri_config::Fog) -> Option<Self> {
        let density = config.density.0 as f32;
        if density <= 0. {
            return None;
        }

        let [r, g, b, _] = config.color.to_array_unpremul();
        Some(Self {
            color: [r, g, b],
            density,
        })
    }
}

impl From<Camera> for View {
    /// The view of the camera on the Scene as it is: not darkened, without fog, and opaque.
    fn from(camera: Camera) -> Self {
        Self {
            camera,
            look: Look::default(),
            alpha: 1.,
        }
    }
}

/// Converts a color component from sRGB to linear.
fn linear_from_srgb(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// An offscreen target of one output: the Scene as last drawn, in color and in depth.
///
/// The target is drawn again only when the camera, the size, the dimming, the fog, or the Scene
/// differs from the last draw. Otherwise the element that it gives is unchanged for damage
/// tracking.
#[derive(Debug)]
pub struct SceneTarget {
    id: Id,
    /// Counts the draws. It lives here and not with the GL objects, so that a target that is
    /// made again cannot repeat a commit that the damage tracker has seen.
    commit: Cell<CommitCounter>,
    draws: Cell<u64>,
    buffers: RefCell<Option<Buffers>>,
}

/// The GL objects of a target, for one GL context and one size.
#[derive(Debug)]
struct Buffers {
    context_id: ContextId<GlesTexture>,
    size: Size<i32, Buffer>,
    /// `None` when the buffers could not be made. They are not tried again for the same context
    /// and size.
    made: Option<Made>,
}

#[derive(Debug)]
struct Made {
    /// The color of the last draw, resolved to one sample per pixel.
    texture: GlesTexture,
    /// The framebuffer of `texture` and `depth`.
    framebuffer: GLuint,
    /// The depth of the last draw at one sample per pixel: a texture on GLES 3, which stage two
    /// can sample, and a renderbuffer on GLES 2.
    depth: GLuint,
    /// The multisampled framebuffer that the Scene is drawn into, where the context has one.
    multisampled: Option<GLuint>,
    /// The Scene, the camera, and the look of the last draw.
    drawn: Option<(u64, Camera, Look)>,
    _objects: Objects,
}

/// GL objects that are deleted, when this value is dropped, at the next call of [`free_dropped`]
/// with a renderer of their GL context.
///
/// A drop has no GL context to delete in. If the context is gone by then, the names are only
/// forgotten, which is right: they died with it.
#[derive(Debug)]
struct Objects {
    dropped: Dropped,
    objects: Vec<Object>,
}

#[derive(Debug, Clone, Copy)]
enum Object {
    Program(GLuint),
    Buffer(GLuint),
    Framebuffer(GLuint),
    Renderbuffer(GLuint),
    Texture(GLuint),
}

/// The dropped and not yet deleted GL objects of one GL context. It is kept in the user data of
/// the context.
#[derive(Debug, Clone, Default)]
struct Dropped(Rc<RefCell<Vec<Object>>>);

impl Objects {
    fn new(renderer: &GlesRenderer) -> Self {
        let data = renderer.egl_context().user_data();
        data.insert_if_missing(Dropped::default);
        Self {
            dropped: data.get::<Dropped>().unwrap().clone(),
            objects: Vec::new(),
        }
    }

    fn add(&mut self, object: Object) {
        self.objects.push(object);
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        self.dropped.0.borrow_mut().append(&mut self.objects);
    }
}

/// Deletes the GL objects of Scenes and targets that were dropped since the last call.
///
/// Costs one lookup when there are none.
pub fn free_dropped(renderer: &mut GlesRenderer) {
    let Some(dropped) = renderer.egl_context().user_data().get::<Dropped>() else {
        return;
    };
    let objects = dropped.0.take();
    if objects.is_empty() {
        return;
    }

    let res = renderer.with_context(|gl| unsafe {
        for object in objects {
            match object {
                Object::Program(name) => gl.DeleteProgram(name),
                Object::Buffer(name) => gl.DeleteBuffers(1, &name),
                Object::Framebuffer(name) => gl.DeleteFramebuffers(1, &name),
                Object::Renderbuffer(name) => gl.DeleteRenderbuffers(1, &name),
                Object::Texture(name) => gl.DeleteTextures(1, &name),
            }
        }
    });
    if let Err(err) = res {
        warn!("error deleting the GL objects of a Scene: {err:?}");
    }
}

fn is_gles3(renderer: &GlesRenderer) -> bool {
    renderer.capabilities().contains(&Capability::Blit)
}

impl LoadedScene {
    pub fn new(scene: reader::Scene) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);

        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            scene,
            uploaded: RefCell::new(None),
        }
    }

    /// The Viewpoints, in the order in which the file holds them.
    pub fn viewpoints(&self) -> &[Viewpoint] {
        &self.scene.viewpoints
    }

    /// Whether the Scene could not be uploaded to the GL context in which it was last drawn. It is
    /// not shown in that context.
    pub fn failed_to_upload(&self) -> bool {
        let uploaded = self.uploaded.borrow();
        uploaded.as_ref().is_some_and(|up| up.geometry.is_none())
    }

    /// Makes sure that the Scene's GL objects exist in the context of `renderer`, and returns
    /// whether they do.
    fn upload(&self, renderer: &mut GlesRenderer) -> bool {
        let mut uploaded = self.uploaded.borrow_mut();

        let context_id = renderer.context_id();
        if let Some(uploaded) = &*uploaded {
            if uploaded.context_id == context_id {
                return uploaded.geometry.is_some();
            }
        }

        let geometry = match Geometry::upload(renderer, &self.scene) {
            Ok(geometry) => Some(geometry),
            Err(err) => {
                warn!("error uploading the Scene: {err:?}");
                None
            }
        };
        let ok = geometry.is_some();
        *uploaded = Some(Uploaded {
            context_id,
            geometry,
        });
        ok
    }
}

impl Geometry {
    fn upload(renderer: &mut GlesRenderer, scene: &reader::Scene) -> anyhow::Result<Self> {
        let _span = tracy_client::span!("scene::render::Geometry::upload");

        // One buffer for all meshes, with the meshes of each texture together, so that the Scene
        // is one draw call per texture. The order of the meshes does not change the picture,
        // since the depth test decides what is seen.
        let mut meshes: Vec<&reader::Mesh> = scene.meshes.iter().collect();
        meshes.sort_by_key(|mesh| mesh.texture);

        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        // The texture of each run of meshes, and the number of indices before the run.
        let mut runs: Vec<(Option<usize>, usize)> = Vec::new();
        for mesh in meshes {
            if let Some(texture) = mesh.texture {
                ensure!(
                    texture < scene.textures.len(),
                    "a mesh names a texture that the Scene lacks"
                );
            }
            if runs
                .last()
                .is_none_or(|(texture, _)| *texture != mesh.texture)
            {
                runs.push((mesh.texture, indices.len()));
            }

            let first = u32::try_from(vertices.len()).context("too many vertices")?;
            ensure!(
                u32::try_from(mesh.vertices.len())
                    .ok()
                    .and_then(|count| first.checked_add(count))
                    .is_some(),
                "too many vertices"
            );
            vertices.extend_from_slice(&mesh.vertices);
            indices.extend(mesh.indices.iter().map(|index| first + index));
        }
        i32::try_from(indices.len()).context("too many indices")?;

        let gles3 = is_gles3(renderer);
        let mut objects = Objects::new(renderer);

        renderer
            .with_context(|gl| unsafe {
                let extensions = gl.GetString(ffi::EXTENSIONS);
                ensure!(!extensions.is_null(), "error getting the GL extensions");
                let extensions = CStr::from_ptr(extensions.cast()).to_string_lossy();
                let extension = |name: &str| extensions.split(' ').any(|ext| ext == name);

                // GLES 2 has indices of 32 bits only with an extension.
                ensure!(
                    gles3 || extension("GL_OES_element_index_uint"),
                    "the GL context has no 32-bit indices"
                );

                while gl.GetError() != ffi::NO_ERROR {}

                let plain = Program::link(gl, &mut objects, false)?;
                let fogged = Program::link(gl, &mut objects, true)?;
                let fog_uniforms = FogUniforms::of(gl, &fogged);
                let fogged = (fogged, fog_uniforms);

                let mut buffers = [0; 2];
                gl.GenBuffers(2, buffers.as_mut_ptr());
                objects.add(Object::Buffer(buffers[0]));
                objects.add(Object::Buffer(buffers[1]));

                let vertex_bytes: &[u8] = bytemuck::cast_slice(&vertices);
                gl.BindBuffer(ffi::ARRAY_BUFFER, buffers[0]);
                gl.BufferData(
                    ffi::ARRAY_BUFFER,
                    vertex_bytes.len() as isize,
                    vertex_bytes.as_ptr().cast(),
                    ffi::STATIC_DRAW,
                );
                gl.BindBuffer(ffi::ARRAY_BUFFER, 0);

                let index_bytes: &[u8] = bytemuck::cast_slice(&indices);
                gl.BindBuffer(ffi::ELEMENT_ARRAY_BUFFER, buffers[1]);
                gl.BufferData(
                    ffi::ELEMENT_ARRAY_BUFFER,
                    index_bytes.len() as isize,
                    index_bytes.as_ptr().cast(),
                    ffi::STATIC_DRAW,
                );
                gl.BindBuffer(ffi::ELEMENT_ARRAY_BUFFER, 0);

                let limits = TextureLimits::of(gl, gles3, extension);
                let mut upload = |texture: &reader::Texture| {
                    let name = upload_texture(gl, texture, limits, gles3)?;
                    objects.add(Object::Texture(name));
                    anyhow::Ok(name)
                };
                let white = reader::Texture {
                    width: 1,
                    height: 1,
                    wrap: [reader::Wrap::Repeat; 2],
                    data: reader::TextureData::Rgba8(vec![255; 4]),
                };
                let white = upload(&white)?;
                let textures = scene.textures.iter().map(&mut upload);
                let textures: Vec<GLuint> = textures.collect::<Result<_, _>>()?;
                gl.BindTexture(ffi::TEXTURE_2D, 0);

                let ends = runs.iter().skip(1).map(|(_, first)| *first);
                let batches = zip(&runs, ends.chain([indices.len()]))
                    .map(|((texture, first_index), end)| Batch {
                        texture: texture.map_or(white, |texture| textures[texture]),
                        first_index: *first_index,
                        index_count: (end - first_index) as i32,
                    })
                    .collect();

                let error = gl.GetError();
                ensure!(error == ffi::NO_ERROR, "GL error {error:#x}");

                Ok(Self {
                    plain,
                    fogged,
                    vertices: buffers[0],
                    indices: buffers[1],
                    batches,
                    textures_are_srgb: !gles3,
                    _objects: objects,
                })
            })
            .context("error making GL context current")?
    }
}

/// What the GL context can do with a texture.
#[derive(Debug, Clone, Copy)]
struct TextureLimits {
    /// The greatest width and height of a texture.
    max_size: u32,
    /// Whether a texture whose width or height is not a power of two can have mipmaps and can
    /// repeat. GLES 2 needs an extension for that.
    any_size_is_complete: bool,
    /// Whether the context samples BC7 blocks, which no version of GLES does without an
    /// extension.
    bc7: bool,
}

impl TextureLimits {
    unsafe fn of(gl: &ffi::Gles2, gles3: bool, extension: impl Fn(&str) -> bool) -> Self {
        let mut max_size = 0;
        gl.GetIntegerv(ffi::MAX_TEXTURE_SIZE, &mut max_size);
        // The extension is written for GLES 3.
        let bc7 = gles3 && extension(BPTC_EXTENSION);
        #[cfg(test)]
        let bc7 = bc7 && !testing::pretends_to_lack_bc7();

        Self {
            // Every GLES context can hold a texture of 64 pixels.
            max_size: max_size.max(64) as u32,
            any_size_is_complete: gles3 || extension("GL_OES_texture_npot"),
            bc7,
        }
    }

    /// Returns the GL format in which the context holds blocks of `format` with sRGB colors, or
    /// an error that says why it cannot hold them.
    fn block_format(&self, format: BlockFormat) -> anyhow::Result<GLenum> {
        match format {
            BlockFormat::Bc7 => {
                ensure!(
                    self.bc7,
                    "a texture of the Scene is compressed as BC7, which this GPU cannot draw: \
                     its GL context lacks {BPTC_EXTENSION}"
                );
                Ok(COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT)
            }
        }
    }
}

/// The GL extension for BC7 textures, and the sRGB format of it. The GL bindings do not have
/// the formats of extensions.
const BPTC_EXTENSION: &str = "GL_EXT_texture_compression_bptc";
const COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT: GLenum = 0x8E8D;

/// What lets a test see, on a GPU that draws BC7, what niri does on one that does not.
#[cfg(test)]
pub mod testing {
    use std::cell::Cell;
    use std::ffi::CStr;

    use smithay::backend::renderer::gles::{ffi, GlesRenderer};

    thread_local! {
        static LACKS_BC7: Cell<bool> = const { Cell::new(false) };
    }

    /// Makes every Scene that this thread uploads from now on find a GL context without BC7,
    /// or ends that.
    pub fn pretend_to_lack_bc7(lacks: bool) {
        LACKS_BC7.set(lacks);
    }

    pub(super) fn pretends_to_lack_bc7() -> bool {
        LACKS_BC7.get()
    }

    /// Whether the GL context of `renderer` draws BC7 textures.
    pub fn draws_bc7(renderer: &mut GlesRenderer) -> bool {
        let gles3 = super::is_gles3(renderer);
        renderer
            .with_context(|gl| unsafe {
                let extensions = CStr::from_ptr(gl.GetString(ffi::EXTENSIONS).cast());
                let extensions = extensions.to_string_lossy();
                let extension = |name: &str| extensions.split(' ').any(|ext| ext == name);
                super::TextureLimits::of(gl, gles3, extension).bc7
            })
            .unwrap()
    }
}

/// Makes a GL texture with mipmaps from a texture of a Scene, and leaves it bound.
///
/// A texture that is larger than the GL context allows is made smaller first. A compressed
/// texture that the context cannot hold is an error, and so is one that is too large at every
/// mip level that it has.
unsafe fn upload_texture(
    gl: &ffi::Gles2,
    texture: &reader::Texture,
    limits: TextureLimits,
    gles3: bool,
) -> anyhow::Result<GLuint> {
    let (width, height) = (texture.width, texture.height);
    let filled = match &texture.data {
        reader::TextureData::Rgba8(pixels) => {
            upload_pixels(gl, width, height, pixels, limits, gles3)
        }
        reader::TextureData::Compressed { format, levels } => {
            upload_blocks(gl, width, height, *format, levels, limits)?
        }
    };

    let min_filter = if filled.has_mipmaps {
        ffi::LINEAR_MIPMAP_LINEAR
    } else {
        ffi::LINEAR
    };
    gl.TexParameteri(
        ffi::TEXTURE_2D,
        ffi::TEXTURE_MIN_FILTER,
        min_filter as GLint,
    );
    gl.TexParameteri(
        ffi::TEXTURE_2D,
        ffi::TEXTURE_MAG_FILTER,
        ffi::LINEAR as GLint,
    );

    for (axis, wrap) in zip([ffi::TEXTURE_WRAP_S, ffi::TEXTURE_WRAP_T], texture.wrap) {
        let wrap = match wrap {
            _ if !filled.can_repeat => ffi::CLAMP_TO_EDGE,
            reader::Wrap::Repeat => ffi::REPEAT,
            reader::Wrap::MirroredRepeat => ffi::MIRRORED_REPEAT,
            reader::Wrap::ClampToEdge => ffi::CLAMP_TO_EDGE,
        };
        gl.TexParameteri(ffi::TEXTURE_2D, axis, wrap as GLint);
    }

    Ok(filled.name)
}

/// A GL texture that holds its picture and has no filters and no wrap modes yet. It is bound.
struct FilledTexture {
    name: GLuint,
    has_mipmaps: bool,
    /// Whether the GL context can repeat the texture.
    can_repeat: bool,
}

/// Makes a GL texture and binds it.
unsafe fn bind_new_texture(gl: &ffi::Gles2) -> GLuint {
    let mut name = 0;
    gl.GenTextures(1, &mut name);
    gl.ActiveTexture(ffi::TEXTURE0);
    gl.BindTexture(ffi::TEXTURE_2D, name);
    name
}

/// Makes a GL texture of uncompressed pixels, made smaller first if they are more than the GL
/// context allows, with its mipmaps if the context can make them.
unsafe fn upload_pixels(
    gl: &ffi::Gles2,
    mut width: u32,
    mut height: u32,
    pixels: &[u8],
    limits: TextureLimits,
    gles3: bool,
) -> FilledTexture {
    let shrunk = shrink_to_fit(width, height, pixels, limits.max_size);
    let pixels = match &shrunk {
        Some(shrunk) => {
            warn!(
                "a texture of the Scene is {width} × {height}, and the GPU allows {}: \
                 it is drawn at {} × {}",
                limits.max_size,
                shrunk.width(),
                shrunk.height(),
            );
            (width, height) = shrunk.dimensions();
            shrunk.as_raw()
        }
        None => pixels,
    };

    let name = bind_new_texture(gl);

    // With an sRGB format the GL converts to linear before it filters and before it makes the
    // mipmaps, which is where the averaging belongs. GLES 2 has no such format.
    let internal_format = if gles3 { ffi::SRGB8_ALPHA8 } else { ffi::RGBA };
    gl.PixelStorei(ffi::UNPACK_ALIGNMENT, 4);
    gl.TexImage2D(
        ffi::TEXTURE_2D,
        0,
        internal_format as GLint,
        width as i32,
        height as i32,
        0,
        ffi::RGBA,
        ffi::UNSIGNED_BYTE,
        pixels.as_ptr().cast(),
    );

    // Without this the GL context can neither make the mipmaps nor repeat the texture.
    let complete =
        limits.any_size_is_complete || (width.is_power_of_two() && height.is_power_of_two());
    if complete {
        gl.GenerateMipmap(ffi::TEXTURE_2D);
    }
    FilledTexture {
        name,
        has_mipmaps: complete,
        can_repeat: complete,
    }
}

/// Makes a GL texture of the blocks of a compressed texture, from those of its mip levels that
/// the GL context allows.
///
/// Fails, before it makes a GL object, if the context cannot hold the format or if no level
/// fits.
unsafe fn upload_blocks(
    gl: &ffi::Gles2,
    width: u32,
    height: u32,
    format: BlockFormat,
    levels: &[Vec<u8>],
    limits: TextureLimits,
) -> anyhow::Result<FilledTexture> {
    let format = limits.block_format(format)?;
    let (first, levels) = levels_that_fit(width, height, levels, limits.max_size)?;
    if first > 0 {
        let (fitting_width, fitting_height) = ktx2::level_size(width, height, first);
        warn!(
            "a texture of the Scene is {width} × {height}, and the GPU allows {}: \
             it is drawn from its mip level of {fitting_width} × {fitting_height}",
            limits.max_size,
        );
    }

    let name = bind_new_texture(gl);
    for (level, data) in zip(0.., levels) {
        let (width, height) = ktx2::level_size(width, height, first + level);
        gl.CompressedTexImage2D(
            ffi::TEXTURE_2D,
            level as GLint,
            format,
            width as i32,
            height as i32,
            0,
            data.len() as i32,
            data.as_ptr().cast(),
        );
    }
    // The GL cannot make the levels that the file lacks, and without this the texture would be
    // incomplete, and so black, for the lack of them.
    gl.TexParameteri(
        ffi::TEXTURE_2D,
        ffi::TEXTURE_MAX_LEVEL,
        levels.len() as GLint - 1,
    );

    Ok(FilledTexture {
        name,
        has_mipmaps: levels.len() > 1,
        can_repeat: true,
    })
}

/// Returns the mip levels of a compressed texture that fit in `max_size` in both directions,
/// with the number of the first of them, or an error if no level fits.
///
/// Blocks cannot be made smaller as pixels can, so a texture that is too large is drawn from the
/// largest of its levels that is not.
fn levels_that_fit(
    width: u32,
    height: u32,
    levels: &[Vec<u8>],
    max_size: u32,
) -> anyhow::Result<(u32, &[Vec<u8>])> {
    let fits = |level: &u32| {
        let (width, height) = ktx2::level_size(width, height, *level);
        width.max(height) <= max_size
    };
    let Some(first) = (0..levels.len() as u32).find(fits) else {
        let last = (levels.len() as u32).saturating_sub(1);
        let (smallest_width, smallest_height) = ktx2::level_size(width, height, last);
        bail!(
            "a compressed texture of the Scene is {width} × {height}, and its smallest mip \
             level is {smallest_width} × {smallest_height}: the GPU allows at most {max_size} \
             pixels each way"
        );
    };
    Ok((first, &levels[first as usize..]))
}

/// Returns the picture of the given size and pixels, four bytes each, at a size that fits in
/// `max_size` in both directions and keeps its proportions, or `None` if it fits as it is.
fn shrink_to_fit(width: u32, height: u32, pixels: &[u8], max_size: u32) -> Option<RgbaImage> {
    let longer = width.max(height);
    if longer <= max_size {
        return None;
    }

    let image = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, pixels)?;
    let fit = |length: u32| ((u64::from(length) * u64::from(max_size)) / u64::from(longer)) as u32;
    Some(imageops::resize(
        &image,
        fit(width).max(1),
        fit(height).max(1),
        FilterType::Triangle,
    ))
}

impl Default for SceneTarget {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneTarget {
    pub fn new() -> Self {
        Self {
            id: Id::new(),
            commit: Cell::new(CommitCounter::default()),
            draws: Cell::new(0),
            buffers: RefCell::new(None),
        }
    }

    /// How many times the target has drawn a Scene.
    #[cfg(test)]
    pub fn draw_count(&self) -> u64 {
        self.draws.get()
    }

    /// The samples per pixel that the Scene is drawn with: 1 without antialiasing.
    #[cfg(test)]
    pub fn samples(&self) -> i32 {
        let buffers = self.buffers.borrow();
        let made = buffers.as_ref().and_then(|buffers| buffers.made.as_ref());
        match made.and_then(|made| made.multisampled) {
            Some(_) => SAMPLES,
            None => 1,
        }
    }

    /// The GL name of the depth of the last draw, at one sample per pixel: a texture on GLES 3,
    /// and a renderbuffer on GLES 2. `None` before the first draw.
    ///
    /// Only tests read it so far. It is what a later stage, which hides windows behind the
    /// Scene's geometry, will read.
    pub fn depth(&self) -> Option<GLuint> {
        let buffers = self.buffers.borrow();
        let made = buffers.as_ref()?.made.as_ref()?;
        made.drawn.map(|_| made.depth)
    }

    /// Returns the Scene as `view` shows it, as an element that covers `size` at the origin.
    ///
    /// `size` is the size of the output in physical pixels, and `scale` is the output's scale.
    /// The Scene is drawn only if the camera, the dimming, the fog, the size, or the Scene differs
    /// from the last call. The opacity is the element's, and needs no draw.
    ///
    /// Returns `None` when the Scene cannot be drawn in the GL context of `renderer`.
    pub fn render(
        &self,
        renderer: &mut GlesRenderer,
        scene: &LoadedScene,
        view: View,
        size: Size<i32, Physical>,
        scale: Scale<f64>,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        let View {
            camera,
            look,
            alpha,
        } = view;
        let _span = tracy_client::span!("SceneTarget::render");

        if size.w <= 0 || size.h <= 0 {
            return None;
        }
        let size = size.to_logical(1).to_buffer(1, Transform::Normal);

        free_dropped(renderer);

        if !scene.upload(renderer) {
            return None;
        }
        let uploaded = scene.uploaded.borrow();
        let geometry = uploaded.as_ref()?.geometry.as_ref()?;

        let mut buffers = self.buffers.borrow_mut();

        let key = (scene.id, camera, look);
        let context_id = renderer.context_id();
        let reusable = buffers.as_mut().is_some_and(|buffers| {
            buffers.context_id == context_id
                && buffers.size == size
                // An element of an earlier frame that is still alive, for example in a screencast,
                // keeps its picture: a new draw then goes to a new texture.
                && buffers.made.as_mut().is_none_or(|made| {
                    made.drawn == Some(key) || made.texture.is_unique_reference()
                })
        });
        if !reusable {
            // Drop the old buffers first, so that they are deleted below.
            *buffers = None;
            free_dropped(renderer);

            let made = match Made::new(renderer, size) {
                Ok(made) => Some(made),
                Err(err) => {
                    warn!("error creating the target of the Scene: {err:?}");
                    None
                }
            };
            *buffers = Some(Buffers {
                context_id,
                size,
                made,
            });
        }
        let buffers = buffers.as_mut()?;
        let made = buffers.made.as_mut()?;

        if made.drawn != Some(key) {
            if let Err(err) = made.draw(renderer, geometry, camera, look, size) {
                warn!("error drawing the Scene: {err:?}");
                // Do not try again with these buffers.
                buffers.made = None;
                return None;
            }
            made.drawn = Some(key);

            let mut commit = self.commit.get();
            commit.increment();
            self.commit.set(commit);
            self.draws.set(self.draws.get() + 1);
        }

        let buffer = TextureBuffer::from_texture(
            renderer,
            made.texture.clone(),
            scale,
            Transform::Normal,
            vec![Rectangle::from_size(size)],
        )
        .with_id(self.id.clone())
        .with_commit(self.commit.get());

        Some(PrimaryGpuTextureRenderElement(
            TextureRenderElement::from_texture_buffer(
                buffer,
                (0., 0.),
                alpha,
                None,
                None,
                Kind::Unspecified,
            ),
        ))
    }
}

/// The GL state that making and drawing a target change and that smithay, or the toolkit that
/// owns the context in the visual tests, relies on.
struct SavedState {
    draw_framebuffer: GLint,
    read_framebuffer: GLint,
    viewport: [GLint; 4],
    clear_color: [f32; 4],
    scissor_test: bool,
    blend: bool,
}

impl SavedState {
    unsafe fn save(gl: &ffi::Gles2, gles3: bool) -> Self {
        let mut draw_framebuffer = 0;
        let mut read_framebuffer = 0;
        if gles3 {
            gl.GetIntegerv(ffi::DRAW_FRAMEBUFFER_BINDING, &mut draw_framebuffer);
            gl.GetIntegerv(ffi::READ_FRAMEBUFFER_BINDING, &mut read_framebuffer);
        } else {
            gl.GetIntegerv(ffi::FRAMEBUFFER_BINDING, &mut draw_framebuffer);
            read_framebuffer = draw_framebuffer;
        }

        let mut viewport = [0; 4];
        gl.GetIntegerv(ffi::VIEWPORT, viewport.as_mut_ptr());
        let mut clear_color = [0.; 4];
        gl.GetFloatv(ffi::COLOR_CLEAR_VALUE, clear_color.as_mut_ptr());

        Self {
            draw_framebuffer,
            read_framebuffer,
            viewport,
            clear_color,
            scissor_test: gl.IsEnabled(ffi::SCISSOR_TEST) == ffi::TRUE,
            blend: gl.IsEnabled(ffi::BLEND) == ffi::TRUE,
        }
    }

    /// Restores the saved state, and the state that smithay never sets and so expects at its
    /// default: the depth test, and the bound buffers, renderbuffer, and texture.
    unsafe fn restore(self, gl: &ffi::Gles2, gles3: bool) {
        gl.Disable(ffi::DEPTH_TEST);
        gl.BindBuffer(ffi::ARRAY_BUFFER, 0);
        gl.BindBuffer(ffi::ELEMENT_ARRAY_BUFFER, 0);
        gl.BindRenderbuffer(ffi::RENDERBUFFER, 0);
        gl.ActiveTexture(ffi::TEXTURE0);
        gl.BindTexture(ffi::TEXTURE_2D, 0);

        if gles3 {
            gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, self.draw_framebuffer as GLuint);
            gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, self.read_framebuffer as GLuint);
        } else {
            gl.BindFramebuffer(ffi::FRAMEBUFFER, self.draw_framebuffer as GLuint);
        }

        let [x, y, w, h] = self.viewport;
        gl.Viewport(x, y, w, h);
        let [r, g, b, a] = self.clear_color;
        gl.ClearColor(r, g, b, a);
        set_enabled(gl, ffi::SCISSOR_TEST, self.scissor_test);
        set_enabled(gl, ffi::BLEND, self.blend);
    }
}

unsafe fn set_enabled(gl: &ffi::Gles2, capability: u32, enabled: bool) {
    if enabled {
        gl.Enable(capability);
    } else {
        gl.Disable(capability);
    }
}

impl Made {
    fn new(renderer: &mut GlesRenderer, size: Size<i32, Buffer>) -> anyhow::Result<Self> {
        let _span = tracy_client::span!("scene::render::Made::new");

        let texture: GlesTexture = renderer
            .create_buffer(Fourcc::Abgr8888, size)
            .context("error creating the color texture")?;
        let color = texture.tex_id();

        let gles3 = is_gles3(renderer);
        let mut objects = Objects::new(renderer);

        let (framebuffer, depth, multisampled) = renderer
            .with_context(|gl| unsafe {
                while gl.GetError() != ffi::NO_ERROR {}
                let saved = SavedState::save(gl, gles3);

                let res = (|| {
                    let mut framebuffer = 0;
                    gl.GenFramebuffers(1, &mut framebuffer);
                    objects.add(Object::Framebuffer(framebuffer));
                    gl.BindFramebuffer(ffi::FRAMEBUFFER, framebuffer);
                    gl.FramebufferTexture2D(
                        ffi::FRAMEBUFFER,
                        ffi::COLOR_ATTACHMENT0,
                        ffi::TEXTURE_2D,
                        color,
                        0,
                    );

                    let mut depth = 0;
                    if gles3 {
                        gl.GenTextures(1, &mut depth);
                        objects.add(Object::Texture(depth));
                        gl.ActiveTexture(ffi::TEXTURE0);
                        gl.BindTexture(ffi::TEXTURE_2D, depth);
                        gl.TexImage2D(
                            ffi::TEXTURE_2D,
                            0,
                            ffi::DEPTH_COMPONENT24 as GLint,
                            size.w,
                            size.h,
                            0,
                            ffi::DEPTH_COMPONENT,
                            ffi::UNSIGNED_INT,
                            ptr::null(),
                        );
                        for filter in [ffi::TEXTURE_MIN_FILTER, ffi::TEXTURE_MAG_FILTER] {
                            gl.TexParameteri(ffi::TEXTURE_2D, filter, ffi::NEAREST as GLint);
                        }
                        gl.FramebufferTexture2D(
                            ffi::FRAMEBUFFER,
                            ffi::DEPTH_ATTACHMENT,
                            ffi::TEXTURE_2D,
                            depth,
                            0,
                        );
                    } else {
                        gl.GenRenderbuffers(1, &mut depth);
                        objects.add(Object::Renderbuffer(depth));
                        gl.BindRenderbuffer(ffi::RENDERBUFFER, depth);
                        gl.RenderbufferStorage(
                            ffi::RENDERBUFFER,
                            ffi::DEPTH_COMPONENT16,
                            size.w,
                            size.h,
                        );
                        gl.FramebufferRenderbuffer(
                            ffi::FRAMEBUFFER,
                            ffi::DEPTH_ATTACHMENT,
                            ffi::RENDERBUFFER,
                            depth,
                        );
                    }

                    let status = gl.CheckFramebufferStatus(ffi::FRAMEBUFFER);
                    ensure!(
                        status == ffi::FRAMEBUFFER_COMPLETE,
                        "the framebuffer is incomplete: {status:#x}"
                    );

                    // Multisampled renderbuffers and the blit that resolves them are in GLES 3.
                    let mut multisampled = None;
                    if gles3 {
                        let mut max_samples = 0;
                        gl.GetIntegerv(ffi::MAX_SAMPLES, &mut max_samples);
                        if max_samples >= SAMPLES {
                            multisampled = multisampled_framebuffer(gl, &mut objects, size);
                        }
                    }

                    let error = gl.GetError();
                    ensure!(error == ffi::NO_ERROR, "GL error {error:#x}");

                    Ok((framebuffer, depth, multisampled))
                })();

                saved.restore(gl, gles3);
                res
            })
            .context("error making GL context current")??;

        Ok(Self {
            texture,
            framebuffer,
            depth,
            multisampled,
            drawn: None,
            _objects: objects,
        })
    }

    fn draw(
        &mut self,
        renderer: &mut GlesRenderer,
        geometry: &Geometry,
        camera: Camera,
        look: Look,
        size: Size<i32, Buffer>,
    ) -> anyhow::Result<()> {
        trace!("drawing the Scene");

        let Look { dimming, fog } = look;

        let brightness = 1. - dimming;
        let program = match fog {
            Some(_) => &geometry.fogged.0,
            None => &geometry.plain,
        };
        // Where the view meets no triangle, it looks into endless fog, or at black without fog.
        let clear_color = fog.map_or([0.; 3], |fog| fog.color.map(|c| c * brightness));
        let [clear_r, clear_g, clear_b] = clear_color;

        let gles3 = is_gles3(renderer);
        let clip_from_world = camera
            .clip_from_world(size.w as f32 / size.h as f32)
            .to_cols_array();

        renderer
            .with_profiled_context(
                gpu_span_location!("scene::render::Made::draw"),
                |gl| unsafe {
                    while gl.GetError() != ffi::NO_ERROR {}
                    let saved = SavedState::save(gl, gles3);

                    gl.BindFramebuffer(
                        ffi::FRAMEBUFFER,
                        self.multisampled.unwrap_or(self.framebuffer),
                    );
                    gl.Viewport(0, 0, size.w, size.h);
                    gl.Disable(ffi::SCISSOR_TEST);
                    gl.Disable(ffi::BLEND);
                    gl.Enable(ffi::DEPTH_TEST);

                    gl.ClearColor(clear_r, clear_g, clear_b, 1.);
                    gl.Clear(ffi::COLOR_BUFFER_BIT | ffi::DEPTH_BUFFER_BIT);

                    gl.UseProgram(program.name);
                    gl.UniformMatrix4fv(
                        program.uniform_clip_from_world,
                        1,
                        ffi::FALSE,
                        clip_from_world.as_ptr(),
                    );
                    gl.Uniform1f(program.uniform_brightness, brightness);
                    if let Some(fog) = fog {
                        let uniforms = &geometry.fogged.1;
                        let camera_position = camera.position.to_array();
                        let color = fog.color.map(linear_from_srgb);
                        gl.Uniform3fv(uniforms.camera_position, 1, camera_position.as_ptr());
                        gl.Uniform1f(uniforms.density, fog.density);
                        gl.Uniform3fv(uniforms.color, 1, color.as_ptr());
                    }

                    // Smithay draws with instancing where it can, and leaves some attributes
                    // advancing once per instance. Niri's own draws rely on what it leaves.
                    let attribs = [
                        program.attrib_position,
                        program.attrib_color,
                        program.attrib_tex_coord,
                    ];
                    let mut divisors = [0; 3];
                    if gles3 {
                        for (attrib, divisor) in zip(attribs, &mut divisors) {
                            gl.GetVertexAttribiv(attrib, ffi::VERTEX_ATTRIB_ARRAY_DIVISOR, divisor);
                            gl.VertexAttribDivisor(attrib, 0);
                        }
                    }

                    let stride = size_of::<Vertex>() as i32;
                    gl.BindBuffer(ffi::ARRAY_BUFFER, geometry.vertices);
                    gl.EnableVertexAttribArray(program.attrib_position);
                    gl.VertexAttribPointer(
                        program.attrib_position,
                        3,
                        ffi::FLOAT,
                        ffi::FALSE,
                        stride,
                        ptr::null(),
                    );
                    gl.EnableVertexAttribArray(program.attrib_color);
                    gl.VertexAttribPointer(
                        program.attrib_color,
                        4,
                        ffi::FLOAT,
                        ffi::FALSE,
                        stride,
                        ptr::without_provenance(offset_of!(Vertex, color)),
                    );
                    gl.EnableVertexAttribArray(program.attrib_tex_coord);
                    gl.VertexAttribPointer(
                        program.attrib_tex_coord,
                        2,
                        ffi::FLOAT,
                        ffi::FALSE,
                        stride,
                        ptr::without_provenance(offset_of!(Vertex, tex_coord)),
                    );

                    gl.ActiveTexture(ffi::TEXTURE0);
                    gl.Uniform1i(program.uniform_tex, 0);
                    let tex_is_srgb = if geometry.textures_are_srgb { 1. } else { 0. };
                    gl.Uniform1f(program.uniform_tex_is_srgb, tex_is_srgb);

                    gl.BindBuffer(ffi::ELEMENT_ARRAY_BUFFER, geometry.indices);
                    for batch in &geometry.batches {
                        gl.BindTexture(ffi::TEXTURE_2D, batch.texture);
                        gl.DrawElements(
                            ffi::TRIANGLES,
                            batch.index_count,
                            ffi::UNSIGNED_INT,
                            ptr::without_provenance(batch.first_index * size_of::<u32>()),
                        );
                    }

                    for attrib in attribs {
                        gl.DisableVertexAttribArray(attrib);
                    }
                    if gles3 {
                        for (attrib, divisor) in zip(attribs, divisors) {
                            gl.VertexAttribDivisor(attrib, divisor as GLuint);
                        }
                    }

                    // Resolve the color to the texture. The depth goes with it, so that the depth
                    // of this frame stays readable at one sample per pixel.
                    if let Some(multisampled) = self.multisampled {
                        gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, multisampled);
                        gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, self.framebuffer);
                        gl.BlitFramebuffer(
                            0,
                            0,
                            size.w,
                            size.h,
                            0,
                            0,
                            size.w,
                            size.h,
                            ffi::COLOR_BUFFER_BIT | ffi::DEPTH_BUFFER_BIT,
                            ffi::NEAREST,
                        );
                    }

                    saved.restore(gl, gles3);

                    let error = gl.GetError();
                    if error != ffi::NO_ERROR {
                        bail!("GL error {error:#x}");
                    }
                    Ok(())
                },
            )
            .context("error making GL context current")?
    }
}

/// Makes a framebuffer with a color and a depth renderbuffer of [`SAMPLES`] samples per pixel.
///
/// Returns `None` when the context cannot make one. The renderbuffers go to `objects` either
/// way. The framebuffer binding is left changed.
unsafe fn multisampled_framebuffer(
    gl: &ffi::Gles2,
    objects: &mut Objects,
    size: Size<i32, Buffer>,
) -> Option<GLuint> {
    let mut framebuffer = 0;
    gl.GenFramebuffers(1, &mut framebuffer);
    objects.add(Object::Framebuffer(framebuffer));
    gl.BindFramebuffer(ffi::FRAMEBUFFER, framebuffer);

    let attachments = [
        (ffi::COLOR_ATTACHMENT0, ffi::RGBA8),
        (ffi::DEPTH_ATTACHMENT, ffi::DEPTH_COMPONENT24),
    ];
    for (attachment, format) in attachments {
        let mut renderbuffer = 0;
        gl.GenRenderbuffers(1, &mut renderbuffer);
        objects.add(Object::Renderbuffer(renderbuffer));
        gl.BindRenderbuffer(ffi::RENDERBUFFER, renderbuffer);
        gl.RenderbufferStorageMultisample(ffi::RENDERBUFFER, SAMPLES, format, size.w, size.h);
        gl.FramebufferRenderbuffer(
            ffi::FRAMEBUFFER,
            attachment,
            ffi::RENDERBUFFER,
            renderbuffer,
        );
    }

    let complete = gl.CheckFramebufferStatus(ffi::FRAMEBUFFER) == ffi::FRAMEBUFFER_COMPLETE;
    let error = gl.GetError();
    if !complete || error != ffi::NO_ERROR {
        debug!("no antialiasing for the Scene: the multisampled framebuffer cannot be made");
        return None;
    }

    Some(framebuffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns what a GLSL compiler keeps of a Scene shader that is compiled without FOG: the
    /// lines outside the blocks of FOG, without the comments.
    fn compiled_without_fog(source: &str) -> String {
        let source = shader_source(source, false);
        let mut kept = String::new();
        let mut in_fog_block = false;
        for line in source.lines() {
            match line.trim() {
                "#if defined(FOG)" => in_fog_block = true,
                "#endif" if in_fog_block => in_fog_block = false,
                _ if in_fog_block => (),
                line => {
                    let code = line.split("//").next().unwrap();
                    kept.push_str(code);
                    kept.push('\n');
                }
            }
        }
        assert!(!in_fog_block);
        kept
    }

    #[test]
    fn the_program_of_a_scene_without_fog_has_no_fog_in_it() {
        for source in [
            include_str!("shaders/scene.vert"),
            include_str!("shaders/scene.frag"),
        ] {
            let plain = compiled_without_fog(source);
            assert!(!plain.to_lowercase().contains("fog"), "{plain}");
            // What makes the shader a shader is still there.
            assert!(plain.contains("void main()"), "{plain}");

            assert!(!shader_source(source, false).contains("#define"));
            let fogged = shader_source(source, true);
            assert_eq!(fogged.matches("#define FOG\n").count(), 1, "{fogged}");
            assert!(fogged.find("#define FOG").unwrap() < fogged.find("#if").unwrap());
        }
    }

    #[test]
    fn a_texture_larger_than_the_gpu_allows_is_shrunk_in_proportion() {
        // Eight by four pixels: the left half red and the right half blue.
        let mut pixels = Vec::new();
        for _ in 0..4 {
            for x in 0..8 {
                pixels.extend(if x < 4 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                });
            }
        }
        assert_eq!(shrink_to_fit(8, 4, &pixels, 8), None);

        let shrunk = shrink_to_fit(8, 4, &pixels, 4).unwrap();
        assert_eq!(shrunk.dimensions(), (4, 2));
        assert_eq!(shrunk.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(shrunk.get_pixel(3, 1).0, [0, 0, 255, 255]);

        // The shorter side does not vanish.
        let shrunk = shrink_to_fit(8, 4, &pixels, 1).unwrap();
        assert_eq!(shrunk.dimensions(), (1, 1));
    }

    #[test]
    fn a_compressed_texture_larger_than_the_gpu_allows_loses_its_largest_levels() {
        // 16 × 8 pixels with every level: 8 × 4, 4 × 2, 2 × 1, and 1 × 1.
        let levels = [8, 2, 1, 1, 1].map(|blocks| vec![0; blocks * 16]);

        let (first, fitting) = levels_that_fit(16, 8, &levels, 16).unwrap();
        assert_eq!((first, fitting.len()), (0, 5));

        let (first, fitting) = levels_that_fit(16, 8, &levels, 4).unwrap();
        assert_eq!((first, fitting.len()), (2, 3));
        assert_eq!(ktx2::level_size(16, 8, first), (4, 2));

        // A file without the smaller levels has nothing that fits.
        let reason = levels_that_fit(16, 8, &levels[..2], 4).unwrap_err();
        assert_eq!(
            reason.to_string(),
            "a compressed texture of the Scene is 16 × 8, and its smallest mip level is 8 × 4: \
             the GPU allows at most 4 pixels each way"
        );
    }

    #[test]
    fn a_context_without_the_bc7_extension_refuses_bc7_by_name() {
        let limits = TextureLimits {
            max_size: 4096,
            any_size_is_complete: true,
            bc7: true,
        };
        assert_eq!(limits.block_format(BlockFormat::Bc7).unwrap(), 0x8E8D);

        let limits = TextureLimits {
            bc7: false,
            ..limits
        };
        let reason = limits.block_format(BlockFormat::Bc7).unwrap_err();
        assert_eq!(
            reason.to_string(),
            "a texture of the Scene is compressed as BC7, which this GPU cannot draw: its GL \
             context lacks GL_EXT_texture_compression_bptc"
        );
    }
}
