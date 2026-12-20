//! Drawing of glass: blur that bends the backdrop along the edge of a rounded rectangle and
//! lights its rim.

use std::collections::HashMap;
use std::rc::Rc;

use glam::{Mat3, Vec2};
use niri_config::CornerRadius;
use smithay::backend::renderer::element::{Kind, RenderElement};
use smithay::backend::renderer::gles::{
    GlesError, GlesFrame, GlesRenderer, GlesTexture, Uniform, UniformName, UniformType,
};
use smithay::backend::renderer::{Color32F, Texture as _};
use smithay::utils::{Buffer, Logical, Physical, Point, Rectangle, Size};

use crate::render_helpers::shader_element::{ShaderProgram, ShaderRenderElement};
use crate::render_helpers::shaders::{mat3_uniform, ProgramType};

/// Width of the rim line in logical pixels.
const RIM_WIDTH: f32 = 1.6;

pub fn compile_program(renderer: &mut GlesRenderer) -> Result<ShaderProgram, GlesError> {
    ShaderProgram::compile(
        renderer,
        concat!(
            include_str!("shaders/glass.frag"),
            include_str!("shaders/rounding_alpha.frag"),
            include_str!("shaders/postprocess.frag"),
        ),
        &[
            UniformName::new("tex_size", UniformType::_2f),
            UniformName::new("input_to_geo", UniformType::Matrix3x3),
            UniformName::new("geo_to_input", UniformType::Matrix3x3),
            UniformName::new("geo_size", UniformType::_2f),
            UniformName::new("corner_radius", UniformType::_4f),
            UniformName::new("refraction", UniformType::_1f),
            UniformName::new("edge_width", UniformType::_1f),
            UniformName::new("rim_width", UniformType::_1f),
            UniformName::new("chromatic_aberration", UniformType::_1f),
            UniformName::new("rim", UniformType::_1f),
            UniformName::new("frost", UniformType::_1f),
            UniformName::new("tint", UniformType::_1f),
            UniformName::new("light_dir", UniformType::_2f),
            UniformName::new("noise", UniformType::_1f),
            UniformName::new("saturation", UniformType::_1f),
            UniformName::new("bg_color", UniformType::_4f),
        ],
        &["niri_tex_sharp", "niri_tex_blurred"],
    )
}

/// Grows `geometry` on each side by the farthest that glass bends, the refraction distance, so
/// that a capture of it holds what the bend reads.
pub fn with_margin(
    geometry: Rectangle<f64, Logical>,
    glass: niri_config::Glass,
) -> Rectangle<f64, Logical> {
    let margin = glass.refraction.max(0.).ceil();
    let mut geometry = geometry;
    geometry.loc -= Point::from((margin, margin));
    geometry.size += Size::from((margin * 2., margin * 2.));
    geometry
}

/// One draw of glass from a sharp and a blurred copy of the backdrop.
#[derive(Debug)]
pub struct GlassDraw {
    pub glass: niri_config::Glass,
    /// Length of a logical pixel of the surface in the units of `geo_size`.
    ///
    /// Refraction, edge width and the rim line scale with the surface by it.
    pub unit: f32,
    /// Maps texture coordinates (0 to 1 over the whole texture) to the clip geometry (0 to 1).
    pub input_to_geo: Mat3,
    /// Size of the clip geometry.
    pub geo_size: Vec2,
    pub corner_radius: CornerRadius,
    /// Scale for antialiasing the rounded corners.
    pub scale: f32,
    pub noise: f32,
    pub saturation: f32,
    /// Color mixed behind both copies.
    pub bg_color: Color32F,
}

impl GlassDraw {
    /// Draws glass into `dst` of `frame`.
    ///
    /// `src` is the part of the textures that `dst` shows, in buffer pixels. The two textures have
    /// the same size; the bend reads them outside `src` too.
    pub fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        sharp: GlesTexture,
        blurred: GlesTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        let tex_size = sharp.size();
        let uniforms = self.uniforms(tex_size);
        let textures = HashMap::from([
            (String::from("niri_tex_sharp"), sharp),
            (String::from("niri_tex_blurred"), blurred),
        ]);

        // The element only carries the program, the uniforms and the textures to the draw call;
        // its own geometry is not used.
        let elem = ShaderRenderElement::new(
            ProgramType::Glass,
            Size::<f64, Logical>::default(),
            None,
            self.scale,
            1.,
            Rc::from(uniforms),
            textures,
            Kind::Unspecified,
        );
        RenderElement::<GlesRenderer>::draw(&elem, frame, src, dst, damage, &[], None)
    }

    fn uniforms(&self, tex_size: Size<i32, Buffer>) -> Vec<Uniform<'static>> {
        let glass = &self.glass;
        let unit = self.unit;
        let angle = (glass.light_angle as f32).to_radians();
        // Clockwise from the top, with y down.
        let light_dir = [angle.sin(), -angle.cos()];

        vec![
            Uniform::new("tex_size", [tex_size.w as f32, tex_size.h as f32]),
            mat3_uniform("input_to_geo", self.input_to_geo),
            mat3_uniform("geo_to_input", self.input_to_geo.inverse()),
            Uniform::new("geo_size", <[f32; 2]>::from(self.geo_size)),
            Uniform::new("corner_radius", <[f32; 4]>::from(self.corner_radius)),
            Uniform::new("refraction", glass.refraction as f32 * unit),
            Uniform::new("edge_width", glass.edge_width as f32 * unit),
            Uniform::new("rim_width", RIM_WIDTH * unit),
            Uniform::new("chromatic_aberration", glass.chromatic_aberration as f32),
            Uniform::new("rim", glass.rim as f32),
            Uniform::new("frost", glass.frost as f32),
            Uniform::new("tint", glass.tint as f32),
            Uniform::new("light_dir", light_dir),
            Uniform::new("noise", self.noise),
            Uniform::new("saturation", self.saturation),
            Uniform::new("bg_color", self.bg_color.components()),
        ]
    }
}
