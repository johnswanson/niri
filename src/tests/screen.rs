//! Rendering an output of the fixture to pixels.

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::gles::GlesTexture;
use smithay::backend::renderer::{Bind as _, Color32F, ExportMem as _};
use smithay::utils::{Scale, Transform};

use super::Fixture;
use crate::render_helpers::{
    copy_framebuffer, create_texture, render_to_vec, RenderCtx, RenderTarget,
};

pub struct Screen {
    pub pixels: Vec<u8>,
    width: usize,
    /// How many render elements the output had.
    pub elements: usize,
}

impl Screen {
    /// The color of the pixel at the given position, as RGBA.
    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let idx = (y * self.width + x) * 4;
        self.pixels[idx..idx + 4].try_into().unwrap()
    }
}

/// Renders the output with the given number as it would appear on screen.
///
/// The fixture needs a renderer: `f.niri_state().backend.headless().add_renderer()`.
pub fn render_output(f: &mut Fixture, n: u8) -> Screen {
    let output = f.niri_output(n);
    let state = f.niri_state();
    let niri = &mut state.niri;
    niri.update_render_elements(Some(&output));

    let size = output.current_mode().unwrap().size;
    let scale = Scale::from(output.current_scale().fractional_scale());

    let mut count = 0;
    let pixels = state
        .backend
        .with_primary_renderer(|renderer| {
            let ctx = RenderCtx {
                renderer,
                target: RenderTarget::Output,
                xray: None,
            };
            let elements = niri.render_to_vec(ctx, &output, false);
            count = elements.len();
            render_to_vec(
                renderer,
                size,
                scale,
                Transform::Normal,
                Fourcc::Abgr8888,
                elements.iter().rev(),
            )
            .unwrap()
        })
        .unwrap();

    // As after every frame that niri draws.
    niri.show_scene_draw_problem();

    Screen {
        pixels,
        width: size.w as usize,
        elements: count,
    }
}

/// An output of the fixture that is drawn frame after frame as the backend draws it: into one
/// buffer that keeps its contents, and only where the damage tracker reports damage.
///
/// [`render_output`] draws everything anew, so it cannot show content that went stale.
pub struct TrackedOutput {
    n: u8,
    tracker: OutputDamageTracker,
    texture: Option<GlesTexture>,
}

impl TrackedOutput {
    pub fn new(f: &mut Fixture, n: u8) -> Self {
        let output = f.niri_output(n);
        Self {
            n,
            tracker: OutputDamageTracker::from_output(&output),
            texture: None,
        }
    }

    /// Draws the next frame, and returns the contents of the buffer after it.
    pub fn render(&mut self, f: &mut Fixture) -> Screen {
        let output = f.niri_output(self.n);
        let state = f.niri_state();
        let niri = &mut state.niri;
        niri.update_render_elements(Some(&output));

        let size = output.current_mode().unwrap().size;
        let fourcc = Fourcc::Abgr8888;

        let mut count = 0;
        let pixels = state
            .backend
            .with_primary_renderer(|renderer| {
                let ctx = RenderCtx {
                    renderer,
                    target: RenderTarget::Output,
                    xray: None,
                };
                let elements = niri.render_to_vec(ctx, &output, false);
                count = elements.len();

                let texture = self
                    .texture
                    .get_or_insert_with(|| create_texture(renderer, size, fourcc).unwrap());
                let mut target = renderer.bind(texture).unwrap();
                self.tracker
                    .render_output(renderer, &mut target, 1, &elements, Color32F::TRANSPARENT)
                    .unwrap();

                let mapping = copy_framebuffer(renderer, &target, fourcc).unwrap();
                renderer.map_texture(&mapping).unwrap().to_vec()
            })
            .unwrap();

        niri.show_scene_draw_problem();

        Screen {
            pixels,
            width: size.w as usize,
            elements: count,
        }
    }
}
