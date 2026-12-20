use gtk::cairo;
use niri::niri::OutputRenderElements;
use niri::render_helpers::background_effect::{self, BackgroundEffect};
use niri::render_helpers::blur::BlurOptions;
use niri::render_helpers::memory::MemoryBuffer;
use niri::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use niri::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use niri::render_helpers::xray::{Xray, XrayPos};
use niri::render_helpers::{RenderCtx, RenderTarget};
use niri_config::CornerRadius;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::{Kind, RenderElement};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::Color32F;
use smithay::utils::{Logical, Physical, Point, Rectangle, Size, Transform};

use super::{Args, TestCase};

/// Glass in xray mode over a wallpaper of stripes and text, to compare by eye with the prototype.
pub struct Glass {
    xray: Xray,
    effect: BackgroundEffect,
    wallpaper: Option<(Size<i32, Physical>, MemoryBuffer)>,
}

impl Glass {
    pub fn xray(_args: Args) -> Self {
        Self {
            xray: Xray::new(),
            effect: BackgroundEffect::new(),
            wallpaper: None,
        }
    }

    fn wallpaper(&mut self, size: Size<i32, Physical>) -> &MemoryBuffer {
        if self.wallpaper.as_ref().is_none_or(|(s, _)| *s != size) {
            let buffer = draw_wallpaper(size).unwrap();
            self.wallpaper = Some((size, buffer));
        }
        &self.wallpaper.as_ref().unwrap().1
    }
}

impl TestCase for Glass {
    fn render(
        &mut self,
        renderer: &mut GlesRenderer,
        size: Size<i32, Physical>,
    ) -> Vec<Box<dyn RenderElement<GlesRenderer>>> {
        let wallpaper = TextureBuffer::from_memory_buffer(renderer, self.wallpaper(size)).unwrap();
        let wallpaper = PrimaryGpuTextureRenderElement(TextureRenderElement::from_texture_buffer(
            wallpaper,
            (0., 0.),
            1.,
            None,
            None,
            Kind::Unspecified,
        ));

        // The xray buffer holds the wallpaper, as it holds background layer surfaces in niri.
        let logical_size = size.to_f64().to_logical(1.);
        let target = RenderTarget::Output as usize;
        self.xray.workspaces = vec![(Rectangle::from_size(logical_size), Color32F::BLACK)];
        {
            let mut buffer = self.xray.background[target].borrow_mut();
            buffer.update_size(size, 1.0.into());
            buffer.update_blur_options(BlurOptions::from(niri_config::Blur::default()));
            let elements = buffer.elements();
            elements.clear();
            elements.push(OutputRenderElements::Texture(wallpaper.clone()));
        }

        let mut rv: Vec<Box<dyn RenderElement<GlesRenderer>>> = Vec::new();
        let effect = niri_config::BackgroundEffect {
            xray: Some(true),
            glass: Some(true),
            ..Default::default()
        };
        let panel_size = Size::<f64, Logical>::from((
            f64::min(340., logical_size.w * 0.4),
            f64::min(300., logical_size.h * 0.52),
        ));
        for x in [0.3, 0.7] {
            let loc = Point::from((
                logical_size.w * x - panel_size.w / 2.,
                (logical_size.h - panel_size.h) / 2.,
            ));
            let geometry = Rectangle::new(loc, panel_size);
            let ctx = RenderCtx {
                renderer: &mut *renderer,
                target: RenderTarget::Output,
                xray: Some(&self.xray),
            };
            background_effect::render_for_panel(
                &mut self.effect,
                ctx,
                None,
                geometry,
                1.,
                niri_config::Blur::default(),
                niri_config::Glass::default(),
                CornerRadius::from(28.),
                effect,
                XrayPos::default().offset(loc),
                &mut |elem| rv.push(Box::new(elem)),
            );
        }

        rv.push(Box::new(wallpaper));
        rv
    }
}

/// Draws diagonal stripes, a gradient, a checkerboard and lines of text, in the manner of the
/// backdrop of the prototype.
fn draw_wallpaper(size: Size<i32, Physical>) -> anyhow::Result<MemoryBuffer> {
    let (w, h) = (size.w, size.h);
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h)?;
    let cr = cairo::Context::new(&surface)?;
    let (wf, hf) = (f64::from(w), f64::from(h));

    let gradient = cairo::LinearGradient::new(0., 0., wf, hf);
    gradient.add_color_stop_rgb(0., 0.08, 0.19, 0.42);
    gradient.add_color_stop_rgb(0.5, 0.48, 0.18, 0.56);
    gradient.add_color_stop_rgb(1., 0.94, 0.42, 0.23);
    cr.set_source(&gradient)?;
    cr.paint()?;

    // A band of white diagonal stripes.
    cr.save()?;
    cr.rectangle(0., hf * 0.58, wf, hf * 0.16);
    cr.clip();
    cr.set_source_rgba(1., 1., 1., 0.85);
    cr.set_line_width(3.);
    let mut x = -hf;
    while x < wf + hf {
        cr.move_to(x, hf * 0.58);
        cr.line_to(x + hf * 0.16, hf * 0.74);
        x += 18.;
    }
    cr.stroke()?;
    cr.restore()?;

    // A checkerboard.
    cr.set_source_rgba(0., 0., 0., 0.55);
    let cell = f64::max(10., (hf * 0.03).round());
    for j in 0..4 {
        for i in 0..14 {
            if (i + j) % 2 == 1 {
                cr.rectangle(
                    wf * 0.55 + f64::from(i) * cell,
                    hf * 0.08 + f64::from(j) * cell,
                    cell,
                    cell,
                );
            }
        }
    }
    cr.fill()?;

    cr.set_source_rgb(1., 1., 1.);
    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Bold,
    );
    cr.set_font_size((hf * 0.22).round());
    cr.move_to(wf * 0.06, hf * 0.42);
    cr.show_text("niri")?;

    cr.select_font_face(
        "sans-serif",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Normal,
    );
    cr.set_font_size(f64::max(13., (hf * 0.035).round()));
    let lines = [
        "The quick brown fox jumps over the lazy dog.",
        "Columns scroll sideways; workspaces stack vertically.",
        "0123456789 - edges, glyphs and stripes show the bend.",
    ];
    for (i, line) in lines.iter().enumerate() {
        cr.move_to(wf * 0.06, hf * (0.84 + i as f64 * 0.055));
        cr.show_text(line)?;
    }
    drop(cr);

    let data = surface.take_data()?;
    Ok(MemoryBuffer::new(
        data.to_vec(),
        Fourcc::Argb8888,
        (w, h),
        1.,
        Transform::Normal,
    ))
}
