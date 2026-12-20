//! Draws notification popups. Decides nothing: what to show and where comes from the core.

use std::cell::RefCell;
use std::collections::HashMap;

use niri_config::{BlockOutFrom, CornerRadius, PopupPosition};
use ordered_float::NotNan;
use pangocairo::cairo::{self, ImageSurface};
use pangocairo::pango::{self, AttrInt, AttrList, EllipsizeMode, FontDescription, WrapMode};
use smithay::backend::renderer::element::Kind;
use smithay::reexports::gbm::Format as Fourcc;
use smithay::utils::{Logical, Point, Rectangle, Transform};

use super::core::{place_popups, popup_at, Popup};
use crate::niri_render_elements;
use crate::render_helpers::background_effect::{self, BackgroundEffect, BackgroundEffectElement};
use crate::render_helpers::memory::MemoryBuffer;
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use crate::render_helpers::xray::XrayPos;
use crate::render_helpers::{RenderCtx, RenderTarget};
use crate::utils::to_physical_precise_round;

const PADDING: i32 = 8;
const FONT: &str = "sans 14px";
const BORDER: i32 = 4;
/// Width of the text of a popup, in logical pixels. Longer lines wrap.
const TEXT_WIDTH: i32 = 320;
/// A popup shows at most this many lines of text.
const MAX_LINES: i32 = 8;

/// What stands in for a popup in a capture that it is blocked out of.
const BLOCK_OUT_COLOR: [f32; 4] = [0., 0., 0., 1.];

niri_render_elements! {
    PopupRenderElement => {
        Texture = PrimaryGpuTextureRenderElement,
        SolidColor = SolidColorRenderElement,
        BackgroundEffect = BackgroundEffectElement,
    }
}

/// How a popup is drawn for one render target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupLook {
    /// With its text.
    Text,
    /// As a solid rectangle of its size.
    BlockedOut,
    /// Not at all.
    Hidden,
}

impl PopupLook {
    pub fn for_target(target: RenderTarget, block_out_from: Option<BlockOutFrom>) -> Self {
        if target.should_hide(block_out_from) {
            Self::Hidden
        } else if target.should_block_out(block_out_from) {
            Self::BlockedOut
        } else {
            Self::Text
        }
    }
}

#[derive(Default)]
pub struct PopupRenderer {
    buffers: RefCell<HashMap<(u32, NotNan<f64>), CachedBuffer>>,
    /// The state behind each popup that is not its text, by notification id.
    ///
    /// A popup has no surface to keep its background effect, so the renderer keeps it.
    backings: RefCell<HashMap<u32, Backing>>,
}

struct Backing {
    background_effect: BackgroundEffect,
    block_out_buffer: SolidColorBuffer,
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

    /// Renders `popups` into the corner of `area` that `config` names. `area` is in output-local
    /// coordinates.
    ///
    /// The position, the opacity, the background effect, and the block-out are read from `config`
    /// on every call, so a changed config shows on the next frame.
    pub fn render<'a, R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        scale: f64,
        area: Rectangle<f64, Logical>,
        config: &niri_config::Notifications,
        blur_config: niri_config::Blur,
        glass_config: niri_config::Glass,
        popups: impl Iterator<Item = &'a Popup>,
        push: &mut dyn FnMut(PopupRenderElement),
    ) {
        let _span = tracy_client::span!("PopupRenderer::render");

        let mut cache = self.buffers.borrow_mut();

        let mut ids = Vec::new();
        let mut buffers = Vec::new();
        for popup in popups {
            ids.push(popup.id);

            if let Some(buffer) = cached_buffer(&mut cache, popup, scale) {
                buffers.push((popup.id, buffer));
            }
        }
        cache.retain(|(id, _), _| ids.contains(id));

        let mut backings = self.backings.borrow_mut();
        backings.retain(|id, _| ids.contains(id));

        if buffers.is_empty() {
            return;
        }

        let look = PopupLook::for_target(ctx.target, config.block_out_from);
        if look == PopupLook::Hidden {
            return;
        }
        let alpha = config.opacity.clamp(0., 1.);

        let sizes: Vec<_> = buffers
            .iter()
            .map(|(_, buffer)| buffer.logical_size())
            .collect();
        let locations = place_popups(config.position, area, &sizes);

        for (((id, buffer), size), location) in buffers.iter().zip(sizes).zip(locations) {
            let location = location.to_physical_precise_round(scale).to_logical(scale);

            let backing = backings.entry(*id).or_insert_with(|| Backing {
                background_effect: BackgroundEffect::new(),
                block_out_buffer: SolidColorBuffer::new(size, BLOCK_OUT_COLOR),
            });

            if look == PopupLook::BlockedOut {
                backing.block_out_buffer.resize(size);
                let elem = SolidColorRenderElement::from_buffer(
                    &backing.block_out_buffer,
                    location,
                    alpha,
                    Kind::Unspecified,
                );
                push(elem.into());
            } else if let Ok(buffer) =
                TextureBuffer::from_memory_buffer(ctx.renderer.as_gles_renderer(), buffer)
            {
                let elem = TextureRenderElement::from_texture_buffer(
                    buffer,
                    location,
                    alpha,
                    None,
                    None,
                    Kind::Unspecified,
                );
                push(PrimaryGpuTextureRenderElement(elem).into());
            } else {
                continue;
            }

            // The background effect goes below the popup, and shows through it when the opacity
            // is below 1.
            background_effect::render_for_panel(
                &mut backing.background_effect,
                ctx.as_gles(),
                None,
                Rectangle::new(location, size),
                scale,
                blur_config,
                glass_config,
                CornerRadius::default(),
                config.background_effect,
                XrayPos::default().offset(location),
                &mut |elem| push(elem.into()),
            );
        }
    }
}

impl PopupRenderer {
    /// Finds the popup that is drawn at `pos`, when [`Self::render`] for the screen gets the same
    /// `scale`, `area`, `popups`, and position of the popups. Returns its id.
    pub fn popup_under<'a>(
        &self,
        scale: f64,
        area: Rectangle<f64, Logical>,
        position: PopupPosition,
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

        popup_at(position, area, &sizes, pos).map(|idx| ids[idx])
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

#[cfg(test)]
mod tests {
    use niri_config::{BlockOutKind, BlockOutTarget};

    use super::*;

    const TARGETS: [RenderTarget; 3] = [
        RenderTarget::Output,
        RenderTarget::Screencast,
        RenderTarget::ScreenCapture,
    ];

    fn looks(block_out_from: Option<BlockOutFrom>) -> [PopupLook; 3] {
        TARGETS.map(|target| PopupLook::for_target(target, block_out_from))
    }

    fn block_out(target: BlockOutTarget, kind: BlockOutKind) -> Option<BlockOutFrom> {
        Some(BlockOutFrom { target, kind })
    }

    #[test]
    fn popups_show_in_every_capture_by_default() {
        let block_out_from = niri_config::Notifications::default().block_out_from;
        assert_eq!(
            looks(block_out_from),
            [PopupLook::Text, PopupLook::Text, PopupLook::Text]
        );
    }

    #[test]
    fn block_out_from_screencast_leaves_screenshots_alone() {
        assert_eq!(
            looks(block_out(BlockOutTarget::Screencast, BlockOutKind::Fill)),
            [PopupLook::Text, PopupLook::BlockedOut, PopupLook::Text]
        );
    }

    #[test]
    fn block_out_from_screen_capture_covers_screencasts_and_screenshots() {
        assert_eq!(
            looks(block_out(BlockOutTarget::ScreenCapture, BlockOutKind::Fill)),
            [
                PopupLook::Text,
                PopupLook::BlockedOut,
                PopupLook::BlockedOut
            ]
        );
    }

    #[test]
    fn kind_hide_removes_the_popup_from_the_capture() {
        assert_eq!(
            looks(block_out(BlockOutTarget::Screencast, BlockOutKind::Hide)),
            [PopupLook::Text, PopupLook::Hidden, PopupLook::Text]
        );
        assert_eq!(
            looks(block_out(BlockOutTarget::ScreenCapture, BlockOutKind::Hide)),
            [PopupLook::Text, PopupLook::Hidden, PopupLook::Hidden]
        );
    }
}
