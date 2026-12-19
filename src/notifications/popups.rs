//! Draws notification popups. Decides nothing: what to show and where comes from the core.

use std::cell::RefCell;
use std::collections::HashMap;

use ordered_float::NotNan;
use pangocairo::cairo::{self, ImageSurface};
use pangocairo::pango::{self, AttrInt, AttrList, EllipsizeMode, FontDescription, WrapMode};
use smithay::backend::renderer::element::Kind;
use smithay::reexports::gbm::Format as Fourcc;
use smithay::utils::{Logical, Point, Rectangle, Transform};

use super::core::{place_popups, popup_at, Popup};
use crate::render_helpers::memory::MemoryBuffer;
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use crate::utils::to_physical_precise_round;

const PADDING: i32 = 8;
const FONT: &str = "sans 14px";
const BORDER: i32 = 4;
/// Width of the text of a popup, in logical pixels. Longer lines wrap.
const TEXT_WIDTH: i32 = 320;
/// A popup shows at most this many lines of text.
const MAX_LINES: i32 = 8;

#[derive(Default)]
pub struct PopupRenderer {
    buffers: RefCell<HashMap<(u32, NotNan<f64>), CachedBuffer>>,
}

struct CachedBuffer {
    // The text that the buffer was drawn from, to redraw when a popup's text changes.
    summary: String,
    body: String,
    buffer: Option<MemoryBuffer>,
}

impl PopupRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Renders `popups` into the corner of `area`, which is in output-local coordinates.
    pub fn render<'a, R: NiriRenderer>(
        &self,
        renderer: &mut R,
        scale: f64,
        area: Rectangle<f64, Logical>,
        popups: impl Iterator<Item = &'a Popup>,
        push: &mut dyn FnMut(PrimaryGpuTextureRenderElement),
    ) {
        let _span = tracy_client::span!("PopupRenderer::render");

        let mut cache = self.buffers.borrow_mut();

        let mut ids = Vec::new();
        let mut buffers = Vec::new();
        for popup in popups {
            ids.push(popup.id);

            if let Some(buffer) = cached_buffer(&mut cache, popup, scale) {
                buffers.push(buffer);
            }
        }
        cache.retain(|(id, _), _| ids.contains(id));

        if buffers.is_empty() {
            return;
        }

        let sizes: Vec<_> = buffers.iter().map(|buffer| buffer.logical_size()).collect();
        let locations = place_popups(area, &sizes);

        for (buffer, location) in buffers.iter().zip(locations) {
            let Ok(buffer) = TextureBuffer::from_memory_buffer(renderer.as_gles_renderer(), buffer)
            else {
                continue;
            };

            let location = location.to_physical_precise_round(scale).to_logical(scale);
            let elem = TextureRenderElement::from_texture_buffer(
                buffer,
                location,
                1.,
                None,
                None,
                Kind::Unspecified,
            );
            push(PrimaryGpuTextureRenderElement(elem));
        }
    }
}

impl PopupRenderer {
    /// Finds the popup that is drawn at `pos`, when [`Self::render`] gets the same `scale`,
    /// `area`, and `popups`. Returns its id.
    pub fn popup_under<'a>(
        &self,
        scale: f64,
        area: Rectangle<f64, Logical>,
        popups: impl Iterator<Item = &'a Popup>,
        pos: Point<f64, Logical>,
    ) -> Option<u32> {
        let mut cache = self.buffers.borrow_mut();

        // As in render(), a popup that cannot be drawn takes no room.
        let (ids, sizes): (Vec<_>, Vec<_>) = popups
            .filter_map(|popup| {
                let buffer = cached_buffer(&mut cache, popup, scale)?;
                Some((popup.id, buffer.logical_size()))
            })
            .unzip();

        popup_at(area, &sizes, pos).map(|idx| ids[idx])
    }
}

/// Returns the drawing of `popup` at this scale: from the cache when the text is the same, drawn
/// anew otherwise.
fn cached_buffer(
    cache: &mut HashMap<(u32, NotNan<f64>), CachedBuffer>,
    popup: &Popup,
    scale: f64,
) -> Option<MemoryBuffer> {
    let key = (popup.id, NotNan::new(scale).unwrap());
    if cache
        .get(&key)
        .is_some_and(|c| c.summary != popup.summary || c.body != popup.body)
    {
        cache.remove(&key);
    }
    let cached = cache.entry(key).or_insert_with(|| CachedBuffer {
        summary: popup.summary.clone(),
        body: popup.body.clone(),
        buffer: draw_popup(&popup.summary, &popup.body, scale)
            .map_err(|err| warn!("error drawing notification popup: {err:?}"))
            .ok(),
    });
    cached.buffer.clone()
}

/// Draws one popup: the summary in bold, then the body, both as plain text.
pub fn draw_popup(summary: &str, body: &str, scale: f64) -> anyhow::Result<MemoryBuffer> {
    let _span = tracy_client::span!("notifications::draw_popup");

    let padding: i32 = to_physical_precise_round(scale, PADDING);
    let text_width: i32 = to_physical_precise_round(scale, TEXT_WIDTH);

    let mut font = FontDescription::from_string(FONT);
    font.set_absolute_size(to_physical_precise_round(scale, font.size()));

    let mut text = String::from(summary);
    if !body.is_empty() {
        text.push('\n');
        text.push_str(body);
    }

    let attrs = AttrList::new();
    let mut bold = AttrInt::new_weight(pango::Weight::Bold);
    bold.set_start_index(0);
    bold.set_end_index(summary.len() as u32);
    attrs.insert(bold);

    let set_up = |layout: &pango::Layout| {
        layout.context().set_round_glyph_positions(false);
        layout.set_font_description(Some(&font));
        layout.set_width(text_width * pango::SCALE);
        layout.set_wrap(WrapMode::WordChar);
        // A negative height is a number of lines.
        layout.set_height(-MAX_LINES);
        layout.set_ellipsize(EllipsizeMode::End);
        // The text comes from an app: never interpret it as markup.
        layout.set_text(&text);
        layout.set_attributes(Some(&attrs));
    };

    let surface = ImageSurface::create(cairo::Format::ARgb32, 0, 0)?;
    let cr = cairo::Context::new(&surface)?;
    let layout = pangocairo::functions::create_layout(&cr);
    set_up(&layout);

    let (_, mut height) = layout.pixel_size();
    // Guard against a huge font or scale.
    height = height.min(16383 - padding * 2);
    let width = text_width + padding * 2;
    height += padding * 2;

    let surface = ImageSurface::create(cairo::Format::ARgb32, width, height)?;
    let cr = cairo::Context::new(&surface)?;
    cr.set_source_rgb(0.1, 0.1, 0.1);
    cr.paint()?;

    cr.move_to(padding.into(), padding.into());
    let layout = pangocairo::functions::create_layout(&cr);
    set_up(&layout);

    cr.set_source_rgb(1., 1., 1.);
    pangocairo::functions::show_layout(&cr, &layout);

    cr.move_to(0., 0.);
    cr.line_to(width.into(), 0.);
    cr.line_to(width.into(), height.into());
    cr.line_to(0., height.into());
    cr.line_to(0., 0.);
    cr.set_source_rgb(0.5, 0.8, 1.);
    // Keep the border width even to avoid blurry edges.
    cr.set_line_width((f64::from(BORDER) / 2. * scale).round() * 2.);
    cr.stroke()?;
    drop(cr);

    let data = surface.take_data().unwrap();
    let buffer = MemoryBuffer::new(
        data.to_vec(),
        Fourcc::Argb8888,
        (width, height),
        scale,
        Transform::Normal,
    );

    Ok(buffer)
}
