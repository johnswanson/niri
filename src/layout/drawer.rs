//! The Drawer: one global area at the left or right screen edge that holds windows kept out of
//! every workspace.
//!
//! The layout owns the Drawer beside its monitors. The Drawer is on the active output, slides in
//! and out over the edge of that output's working area, and lays out its windows as its own
//! scrolling strip of columns.

use std::rc::Rc;

use niri_config::layout::DefaultPresetSize;
use niri_config::{DrawerEdge, LayoutPart, PresetSize, Struts};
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

use super::scrolling::{ColumnWidth, ViewInset};
use super::tile::Tile;
use super::workspace::{
    compute_working_area, Workspace, WorkspaceAddWindowTarget, WorkspaceBackgroundRenderElement,
    WorkspaceRenderElement,
};
use super::{ActivateWindow, HitType, LayoutElement, Options, RemovedTile, RenderLayer};
use crate::animation::{Animation, Clock};
use crate::niri_render_elements;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};
use crate::render_helpers::xray::{Xray, XrayPos};
use crate::render_helpers::RenderCtx;
use crate::utils::transaction::Transaction;
use crate::utils::{output_size, round_logical_in_physical};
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
    /// Clock for driving animations.
    clock: Clock,
    /// Configurable properties of the layout as received from the layout.
    options: Rc<Options>,
}

niri_render_elements! {
    DrawerInnerRenderElement<R> => {
        Window = CropRenderElement<WorkspaceRenderElement<R>>,
        Background = CropRenderElement<WorkspaceBackgroundRenderElement>,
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
        space.update_layout_config(Some(Self::layout_config()));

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
            clock,
            options,
        };
        rv.update_space_geometry();
        rv
    }

    /// Layout config overrides for the Drawer's windows.
    fn layout_config() -> LayoutPart {
        LayoutPart {
            // Each column takes the full width of the Drawer.
            default_column_width: Some(DefaultPresetSize(Some(PresetSize::Proportion(1.)))),
            // Struts keep workspace columns away from the screen edges; the Drawer has none.
            struts: Some(Struts::default()),
            background_color: Some(niri_config::drawer::DEFAULT_BACKGROUND_COLOR),
            ..Default::default()
        }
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

    /// Returns the rectangle that the Drawer is drawn at now, in output coordinates.
    ///
    /// The part of it outside `area()` is not drawn. Returns `None` when the Drawer is closed
    /// and has finished sliding out.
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
        self.update_space_geometry();
    }

    /// Gives the Drawer's spaces the size of the Drawer's area.
    fn update_space_geometry(&mut self) {
        let size = self.area().size;
        self.space
            .set_view_size(self.scale, self.transform, size, Rectangle::from_size(size));
    }

    fn enter_output_for_window(&self, window: &W) {
        if let Some(output) = &self.output {
            window.set_preferred_scale_transform(self.scale, self.transform);
            window.output_enter(output);
        }
    }

    /// Adds a tile as a new column of the full width of the Drawer, and makes it the Drawer's
    /// active window.
    ///
    /// A tile that arrives truly fullscreen leaves fullscreen here, whoever the caller is: no
    /// Drawer window covers the output.
    pub(super) fn add_tile(&mut self, tile: Tile<W>) {
        self.enter_output_for_window(tile.window());

        let id = tile.window().id().clone();
        let is_fullscreen = tile.window().pending_sizing_mode().is_fullscreen();

        self.space.add_tile(
            tile,
            WorkspaceAddWindowTarget::Auto,
            ActivateWindow::Yes,
            ColumnWidth::Proportion(1.),
            false,
            false,
            None,
        );

        if is_fullscreen {
            self.space.set_fullscreen(&id, false);
        }
    }

    /// Adds a newly opened window as a new column of the Drawer.
    ///
    /// The window is tiled even when it would open floating on a workspace. `activate` decides
    /// whether the window becomes the Drawer's active window; it never gives the Drawer focus.
    ///
    /// A window that was told to open fullscreen opens in windowed fullscreen.
    pub(super) fn add_window(
        &mut self,
        mut window: W,
        activate: ActivateWindow,
        width: Option<PresetSize>,
        height: Option<SizeChange>,
        is_full_width: bool,
    ) {
        if window.pending_sizing_mode().is_fullscreen() {
            window.request_windowed_fullscreen(true);
        }

        let id = window.id().clone();
        let width = self.space.resolve_scrolling_width(&window, width);

        let tile = self.space.make_tile(window);
        self.enter_output_for_window(tile.window());

        self.space.add_tile(
            tile,
            WorkspaceAddWindowTarget::Auto,
            activate,
            width,
            is_full_width,
            false,
            None,
        );

        if let Some(change) = height {
            self.space.set_window_height(Some(&id), change);
        }
    }

    /// Returns the width that a new Drawer window opens with.
    ///
    /// `default_width` is the window's `default-column-width` rule, if any.
    pub fn resolve_default_width(
        &self,
        default_width: Option<Option<PresetSize>>,
    ) -> Option<PresetSize> {
        self.space.resolve_default_width(default_width, false)
    }

    /// Returns the height that a new Drawer window opens with.
    ///
    /// `default_height` is the window's `default-window-height` rule, if any.
    pub fn resolve_default_height(
        &self,
        default_height: Option<Option<PresetSize>>,
    ) -> Option<PresetSize> {
        self.space.resolve_default_height(default_height, false)
    }

    /// Sets the size, the bounds and the scale for the initial configure of a window that will
    /// open in the Drawer.
    pub fn configure_new_window(
        &self,
        window: &Window,
        width: Option<PresetSize>,
        height: Option<PresetSize>,
        rules: &ResolvedWindowRules,
    ) {
        self.space
            .configure_new_window(window, width, height, false, rules);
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

        self.space
            .update_render_elements(is_active, RenderLayer::MovingBetweenWorkspaces);
        self.space
            .update_render_elements(is_active, RenderLayer::Normal);
    }

    pub(super) fn update_shaders(&mut self) {
        self.space.update_shaders();
    }

    pub(super) fn refresh(&mut self, is_active: bool, is_focused: bool) {
        self.space.refresh(is_active, is_focused);
    }

    /// Renders the Drawer in output coordinates: its windows, then its panel behind them.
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

        macro_rules! push {
            () => {{
                &mut |elem| {
                    if let Some(elem) = CropRenderElement::from_element(elem, scale, crop_bounds) {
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

        for layer in [RenderLayer::MovingBetweenWorkspaces, RenderLayer::Normal] {
            self.space
                .render_floating(ctx.r(), xray_pos, focus_ring, layer, push!());
        }
        for layer in [RenderLayer::MovingBetweenWorkspaces, RenderLayer::Normal] {
            self.space
                .render_scrolling(ctx.r(), xray_pos, focus_ring, layer, push!());
        }

        // The Drawer's space is on no output, so it has no background image, only its color.
        self.space.render_background(ctx.renderer, push!());
    }

    /// Returns what the Drawer has under the point, given in output coordinates.
    ///
    /// Returns `None` when the Drawer does not cover the point.
    pub fn hit(&self, pos_within_output: Point<f64, Logical>) -> Option<DrawerHit<'_, W>> {
        if !self.visible_area()?.contains(pos_within_output) {
            return None;
        }

        let loc = self.render_loc();
        let hit = match self.space.window_under(pos_within_output - loc) {
            Some((window, hit)) => DrawerHit::Window(window, hit.offset_win_pos(loc)),
            None => DrawerHit::Panel,
        };
        Some(hit)
    }

    /// Sets the working area of the Drawer's output, for a Drawer that is on no output.
    #[cfg(test)]
    pub(super) fn set_output_working_area(&mut self, working_area: Rectangle<f64, Logical>) {
        assert!(self.output.is_none());
        self.output_working_area = working_area;
        self.update_space_geometry();
    }

    #[cfg(test)]
    pub(super) fn verify_invariants(&self, layout_clock: &Clock, layout_options: &Rc<Options>) {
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
            Some(&Self::layout_config()),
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

        self.space.verify_invariants(None);
    }
}
