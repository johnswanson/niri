//! The Drawer: one global area at the left or right screen edge that holds windows kept out of
//! every workspace.
//!
//! The layout owns the Drawer beside its monitors. The Drawer is on the active output, slides in
//! and out over the edge of that output's working area, and lays out its windows as its own
//! scrolling strip of columns.

use std::cell::RefCell;
use std::rc::Rc;

use niri_config::layout::DefaultPresetSize;
use niri_config::{Color, CornerRadius, DrawerEdge, LayoutPart, PresetSize, Struts};
use niri_ipc::{SizeChange, WindowLayout};
use smithay::backend::renderer::element::utils::{
    CropRenderElement, Relocate, RelocateRenderElement,
};
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::desktop::Window;
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle, Size, Transform};

use super::insert_hint_element::{InsertHintElement, InsertHintRenderElement};
use super::monitor::InsertPosition;
use super::scrolling::{Column, ColumnWidth, ViewInset};
use super::shadow::Shadow;
use super::tile::Tile;
use super::workspace::{
    compute_working_area, Workspace, WorkspaceAddWindowTarget, WorkspaceRenderElement,
};
use super::{ActivateWindow, HitType, LayoutElement, Options, RemovedTile, RenderLayer};
use crate::animation::{Animation, Clock};
use crate::niri_render_elements;
use crate::render_helpers::background_effect::{self, BackgroundEffect, BackgroundEffectElement};
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::shadow::ShadowRenderElement;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};
use crate::render_helpers::xray::{Xray, XrayPos};
use crate::render_helpers::RenderCtx;
use crate::utils::transaction::Transaction;
use crate::utils::{output_size, round_logical_in_physical, ResizeEdge};
use crate::window::ResolvedWindowRules;

/// Thickness of the line that the closed Drawer draws while one of its windows is urgent.
const URGENT_LINE_WIDTH: f64 = 3.;

#[derive(Debug)]
pub struct Drawer<W: LayoutElement> {
    /// Lays out the Drawer's windows, in coordinates relative to the top-left corner of the
    /// Drawer.
    ///
    /// This `Workspace` is not a workspace of the layout: it is on no monitor, it has no name,
    /// and its id is never reported. The Drawer uses it for its scrolling and floating spaces
    /// and for the actions on them.
    space: Workspace<W>,
    /// Output that the Drawer is on: the active output, or `None` when there are no outputs.
    output: Option<Output>,
    /// Latest known scale of the Drawer's output.
    ///
    /// Like the other output properties below, preserved when all outputs are disconnected.
    scale: smithay::output::Scale,
    /// Latest known transform of the Drawer's output.
    transform: Transform,
    /// Latest known size of the Drawer's output.
    output_size: Size<f64, Logical>,
    /// Latest known working area of the Drawer's output.
    output_working_area: Rectangle<f64, Logical>,
    /// Whether the Drawer is open.
    ///
    /// The slide animation is controlled by `open_anim`.
    is_open: bool,
    /// Ongoing slide between closed (0) and open (1).
    open_anim: Option<Animation>,
    /// Buffer for the urgent line.
    urgent_line_buffer: SolidColorBuffer,
    /// The Drawer's panel: a rectangle of the configured color and opacity, of the size of the
    /// Drawer's area.
    panel_buffer: SolidColorBuffer,
    /// Effect drawn behind the panel.
    ///
    /// In a `RefCell` because drawing it updates its damage tracking.
    background_effect: RefCell<BackgroundEffect>,
    /// Shadow around the panel.
    shadow: Shadow,
    /// Where the interactively moved window would land in the Drawer if it were dropped now.
    ///
    /// The layout sets this before each `update_render_elements()`.
    pub(super) insert_hint: Option<DrawerInsertHint>,
    insert_hint_element: InsertHintElement,
    /// Location of the insert hint, relative to the top-left corner of the Drawer.
    insert_hint_render_loc: Option<Point<f64, Logical>>,
    /// Clock for driving animations.
    clock: Clock,
    /// Configurable properties of the layout as received from the layout.
    options: Rc<Options>,
}

#[derive(Debug)]
pub(super) struct DrawerInsertHint {
    pub position: InsertPosition,
    pub corner_radius: CornerRadius,
}

/// How the Drawer's panel is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Panel {
    /// Color of the panel.
    pub color: Color,
    /// Opacity that the color is drawn with, from 0 to 1.
    pub alpha: f32,
    /// Effect drawn behind the panel.
    ///
    /// `None` when the config sets no effect, and when the panel is opaque and so would hide it.
    pub background_effect: Option<niri_config::BackgroundEffect>,
}

niri_render_elements! {
    DrawerInnerRenderElement<R> => {
        Window = CropRenderElement<WorkspaceRenderElement<R>>,
        InsertHint = CropRenderElement<InsertHintRenderElement>,
        Panel = CropRenderElement<SolidColorRenderElement>,
        BackgroundEffect = CropRenderElement<BackgroundEffectElement>,
        Shadow = CropRenderElement<ShadowRenderElement>,
    }
}

pub type DrawerRenderElement<R> = RelocateRenderElement<DrawerInnerRenderElement<R>>;

/// What the open Drawer has under a point.
#[derive(Debug)]
pub enum DrawerHit<'a, W: LayoutElement> {
    /// A Drawer window. The hit position is in output coordinates.
    Window(&'a W, HitType),
    /// The Drawer's panel with no window on it.
    Panel,
}

impl<W: LayoutElement> Drawer<W> {
    pub fn new(clock: Clock, options: Rc<Options>) -> Self {
        let mut space = Workspace::new_no_outputs(clock.clone(), options.clone());
        space.update_layout_config(Some(Self::layout_config(&options.drawer)));

        // Until the first output connects, lay out for the same size as a workspace does.
        let output_size = space.view_size();

        let mut rv = Self {
            space,
            output: None,
            scale: smithay::output::Scale::Integer(1),
            transform: Transform::Normal,
            output_size,
            output_working_area: Rectangle::from_size(output_size),
            is_open: false,
            open_anim: None,
            urgent_line_buffer: SolidColorBuffer::default(),
            panel_buffer: SolidColorBuffer::new(output_size, Self::panel_color(&options.drawer)),
            background_effect: RefCell::new(BackgroundEffect::new()),
            shadow: Shadow::new(options.drawer.shadow),
            insert_hint: None,
            insert_hint_element: InsertHintElement::new(options.layout.insert_hint),
            insert_hint_render_loc: None,
            clock,
            options,
        };
        rv.update_background_effect();
        rv.update_space_geometry();
        rv
    }

    /// Layout config overrides for the Drawer's windows.
    ///
    /// The Drawer's spaces get their own options with these overrides, so a proportional column
    /// width is a proportion of the Drawer's width.
    fn layout_config(config: &niri_config::Drawer) -> LayoutPart {
        LayoutPart {
            default_column_width: Some(DefaultPresetSize(config.default_column_width)),
            // Struts keep workspace columns away from the screen edges; the Drawer has none.
            struts: Some(Struts::default()),
            ..Default::default()
        }
    }

    /// Returns the color of the panel with the opacity applied.
    ///
    /// The panel's buffer holds this color, so that a change of the opacity damages the panel.
    fn panel_color(config: &niri_config::Drawer) -> Color {
        config.background_color * config.opacity.clamp(0., 1.)
    }

    /// Returns how the Drawer's panel is drawn.
    pub fn panel(&self) -> Panel {
        let config = &self.options.drawer;
        let alpha = config.opacity.clamp(0., 1.);

        let is_opaque = config.background_color.a * alpha >= 1.;
        let background_effect = (!is_opaque && self.background_effect.borrow().is_visible())
            .then_some(config.background_effect);

        Panel {
            color: config.background_color,
            alpha,
            background_effect,
        }
    }

    fn update_background_effect(&mut self) {
        let background_effect = self.background_effect.get_mut();
        background_effect.update_config(self.options.blur, self.options.glass);
        background_effect.update_render_elements(
            CornerRadius::default(),
            self.options.drawer.background_effect,
            false,
        );
    }

    /// Returns the area that the open Drawer covers, in output coordinates.
    ///
    /// The area is inside the working area of the output, at the configured edge, and rounded to
    /// physical pixels.
    pub fn area(&self) -> Rectangle<f64, Logical> {
        let scale = self.scale.fractional_scale();
        let config = &self.options.drawer;
        let working_area = self.output_working_area;

        let left = round_logical_in_physical(scale, working_area.loc.x);
        let right = round_logical_in_physical(scale, working_area.loc.x + working_area.size.w);
        let top = round_logical_in_physical(scale, working_area.loc.y);
        let bottom = round_logical_in_physical(scale, working_area.loc.y + working_area.size.h);

        // Keep at least one physical pixel so that the Drawer's spaces have a size to work with.
        let min_size = 1. / scale;
        let max_width = f64::max(min_size, right - left);
        let height = f64::max(min_size, bottom - top);

        let width = round_logical_in_physical(scale, self.output_size.w * config.width);
        let width = width.clamp(min_size, max_width);

        let x = match config.edge {
            DrawerEdge::Left => left,
            DrawerEdge::Right => left + max_width - width,
        };

        Rectangle::new(Point::new(x, top), Size::new(width, height))
    }

    /// Returns the area that the open Drawer's panel covers, in output coordinates.
    ///
    /// The panel has the width of `area()` and the full height of the output, so it runs behind
    /// bars at the top and bottom edges. The Drawer's windows stay inside `area()`.
    pub fn panel_area(&self) -> Rectangle<f64, Logical> {
        let scale = self.scale.fractional_scale();
        let area = self.area();
        let height = f64::max(
            1. / scale,
            round_logical_in_physical(scale, self.output_size.h),
        );
        Rectangle::new(Point::new(area.loc.x, 0.), Size::new(area.size.w, height))
    }

    /// Returns `panel_area()` relative to the top-left corner of the open Drawer.
    fn panel_area_in_space(&self) -> Rectangle<f64, Logical> {
        let mut panel_area = self.panel_area();
        panel_area.loc -= self.area().loc;
        panel_area
    }

    /// Returns how far the Drawer has slid in: 0 when closed, 1 when open.
    fn open_progress(&self) -> f64 {
        match &self.open_anim {
            Some(anim) => anim.clamped_value().clamp(0., 1.),
            None if self.is_open => 1.,
            None => 0.,
        }
    }

    /// Returns where the Drawer's top-left corner is drawn now, in output coordinates.
    ///
    /// Differs from the location of `area()` while the Drawer slides.
    fn render_loc(&self) -> Point<f64, Logical> {
        let scale = self.scale.fractional_scale();
        let area = self.area();

        let hidden_width = (1. - self.open_progress()) * area.size.w;
        let hidden_width = round_logical_in_physical(scale, hidden_width);

        let mut loc = area.loc;
        match self.options.drawer.edge {
            DrawerEdge::Left => loc.x -= hidden_width,
            DrawerEdge::Right => loc.x += hidden_width,
        }
        loc
    }

    /// Returns the rectangle that the Drawer's windows are drawn in now, in output coordinates.
    ///
    /// The part of it outside `area()` is not drawn. The panel is taller: see `panel_area()`.
    /// Returns `None` when the Drawer is closed and has finished sliding out.
    pub fn render_area(&self) -> Option<Rectangle<f64, Logical>> {
        self.is_visible()
            .then(|| Rectangle::new(self.render_loc(), self.area().size))
    }

    /// Returns the part of the Drawer that is on screen now, in output coordinates.
    fn visible_area(&self) -> Option<Rectangle<f64, Logical>> {
        self.render_area()?.intersection(self.area())
    }

    /// Returns the part of the working area of the Drawer's output that the open Drawer covers.
    ///
    /// The view of each workspace on that output keeps its focused column out of this part.
    /// Follows `is_open()`, so it changes when a slide starts, not when it ends.
    pub(super) fn view_inset(&self) -> ViewInset {
        if !self.is_open {
            return ViewInset::default();
        }

        let width = self.area().size.w;
        match self.options.drawer.edge {
            DrawerEdge::Left => ViewInset {
                left: width,
                right: 0.,
            },
            DrawerEdge::Right => ViewInset {
                left: 0.,
                right: width,
            },
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Returns whether any part of the Drawer is drawn: it is open, or it is still sliding out.
    pub fn is_visible(&self) -> bool {
        self.is_open || self.open_anim.is_some()
    }

    /// Returns the output that the Drawer is on, whether the Drawer is visible or not.
    pub fn output(&self) -> Option<&Output> {
        self.output.as_ref()
    }

    /// Returns the output that draws the Drawer now.
    ///
    /// The Drawer's windows are on this output, and on no output when this is `None`.
    pub fn visible_output(&self) -> Option<&Output> {
        self.output.as_ref().filter(|_| self.is_visible())
    }

    /// Returns whether the Drawer draws its urgent line: it is closed, and one of its windows is
    /// urgent.
    ///
    /// The line goes away as soon as the Drawer starts to open, and comes back as soon as it
    /// starts to close.
    pub fn is_urgent_line_shown(&self) -> bool {
        !self.is_open && self.space.windows().any(|win| win.is_urgent())
    }

    /// Returns the rectangle of the urgent line, in output coordinates.
    ///
    /// The line runs along the outer edge of `area()`, over its full height.
    pub fn urgent_line_area(&self) -> Rectangle<f64, Logical> {
        let scale = self.scale.fractional_scale();
        let area = self.area();

        let width = round_logical_in_physical(scale, URGENT_LINE_WIDTH);
        let width = width.clamp(1. / scale, area.size.w);

        let x = match self.options.drawer.edge {
            DrawerEdge::Left => area.loc.x,
            DrawerEdge::Right => area.loc.x + area.size.w - width,
        };

        Rectangle::new(Point::new(x, area.loc.y), Size::new(width, area.size.h))
    }

    /// Returns the color of the urgent line: the urgent color of the border when the border is
    /// on, and of the focus ring otherwise.
    fn urgent_line_color(&self) -> niri_config::Color {
        let layout = &self.options.layout;
        if layout.border.off {
            layout.focus_ring.urgent_color
        } else {
            layout.border.urgent_color
        }
    }

    /// Renders the urgent line in output coordinates.
    ///
    /// Renders nothing when `is_urgent_line_shown()` is false.
    pub fn render_urgent_line(&self, push: &mut dyn FnMut(SolidColorRenderElement)) {
        if !self.is_urgent_line_shown() {
            return;
        }

        push(SolidColorRenderElement::from_buffer(
            &self.urgent_line_buffer,
            self.urgent_line_area().loc,
            1.,
            Kind::Unspecified,
        ));
    }

    pub fn toggle(&mut self) {
        let from = self.open_progress();
        self.is_open = !self.is_open;

        let (to, config) = if self.is_open {
            (1., self.options.animations.drawer_open.0)
        } else {
            (0., self.options.animations.drawer_close.0)
        };

        self.open_anim = Some(Animation::new(self.clock.clone(), from, to, 0., config));
    }

    pub(super) fn set_output(&mut self, output: Option<Output>) {
        if self.output == output {
            return;
        }

        if let Some(output) = self.output.take() {
            for win in self.space.windows() {
                win.output_leave(&output);
            }
        }

        self.output = output;

        if self.output.is_some() {
            self.update_output_size();

            for win in self.space.windows() {
                self.enter_output_for_window(win);
            }
        }
    }

    /// Reads the size, the working area, the scale and the transform again from the Drawer's
    /// output.
    pub(super) fn update_output_size(&mut self) {
        let Some(output) = &self.output else {
            return;
        };

        self.scale = output.current_scale();
        self.transform = output.current_transform();
        self.output_size = output_size(output);
        self.output_working_area = compute_working_area(output);

        self.update_space_geometry();
    }

    pub(super) fn update_config(&mut self, options: Rc<Options>) {
        self.options = options;
        self.space.update_config(self.options.clone());
        self.space
            .update_layout_config(Some(Self::layout_config(&self.options.drawer)));
        self.panel_buffer
            .set_color(Self::panel_color(&self.options.drawer));
        self.insert_hint_element
            .update_config(self.options.layout.insert_hint);
        self.shadow.update_config(self.options.drawer.shadow);
        self.update_background_effect();
        self.update_space_geometry();
    }

    /// Returns the area that the dialogs of the Drawer's windows are kept in and drawn in, in
    /// output coordinates: the working area of the output, rounded to physical pixels.
    ///
    /// A dialog may be wider than the Drawer, so it may extend over the workspace.
    fn dialog_area(&self) -> Rectangle<f64, Logical> {
        let scale = self.scale.fractional_scale();
        let working_area = self.output_working_area;

        let left = round_logical_in_physical(scale, working_area.loc.x);
        let right = round_logical_in_physical(scale, working_area.loc.x + working_area.size.w);
        let top = round_logical_in_physical(scale, working_area.loc.y);
        let bottom = round_logical_in_physical(scale, working_area.loc.y + working_area.size.h);

        let min_size = 1. / scale;
        Rectangle::new(
            Point::new(left, top),
            Size::new(
                f64::max(min_size, right - left),
                f64::max(min_size, bottom - top),
            ),
        )
    }

    /// Returns `dialog_area()` relative to the top-left corner of the open Drawer.
    fn dialog_area_in_space(&self) -> Rectangle<f64, Logical> {
        let mut area = self.dialog_area();
        area.loc -= self.area().loc;
        area
    }

    /// Gives the Drawer's spaces the size of the Drawer's area, and the panel the size of
    /// `panel_area()`.
    fn update_space_geometry(&mut self) {
        let size = self.area().size;
        self.panel_buffer.resize(self.panel_area().size);
        self.space
            .set_view_size(self.scale, self.transform, size, Rectangle::from_size(size));
        self.space
            .set_floating_area(Some(self.dialog_area_in_space()));
    }

    fn enter_output_for_window(&self, window: &W) {
        if let Some(output) = &self.output {
            window.set_preferred_scale_transform(self.scale, self.transform);
            window.output_enter(output);
        }
    }

    /// Adds a tile as a new column of the Drawer's default column width, and makes it the
    /// Drawer's active window.
    ///
    /// A tile that arrives truly fullscreen leaves fullscreen here, whoever the caller is: no
    /// Drawer window covers the output.
    pub(super) fn add_tile(&mut self, tile: Tile<W>) {
        let width = self.default_width_for(tile.window());
        self.add_tile_with(tile, |space, tile| {
            space.add_tile(
                tile,
                WorkspaceAddWindowTarget::Auto,
                ActivateWindow::Yes,
                width,
                false,
                false,
                None,
            );
        });
    }

    /// Adds a tile at the given position among the Drawer's columns, and makes it the Drawer's
    /// active window.
    ///
    /// `position` comes from `insert_position()`, with no change to the Drawer's columns in
    /// between. A new column gets `width`, or the Drawer's default column width when `width` is
    /// `None`.
    ///
    /// Like `add_tile()`, takes a truly fullscreen tile out of fullscreen.
    pub(super) fn insert_tile(
        &mut self,
        tile: Tile<W>,
        position: InsertPosition,
        width: Option<ColumnWidth>,
        is_full_width: bool,
    ) {
        let width = width.unwrap_or_else(|| self.default_width_for(tile.window()));
        self.add_tile_with(tile, |space, tile| match position {
            InsertPosition::InColumn(column_idx, tile_idx) => {
                space.add_tile_to_column(column_idx, Some(tile_idx), tile, true);
            }
            InsertPosition::NewColumn(_) | InsertPosition::Floating => {
                // Every window that is put into the Drawer is tiled.
                let target = match position {
                    InsertPosition::NewColumn(column_idx) => {
                        WorkspaceAddWindowTarget::NewColumnAt(column_idx)
                    }
                    _ => WorkspaceAddWindowTarget::Auto,
                };
                space.add_tile(
                    tile,
                    target,
                    ActivateWindow::Yes,
                    width,
                    is_full_width,
                    false,
                    None,
                );
            }
        });
    }

    /// Returns the width of a new column that holds the window: the Drawer's default column
    /// width.
    fn default_width_for(&self, window: &W) -> ColumnWidth {
        self.space.scrolling_width_for_moved_in(window, false)
    }

    fn add_tile_with(&mut self, tile: Tile<W>, add: impl FnOnce(&mut Workspace<W>, Tile<W>)) {
        self.enter_output_for_window(tile.window());

        let id = tile.window().id().clone();
        let is_fullscreen = tile.window().pending_sizing_mode().is_fullscreen();

        add(&mut self.space, tile);

        if is_fullscreen {
            self.space.set_fullscreen(&id, false);
        }
    }

    /// Adds a newly opened window to the Drawer.
    ///
    /// With no `next_to`, the window becomes a new column, even when it would open floating on
    /// a workspace. `activate` decides whether the window becomes the Drawer's active window; it
    /// never gives the Drawer focus.
    ///
    /// With `next_to`, a window of the Drawer, the new window opens as it does next to a window
    /// of a workspace. An `is_floating` one, such as a dialog, floats above the Drawer's columns,
    /// centered on `next_to`, and any other becomes the column after `next_to`. With
    /// `ActivateWindow::Smart`, it becomes the Drawer's active window only when `next_to` is.
    ///
    /// A window that was told to open fullscreen opens in windowed fullscreen.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_window(
        &mut self,
        mut window: W,
        next_to: Option<&W::Id>,
        activate: ActivateWindow,
        width: Option<PresetSize>,
        height: Option<SizeChange>,
        is_full_width: bool,
        is_floating: bool,
    ) {
        if window.pending_sizing_mode().is_fullscreen() {
            window.request_windowed_fullscreen(true);
        }

        let id = window.id().clone();
        let width = self.space.resolve_scrolling_width(&window, width);

        let (target, is_floating) = match next_to {
            Some(next_to) => (WorkspaceAddWindowTarget::NextTo(next_to), is_floating),
            None => (WorkspaceAddWindowTarget::Auto, false),
        };

        let tile = self.space.make_tile(window);
        self.enter_output_for_window(tile.window());

        self.space.add_tile(
            tile,
            target,
            activate,
            width,
            is_full_width,
            is_floating,
            None,
        );

        if !self.space.is_floating(&id) {
            if let Some(change) = height {
                self.space.set_window_height(Some(&id), change);
            }
        }
    }

    /// Returns the width that a new Drawer window opens with: as a column, or floating as a
    /// dialog of a Drawer window when `is_floating` is true.
    ///
    /// `default_width` is the window's `default-column-width` rule, if any.
    pub fn resolve_default_width(
        &self,
        default_width: Option<Option<PresetSize>>,
        is_floating: bool,
    ) -> Option<PresetSize> {
        self.space.resolve_default_width(default_width, is_floating)
    }

    /// Returns the height that a new Drawer window opens with: as a column, or floating as a
    /// dialog of a Drawer window when `is_floating` is true.
    ///
    /// `default_height` is the window's `default-window-height` rule, if any.
    pub fn resolve_default_height(
        &self,
        default_height: Option<Option<PresetSize>>,
        is_floating: bool,
    ) -> Option<PresetSize> {
        self.space
            .resolve_default_height(default_height, is_floating)
    }

    /// Sets the size, the bounds and the scale for the initial configure of a window that will
    /// open in the Drawer: as a column, or floating as a dialog of a Drawer window when
    /// `is_floating` is true.
    pub fn configure_new_window(
        &self,
        window: &Window,
        width: Option<PresetSize>,
        height: Option<PresetSize>,
        is_floating: bool,
        rules: &ResolvedWindowRules,
    ) {
        self.space
            .configure_new_window(window, width, height, is_floating, rules);
    }

    /// Puts a Drawer window in or out of fullscreen.
    ///
    /// Fullscreen in the Drawer is windowed fullscreen: the window is told that it is
    /// fullscreen, and it stays a tile of its column.
    pub(super) fn set_fullscreen(&mut self, id: &W::Id, is_fullscreen: bool) {
        if is_fullscreen {
            if let Some(window) = self.space.windows_mut().find(|win| win.id() == id) {
                window.request_windowed_fullscreen(true);
            }
        } else {
            self.space.set_fullscreen(id, false);
        }
    }

    /// Toggles windowed fullscreen on a Drawer window.
    pub(super) fn toggle_fullscreen(&mut self, id: &W::Id) {
        if let Some(window) = self.space.windows_mut().find(|win| win.id() == id) {
            window.request_windowed_fullscreen(!window.is_pending_windowed_fullscreen());
        }
    }

    pub(super) fn remove_tile(&mut self, id: &W::Id, transaction: Transaction) -> RemovedTile<W> {
        let removed = self.space.remove_tile(id, transaction);

        if let Some(output) = &self.output {
            removed.tile.window().output_leave(output);
        }

        removed
    }

    /// Removes and returns the active column, or `None` when the Drawer has no columns.
    pub(super) fn remove_active_column(&mut self) -> Option<Column<W>> {
        let column = self.space.remove_active_column()?;

        if let Some(output) = &self.output {
            for (tile, _) in column.tiles() {
                tile.window().output_leave(output);
            }
        }

        Some(column)
    }

    pub(super) fn space(&self) -> &Workspace<W> {
        &self.space
    }

    pub(super) fn space_mut(&mut self) -> &mut Workspace<W> {
        &mut self.space
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> + '_ {
        self.space.windows()
    }

    pub fn windows_mut(&mut self) -> impl Iterator<Item = &mut W> + '_ {
        self.space.windows_mut()
    }

    pub fn has_window(&self, window: &W::Id) -> bool {
        self.space.has_window(window)
    }

    /// Returns the window that the Drawer's own navigation is on.
    ///
    /// This window has keyboard focus only while the Drawer is the focus target.
    pub fn active_window(&self) -> Option<&W> {
        self.space.active_window()
    }

    /// Returns the rectangle of the Drawer's active window in the open Drawer, in output
    /// coordinates.
    pub fn active_window_visual_rectangle(&self) -> Option<Rectangle<f64, Logical>> {
        let mut rect = self.space.active_window_visual_rectangle()?;
        rect.loc += self.area().loc;
        Some(rect)
    }

    pub fn find_wl_surface(&self, wl_surface: &WlSurface) -> Option<&W> {
        self.space.find_wl_surface(wl_surface)
    }

    pub fn find_wl_surface_mut(&mut self, wl_surface: &WlSurface) -> Option<&mut W> {
        self.space.find_wl_surface_mut(wl_surface)
    }

    pub fn tiles_with_ipc_layouts(&self) -> impl Iterator<Item = (&Tile<W>, WindowLayout)> {
        self.space.tiles_with_ipc_layouts()
    }

    pub(super) fn store_unmap_snapshot_if_empty(
        &mut self,
        renderer: &mut GlesRenderer,
        xray: Option<&mut Xray>,
        xray_has_blocked_out_layers: bool,
        window: &W::Id,
    ) {
        let xray_pos = XrayPos::new(self.render_loc(), 1.);
        self.space.store_unmap_snapshot_if_empty(
            renderer,
            xray,
            xray_has_blocked_out_layers,
            xray_pos,
            window,
        );
    }

    pub(super) fn advance_animations(&mut self) {
        if self.open_anim.as_ref().is_some_and(|anim| anim.is_done()) {
            self.open_anim = None;
        }

        self.space.advance_animations();
    }

    pub(super) fn are_animations_ongoing(&self) -> bool {
        self.open_anim.is_some() || self.space.are_animations_ongoing()
    }

    pub(super) fn update_render_elements(&mut self, is_active: bool) {
        self.urgent_line_buffer
            .update(self.urgent_line_area().size, self.urgent_line_color());

        self.shadow.update_render_elements(
            self.panel_buffer.size(),
            is_active,
            CornerRadius::default(),
            self.scale.fractional_scale(),
            // The closed Drawer is just past the edge of its area, where its shadow would reach
            // back in. Fading the shadow with the slide keeps it from appearing at once.
            self.open_progress() as f32,
        );

        self.space
            .update_render_elements(is_active, RenderLayer::MovingBetweenWorkspaces);
        self.space
            .update_render_elements(is_active, RenderLayer::Normal);

        self.insert_hint_render_loc = None;
        if let Some(hint) = &self.insert_hint {
            if let Some(mut area) = self.space.insert_hint_area(hint.position) {
                let scale = self.scale.fractional_scale();
                let view_size = self.space.view_size();

                // Make sure the hint is at least partially visible.
                if matches!(hint.position, InsertPosition::NewColumn(_)) {
                    area.loc.x = area.loc.x.max(-area.size.w / 2.);
                    area.loc.x = area.loc.x.min(view_size.w - area.size.w / 2.);
                }

                // Round to physical pixels.
                area = area.to_physical_precise_round(scale).to_logical(scale);

                let view_rect = Rectangle::new(area.loc.upscale(-1.), view_size);
                self.insert_hint_element.update_render_elements(
                    area.size,
                    view_rect,
                    hint.corner_radius,
                    scale,
                );
                self.insert_hint_render_loc = Some(area.loc);
            }
        }
    }

    pub(super) fn update_shaders(&mut self) {
        self.space.update_shaders();
        self.insert_hint_element.update_shaders();
        self.shadow.update_shaders();
    }

    pub(super) fn refresh(&mut self, is_active: bool, is_focused: bool) {
        self.space.refresh(is_active, is_focused);
    }

    /// Renders the Drawer in output coordinates: its windows, then its panel behind them, then
    /// the shadow of the panel.
    ///
    /// Renders nothing when the Drawer is not visible.
    pub fn render<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        focus_ring: bool,
        push: &mut dyn FnMut(DrawerRenderElement<R>),
    ) {
        if !self.is_visible() {
            return;
        }

        let scale = self.scale.fractional_scale();
        let area = self.area();
        let loc = self.render_loc();

        // Crop to the Drawer's area horizontally. This hides the columns that are scrolled out
        // of the Drawer, and the part of the Drawer that has not slid in yet.
        //
        // The crop is infinite vertically for the same reason as in
        // Monitor::render_workspaces().
        let crop_x = ((area.loc.x - loc.x) * scale).round() as i32;
        let crop_width = (area.size.w * scale).round() as i32;
        let crop_bounds = Rectangle::new(
            Point::from((crop_x, -i32::MAX / 2)),
            Size::from((crop_width, i32::MAX)),
        );
        let relocate = loc.to_physical_precise_round(scale);

        // A dialog may extend out of the Drawer's area over the workspace: crop it to the area
        // that dialogs are kept in. While the Drawer slides, this hides the part of the dialog
        // that has passed the outer edge of the Drawer's area.
        let dialog_area = self.dialog_area();
        let dialog_crop_x = ((dialog_area.loc.x - loc.x) * scale).round() as i32;
        let dialog_crop_width = (dialog_area.size.w * scale).round() as i32;
        let dialog_crop_bounds = Rectangle::new(
            Point::from((dialog_crop_x, -i32::MAX / 2)),
            Size::from((dialog_crop_width, i32::MAX)),
        );

        macro_rules! push {
            () => {
                push!(crop_bounds)
            };
            ($crop_bounds:expr) => {{
                &mut |elem| {
                    if let Some(elem) = CropRenderElement::from_element(elem, scale, $crop_bounds) {
                        let elem = DrawerInnerRenderElement::from(elem);
                        push(RelocateRenderElement::from_element(
                            elem,
                            relocate,
                            Relocate::Relative,
                        ));
                    }
                }
            }};
        }

        let xray_pos = XrayPos::new(loc, 1.);

        // The Drawer's floating layer goes here, above the Drawer's columns. The floating
        // windows of the workspace are above it: see DrawerPlace::BelowFloating. hit() matches
        // this order.
        for layer in [RenderLayer::MovingBetweenWorkspaces, RenderLayer::Normal] {
            self.space.render_floating(
                ctx.r(),
                xray_pos,
                focus_ring,
                layer,
                push!(dialog_crop_bounds),
            );
        }
        // As on a workspace, the insert hint goes between the floating and the tiled windows.
        if let Some(loc) = self.insert_hint_render_loc {
            if !self.options.layout.insert_hint.off {
                self.insert_hint_element.render(ctx.renderer, loc, push!());
            }
        }

        for layer in [RenderLayer::MovingBetweenWorkspaces, RenderLayer::Normal] {
            self.space
                .render_scrolling(ctx.r(), xray_pos, focus_ring, layer, push!());
        }

        let panel_area = self.panel_area_in_space();
        let elem = SolidColorRenderElement::from_buffer(
            &self.panel_buffer,
            panel_area.loc,
            1.,
            Kind::Unspecified,
        );
        push!()(elem);

        // The effect goes below the panel, and shows through it. Workspace columns pass under
        // the Drawer, so without xray the effect shows the windows beneath.
        if let Some(effect) = self.panel().background_effect {
            background_effect::render_for_panel(
                &mut self.background_effect.borrow_mut(),
                ctx.as_gles(),
                None,
                panel_area,
                scale,
                self.options.blur,
                self.options.glass,
                CornerRadius::default(),
                effect,
                // The xray position is that of the effect's rectangle, which starts above the
                // Drawer's top-left corner when a bar is on the top edge.
                xray_pos.offset(panel_area.loc),
                push!(),
            );
        }

        // The shadow lies beside the panel, outside the Drawer's area, so it gets the wider crop
        // of the dialogs.
        self.shadow
            .render(ctx.renderer, panel_area.loc, push!(dialog_crop_bounds));
    }

    /// Returns what the Drawer has under the point, given in output coordinates.
    ///
    /// Returns `None` when neither the Drawer nor a dialog of one of its windows covers the
    /// point.
    pub fn hit(&self, pos_within_output: Point<f64, Logical>) -> Option<DrawerHit<'_, W>> {
        let visible_area = self.visible_area()?;

        let loc = self.render_loc();
        let pos = pos_within_output - loc;
        let window =
            |(window, hit): (_, HitType)| DrawerHit::Window(window, hit.offset_win_pos(loc));

        // The Drawer's floating layer first, then its columns, as render() draws them. A dialog
        // takes the pointer beside the Drawer's area too.
        if self.dialog_area().contains(pos_within_output) {
            if let Some(hit) = self.space.floating_window_under(pos) {
                return Some(window(hit));
            }
        }

        if !visible_area.contains(pos_within_output) {
            return None;
        }

        let hit = self.space.scrolling_window_under(pos).map(window);
        Some(hit.unwrap_or(DrawerHit::Panel))
    }

    /// Returns the edges that a resize from the point, given in output coordinates, moves:
    /// those of the Drawer window that `hit()` finds there.
    pub(super) fn resize_edges_under(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<ResizeEdge> {
        self.space
            .resize_edges_under(pos_within_output - self.render_loc())
    }

    /// Returns where a tiled window dropped at the point, given in output coordinates, would
    /// go among the Drawer's columns.
    ///
    /// Returns `None` when the Drawer takes no drop at the point: it is closed or closing, or
    /// the part of it that is on screen does not cover the point.
    pub(super) fn insert_position(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<InsertPosition> {
        if !self.is_open || !self.visible_area()?.contains(pos_within_output) {
            return None;
        }

        let pos = pos_within_output - self.render_loc();
        Some(self.space.scrolling_insert_position(pos))
    }

    /// Returns the rectangle of the insert hint as of the last `update_render_elements()`, in
    /// output coordinates.
    #[cfg(test)]
    pub fn insert_hint_area(&self) -> Option<Rectangle<f64, Logical>> {
        let loc = self.insert_hint_render_loc?;
        let hint = self.insert_hint.as_ref()?;
        let area = self.space.insert_hint_area(hint.position)?;
        Some(Rectangle::new(self.render_loc() + loc, area.size))
    }

    /// Returns where the tile of a Drawer window is drawn now, in output coordinates.
    pub(super) fn tile_render_location(&self, window: &W::Id) -> Option<Point<f64, Logical>> {
        let loc = self.render_loc();
        self.space
            .tiles_with_render_positions()
            .find(|(tile, _, _)| tile.window().id() == window)
            .map(|(_, tile_offset, _)| loc + tile_offset)
    }

    /// Starts the move animation of a Drawer window's tile from the given location, in output
    /// coordinates, to the tile's place in the Drawer.
    pub(super) fn animate_tile_move_from(
        &mut self,
        window: &W::Id,
        from_within_output: Point<f64, Logical>,
    ) {
        let loc = self.render_loc();
        let tile = self
            .space
            .tiles_with_render_positions_mut(false)
            .find(|(tile, _)| tile.window().id() == window);
        if let Some((tile, tile_offset)) = tile {
            tile.animate_move_from(from_within_output - (loc + tile_offset));
        }
    }

    /// Returns whether the point, given in output coordinates, is at the screen edge that the
    /// Drawer slides in from: within the `trigger-width` of `dnd-edge-view-scroll` of the outer
    /// edge of the Drawer's area, or beyond that edge.
    ///
    /// Returns `false` everywhere when the trigger width is zero.
    pub(super) fn is_at_screen_edge(&self, pos_within_output: Point<f64, Logical>) -> bool {
        let area = self.area();

        let trigger_width = self.options.gestures.dnd_edge_view_scroll.trigger_width;
        let trigger_width = trigger_width.clamp(0., area.size.w);
        if trigger_width < 0.01 {
            return false;
        }

        let x = pos_within_output.x;
        match self.options.drawer.edge {
            DrawerEdge::Left => x < area.loc.x + trigger_width,
            DrawerEdge::Right => area.loc.x + area.size.w - trigger_width <= x,
        }
    }

    /// Scrolls the Drawer's columns while a dragged window is held near the left or the right
    /// edge of the Drawer. `pos_within_output` is the pointer position.
    ///
    /// Returns whether the columns scrolled.
    pub(super) fn dnd_scroll_gesture_scroll(
        &mut self,
        pos_within_output: Point<f64, Logical>,
    ) -> bool {
        let pos = pos_within_output - self.render_loc();
        self.space.dnd_scroll_gesture_scroll(pos, 1.)
    }

    /// Sets the working area of the Drawer's output, for a Drawer that is on no output.
    #[cfg(test)]
    pub(super) fn set_output_working_area(&mut self, working_area: Rectangle<f64, Logical>) {
        assert!(self.output.is_none());
        self.output_working_area = working_area;
        self.update_space_geometry();
    }

    #[cfg(test)]
    pub(super) fn verify_invariants(
        &self,
        layout_clock: &Clock,
        layout_options: &Rc<Options>,
        move_win_id: Option<&W::Id>,
    ) {
        assert_eq!(&self.clock, layout_clock);
        assert!(
            Rc::ptr_eq(&self.options, layout_options),
            "Drawer options must be synchronized with layout"
        );
        assert!(
            Rc::ptr_eq(&self.space.base_options, layout_options),
            "base options of the Drawer's spaces must be synchronized with layout"
        );
        assert_eq!(self.clock, self.space.clock);
        assert_eq!(
            self.space.layout_config(),
            Some(&Self::layout_config(&self.options.drawer)),
            "the Drawer's spaces must keep the Drawer's layout overrides"
        );

        assert!(
            self.space.background_image().is_none(),
            "the Drawer's spaces must have no workspace background image"
        );

        if let Some(output) = &self.output {
            assert_eq!(
                self.scale.fractional_scale(),
                output.current_scale().fractional_scale()
            );
            assert_eq!(
                self.scale.integer_scale(),
                output.current_scale().integer_scale()
            );
            assert_eq!(self.transform, output.current_transform());
            assert_eq!(self.output_size, output_size(output));
            assert_eq!(self.output_working_area, compute_working_area(output));
        }

        let area = self.area();
        assert!(area.size.w > 0.);
        assert!(area.size.h > 0.);
        assert_eq!(
            self.space.scale().fractional_scale(),
            self.scale.fractional_scale(),
            "the Drawer's spaces must use the scale of the Drawer's output"
        );
        assert_eq!(
            self.space.view_size(),
            area.size,
            "the Drawer's spaces must have the size of the Drawer's area"
        );
        assert_eq!(self.space.working_area(), Rectangle::from_size(area.size));
        assert_eq!(
            self.space.floating().working_area(),
            self.dialog_area_in_space(),
            "the dialogs of the Drawer's windows must be kept in the working area of the output"
        );
        assert_eq!(
            self.space.options.layout.default_column_width,
            self.options.drawer.default_column_width,
            "the Drawer's spaces must use the Drawer's default column width"
        );

        assert_eq!(
            self.panel_buffer.size(),
            self.panel_area().size,
            "the Drawer's panel must have the width of the Drawer's area and the height of the output"
        );
        assert_eq!(
            self.panel_buffer.color(),
            smithay::backend::renderer::Color32F::from(Self::panel_color(&self.options.drawer)),
            "the Drawer's panel must have the configured color and opacity"
        );

        if let Some(anim) = &self.open_anim {
            let to = if self.is_open { 1. } else { 0. };
            assert_eq!(anim.to(), to, "the slide must end at the Drawer's state");
        }

        assert!(
            self.space.scrolling().view_inset().is_zero(),
            "the Drawer does not narrow the view of its own spaces"
        );

        assert!(self.space.name().is_none());
        assert!(self.space.current_output().is_none());

        self.space.verify_invariants(move_win_id);
    }
}
