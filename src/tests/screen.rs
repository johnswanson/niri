//! Rendering an output of the fixture to pixels.

use smithay::backend::allocator::Fourcc;
use smithay::utils::{Scale, Transform};

use super::Fixture;
use crate::render_helpers::{render_to_vec, RenderCtx, RenderTarget};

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

    Screen {
        pixels,
        width: size.w as usize,
        elements: count,
    }
}
