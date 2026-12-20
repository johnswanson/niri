//! Window layout logic.
//!
//! Niri implements scrollable tiling with dynamic workspaces. The scrollable tiling is mostly
//! orthogonal to any particular workspace system, though outputs living in separate coordinate
//! spaces suggest per-output workspaces.
//!
//! I chose a dynamic workspace system because I think it works very well. In particular, it works
//! naturally across outputs getting added and removed, since workspaces can move between outputs
//! as necessary.
//!
//! In the layout, one output (the first one to be added) is designated as *primary*. This is where
//! workspaces from disconnected outputs will move. Currently, the primary output has no other
//! distinction from other outputs.
//!
//! Where possible, niri tries to follow these principles with regards to outputs:
//!
//! 1. Disconnecting and reconnecting the same output must not change the layout.
//!    * This includes both secondary outputs and the primary output.
//! 2. Connecting an output must not change the layout for any workspaces that were never on that
//!    output.
//!
//! Therefore, we implement the following logic: every workspace keeps track of its ordered
//! original output candidates. When an output disconnects, its workspaces move to the first
//! connected candidate or the (potentially new) primary output. When a higher-priority candidate
//! connects, matching workspaces move to it.
//!
//! In order to avoid surprising behavior, if the user creates or moves any new windows onto a
//! workspace, it forgets its original output, and its current output becomes its original output.
//! Imagine a scenario: the user works with a laptop and a monitor at home, then takes their laptop
//! with them, disconnecting the monitor, and keeps working as normal, using the second monitor's
//! workspace just like any other. Then they come back, reconnect the second monitor, and now we
//! don't want an unassuming workspace to end up on it.

use std::collections::HashMap;
use std::mem;
use std::rc::Rc;
use std::time::Duration;

use monitor::{InsertHint, InsertPosition, InsertWorkspace, MonitorAddWindowTarget};
use niri_config::utils::MergeWith as _;
use niri_config::{
    Config, CornerRadius, LayoutPart, PresetSize, Workspace as WorkspaceConfig, WorkspaceReference,
};
use niri_ipc::{ColumnDisplay, PositionChange, SizeChange, WindowLayout};
use scrolling::{Column, ColumnWidth, ViewInset};
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::utils::RescaleRenderElement;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::output::{self, Output};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle, Scale, Serial, Size, Transform};
use tile::{Tile, TileRenderElement};
use workspace::{WorkspaceAddWindowTarget, WorkspaceId};

use self::drawer::{Drawer, DrawerHit, DrawerInsertHint, DrawerRenderElement};
use self::holder::{FocusTarget, HolderLocation, HolderMut, HolderRef};
pub use self::monitor::MonitorRenderElement;
use self::monitor::{Monitor, WorkspaceSwitch};
use self::urgency::Urgency;
use self::workspace::{OutputId, Workspace};
use crate::animation::{Animation, Clock};
use crate::input::swipe_tracker::SwipeTracker;
use crate::layout::scrolling::ScrollDirection;
use crate::niri_render_elements;
use crate::render_helpers::background_effect::BackgroundEffectElement;
use crate::render_helpers::background_image::BackgroundImage;
use crate::render_helpers::offscreen::OffscreenData;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::snapshot::RenderSnapshot;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};
use crate::render_helpers::texture::TextureBuffer;
use crate::render_helpers::xray::{Xray, XrayPos};
use crate::render_helpers::{BakedBuffer, RenderCtx};
use crate::rubber_band::RubberBand;
use crate::scene::reader::Viewpoint;
use crate::utils::transaction::{Transaction, TransactionBlocker};
use crate::utils::{
    ensure_min_max_size_maybe_zero, output_matches_name, output_size,
    round_logical_in_physical_max1, ResizeEdge,
};
use crate::window::ResolvedWindowRules;

pub mod closing_window;
pub mod drawer;
pub mod floating;
pub mod focus_ring;
pub mod holder;
pub mod insert_hint_element;
pub mod monitor;
pub mod opening_window;
pub mod scrolling;
pub mod shadow;
pub mod tab_indicator;
pub mod tile;
pub mod urgency;
pub mod workspace;

#[cfg(test)]
mod tests;

/// Size changes up to this many pixels don't animate.
pub const RESIZE_ANIMATION_THRESHOLD: f64 = 10.;

/// Pointer needs to move this far to pull a window from the layout.
const INTERACTIVE_MOVE_START_THRESHOLD: f64 = 256. * 256.;

/// Opacity of interactively moved tiles targeting the scrolling layout.
const INTERACTIVE_MOVE_ALPHA: f64 = 0.75;

/// Amount of touchpad movement to toggle the overview.
const OVERVIEW_GESTURE_MOVEMENT: f64 = 300.;

const OVERVIEW_GESTURE_RUBBER_BAND: RubberBand = RubberBand {
    stiffness: 0.5,
    limit: 0.05,
};

/// Size-relative units.
pub struct SizeFrac;

niri_render_elements! {
    LayoutElementRenderElement<R> => {
        Wayland = WaylandSurfaceRenderElement<R>,
        SolidColor = SolidColorRenderElement,
        BackgroundEffect = BackgroundEffectElement,
    }
}

pub type LayoutElementRenderSnapshot =
    RenderSnapshot<BakedBuffer<TextureBuffer<GlesTexture>>, BakedBuffer<SolidColorBuffer>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizingMode {
    Normal,
    Maximized,
    Fullscreen,
}

pub trait LayoutElement {
    /// Type that can be used as a unique ID of this element.
    type Id: PartialEq + std::fmt::Debug + Clone;

    /// Unique ID of this element.
    fn id(&self) -> &Self::Id;

    /// Updates the config for the element.
    fn update_config(&mut self, blur_config: niri_config::Blur) {
        let _ = blur_config;
    }

    /// Visual size of the element.
    ///
    /// This is what the user would consider the size, i.e. excluding CSD shadows and whatnot.
    /// Corresponds to the Wayland window geometry size.
    fn size(&self) -> Size<i32, Logical>;

    /// Returns the location of the element's buffer relative to the element's visual geometry.
    ///
    /// I.e. if the element has CSD shadows, its buffer location will have negative coordinates.
    fn buf_loc(&self) -> Point<i32, Logical>;

    /// Checks whether a point is in the element's input region.
    ///
    /// The point is relative to the element's visual geometry.
    fn is_in_input_region(&self, point: Point<f64, Logical>) -> bool;

    /// Renders the element at the given visual location.
    ///
    /// The element should be rendered in such a way that its visual geometry ends up at the given
    /// location.
    fn render<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        location: Point<f64, Logical>,
        scale: Scale<f64>,
        alpha: f32,
        xray_pos: XrayPos,
        push: &mut dyn FnMut(LayoutElementRenderElement<R>),
    ) {
        self.render_popups(ctx.r(), location, scale, alpha, xray_pos, push);
        self.render_normal(ctx.r(), location, scale, alpha, push);
    }

    /// Renders the non-popup parts of the element.
    fn render_normal<R: NiriRenderer>(
        &self,
        ctx: RenderCtx<R>,
        location: Point<f64, Logical>,
        scale: Scale<f64>,
        alpha: f32,
        push: &mut dyn FnMut(LayoutElementRenderElement<R>),
    ) {
        let _ = (ctx, location, scale, alpha, push);
    }

    /// Renders the popups of the element.
    fn render_popups<R: NiriRenderer>(
        &self,
        ctx: RenderCtx<R>,
        location: Point<f64, Logical>,
        scale: Scale<f64>,
        alpha: f32,
        xray_pos: XrayPos,
        push: &mut dyn FnMut(LayoutElementRenderElement<R>),
    ) {
        let _ = (ctx, location, scale, alpha, xray_pos, push);
    }

    /// Renders the background effect behind the main surface of the element.
    fn render_background_effect(
        &self,
        _ctx: RenderCtx<GlesRenderer>,
        _geometry: Rectangle<f64, Logical>,
        _scale: f64,
        _clip_to_geometry: bool,
        _surface_anim_scale: Scale<f64>,
        _radius: CornerRadius,
        _xray_pos: XrayPos,
        _push: &mut dyn FnMut(BackgroundEffectElement),
    ) {
    }

    /// Requests the element to change its size.
    ///
    /// The size request is stored and will be continuously sent to the element on any further
    /// state changes.
    fn request_size(
        &mut self,
        size: Size<i32, Logical>,
        mode: SizingMode,
        animate: bool,
        transaction: Option<Transaction>,
    );

    /// Requests the element to change size once, clearing the request afterwards.
    fn request_size_once(&mut self, size: Size<i32, Logical>, animate: bool) {
        self.request_size(size, SizingMode::Normal, animate, None);
    }

    fn min_size(&self) -> Size<i32, Logical>;
    fn max_size(&self) -> Size<i32, Logical>;
    fn is_wl_surface(&self, wl_surface: &WlSurface) -> bool;
    fn has_ssd(&self) -> bool;
    fn set_preferred_scale_transform(&self, scale: output::Scale, transform: Transform);
    fn output_enter(&self, output: &Output);
    fn output_leave(&self, output: &Output);
    fn set_offscreen_data(&self, data: Option<OffscreenData>);
    fn set_activated(&mut self, active: bool);
    fn set_active_in_column(&mut self, active: bool);
    fn set_floating(&mut self, floating: bool);
    fn set_bounds(&self, bounds: Size<i32, Logical>);
    fn is_ignoring_opacity_window_rule(&self) -> bool;

    fn urgency(&self) -> Urgency;

    fn is_urgent(&self) -> bool {
        self.urgency().is_urgent()
    }

    fn configure_intent(&self) -> ConfigureIntent;
    fn send_pending_configure(&mut self);

    /// The element's current sizing mode.
    ///
    /// This will *not* switch immediately after a [`LayoutElement::request_size()`] call.
    fn sizing_mode(&self) -> SizingMode;

    /// The sizing mode that we're requesting the element to assume.
    ///
    /// This *will* switch immediately after a [`LayoutElement::request_size()`] call.
    fn pending_sizing_mode(&self) -> SizingMode;

    /// Size previously requested through [`LayoutElement::request_size()`].
    fn requested_size(&self) -> Option<Size<i32, Logical>>;

    /// Non-fullscreen size that we expect this window has or will shortly have.
    ///
    /// This can be different from [`requested_size()`](LayoutElement::requested_size()). For
    /// example, for floating windows this will generally return the current window size, rather
    /// than the last size that we requested, since we want floating windows to be able to change
    /// size freely. But not always: if we just requested a floating window to resize and it hasn't
    /// responded to it yet, this will return the newly requested size.
    ///
    /// This function should never return a 0 size component. `None` means there's no known
    /// expected size (for example, the window is fullscreen).
    ///
    /// The default impl is for testing only, it will not preserve the window's own size changes.
    fn expected_size(&self) -> Option<Size<i32, Logical>> {
        if self.sizing_mode().is_fullscreen() {
            return None;
        }

        let mut requested = self.requested_size().unwrap_or_default();
        let current = self.size();
        if requested.w == 0 {
            requested.w = current.w;
        }
        if requested.h == 0 {
            requested.h = current.h;
        }
        Some(requested)
    }

    fn is_windowed_fullscreen(&self) -> bool {
        false
    }
    fn is_pending_windowed_fullscreen(&self) -> bool {
        false
    }
    fn request_windowed_fullscreen(&mut self, value: bool) {
        let _ = value;
    }

    /// The effective geometry corner radius for this element.
    ///
    /// Returns zero when the element is in windowed fullscreen, since fullscreen windows have
    /// square corners.
    ///
    /// This method only handles windowed fullscreen and not maximized/real fullscreen. This is
    /// because windowed fullscreen is handled by the element itself, whereas other sizing modes
    /// are handled externally by the Tile, so the corner radius changes for those modes is also
    /// handled externally.
    fn geometry_corner_radius(&self) -> CornerRadius {
        let rules = self.rules();

        // When windows think they're fullscreen, they square their corners.
        //
        // However, if the user is clipping the window to geometry, they are likely going for
        // consistent corner radius, and want this radius to remain in windowed fullscreen.
        if self.is_windowed_fullscreen() && rules.clip_to_geometry != Some(true) {
            return CornerRadius::default();
        }

        rules.geometry_corner_radius.unwrap_or_default()
    }

    fn is_child_of(&self, parent: &Self) -> bool;

    fn rules(&self) -> &ResolvedWindowRules;

    /// Runs periodic clean-up tasks.
    fn refresh(&self);

    fn take_animation_snapshot(&mut self) -> Option<LayoutElementRenderSnapshot>;

    fn set_interactive_resize(&mut self, data: Option<InteractiveResizeData>);
    fn cancel_interactive_resize(&mut self);
    fn interactive_resize_data(&self) -> Option<InteractiveResizeData>;

    fn on_commit(&mut self, serial: Serial);
}

#[derive(Debug)]
pub struct Layout<W: LayoutElement> {
    /// Monitors and workspaes in the layout.
    monitor_set: MonitorSet<W>,
    /// The Drawer.
    ///
    /// It is beside the monitors and not inside them, so that it stays as it is when outputs
    /// connect and disconnect. `update_drawer_output()` keeps it on the active output.
    drawer: Drawer<W>,
    /// Which focus target has focus.
    ///
    /// Each target keeps its own active window while the other has focus: the Drawer in its
    /// spaces, and the workspace side in the active monitor, that monitor's active workspace,
    /// and each workspace's active window.
    focus_target: FocusTarget,
    /// Whether the layout should draw as active.
    ///
    /// This normally indicates that the layout has keyboard focus, but not always. E.g. when the
    /// screenshot UI is open, it keeps the layout drawing as active.
    is_active: bool,
    /// Map from monitor name to id of its last active workspace.
    ///
    /// This data is stored upon monitor removal and is used to restore the active workspace when
    /// the monitor is reconnected.
    ///
    /// The workspace id does not necessarily point to a valid workspace. If it doesn't, then it is
    /// simply ignored.
    last_active_workspace_id: HashMap<String, WorkspaceId>,
    /// Ongoing interactive move.
    interactive_move: Option<InteractiveMoveState<W>>,
    /// Ongoing drag-and-drop operation.
    dnd: Option<DndData<W>>,
    /// Clock for driving animations.
    clock: Clock,
    /// Time that we last updated render elements for.
    update_render_elements_time: Duration,
    /// Whether the overview is open.
    ///
    /// This is a boolean flag that controls things like where input goes to. The actual animation
    /// is controlled by overview_progress.
    overview_open: bool,
    /// The overview zoom progress.
    overview_progress: Option<OverviewProgress>,
    /// Configurable properties of the layout.
    options: Rc<Options>,
}

#[derive(Debug)]
enum MonitorSet<W: LayoutElement> {
    /// At least one output is connected.
    Normal {
        /// Connected monitors.
        monitors: Vec<Monitor<W>>,
        /// Index of the primary monitor.
        primary_idx: usize,
        /// Index of the active monitor.
        active_monitor_idx: usize,
    },
    /// No outputs are connected, and these are the workspaces.
    NoOutputs {
        /// The workspaces.
        workspaces: Vec<Workspace<W>>,
    },
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Options {
    pub layout: niri_config::Layout,
    pub animations: niri_config::Animations,
    pub gestures: niri_config::Gestures,
    pub overview: niri_config::Overview,
    pub blur: niri_config::Blur,
    pub drawer: niri_config::Drawer,
    /// Background images for workspaces, by workspace position.
    pub background_images: Vec<Rc<BackgroundImage>>,
    /// The own background images of named workspaces, by workspace name.
    pub workspace_background_images: Vec<(String, Rc<BackgroundImage>)>,
    /// The names of the Scene's Viewpoints for workspaces, by workspace position.
    pub scene_viewpoints: Vec<String>,
    /// The own Viewpoints of named workspaces: the name of a workspace, and the name of the
    /// Viewpoint from which that workspace looks in place of the Viewpoint of its position.
    pub workspace_viewpoints: Vec<(String, String)>,
    // Debug flags.
    pub disable_resize_throttling: bool,
    pub disable_transactions: bool,
    pub deactivate_unfocused_windows: bool,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
enum InteractiveMoveState<W: LayoutElement> {
    /// Initial rubberbanding; the window remains in the layout.
    Starting {
        /// The window we're moving.
        window_id: W::Id,
        /// Current pointer delta from the starting location.
        pointer_delta: Point<f64, Logical>,
        /// Pointer location within the visual window geometry as ratio from geometry size.
        ///
        /// This helps the pointer remain inside the window as it resizes.
        pointer_ratio_within_window: (f64, f64),
    },
    /// Moving; the window is no longer in the layout.
    Moving(InteractiveMoveData<W>),
}

#[derive(Debug)]
struct InteractiveMoveData<W: LayoutElement> {
    /// The window being moved.
    pub(self) tile: Tile<W>,
    /// Output where the window is currently located/rendered.
    pub(self) output: Output,
    /// Current pointer position within output.
    pub(self) pointer_pos_within_output: Point<f64, Logical>,
    /// Window column width.
    pub(self) width: ColumnWidth,
    /// Whether the window column was full-width.
    pub(self) is_full_width: bool,
    /// Whether the window targets the floating layout.
    pub(self) is_floating: bool,
    /// Pointer location within the visual window geometry as ratio from geometry size.
    ///
    /// This helps the pointer remain inside the window as it resizes.
    pub(self) pointer_ratio_within_window: (f64, f64),
    /// Config overrides for the output where the window is currently located.
    ///
    /// Cached here to be accessible while an output is removed.
    pub(self) output_config: Option<niri_config::LayoutPart>,
    /// Config overrides for the workspace where the window is currently located.
    ///
    /// To avoid sudden window changes when starting an interactive move, it will remember the
    /// config overrides for the workspace where the move originated from. As soon as the window
    /// moves over some different workspace though, this override will reset.
    pub(self) workspace_config: Option<(WorkspaceId, niri_config::LayoutPart)>,
    /// Whether the window was in the Drawer when the move started.
    ///
    /// A window that changes between the Drawer and a workspace gets the default column width
    /// of the place it is dropped in.
    pub(self) from_drawer: bool,
    /// Time when the window started to be held at the screen edge of the closed Drawer.
    ///
    /// The Drawer opens once the hold has lasted for the delay.
    pub(self) drawer_hold_start: Option<Duration>,
    /// Whether the hold of this move opened the Drawer, and nothing has opened or closed the
    /// Drawer since.
    ///
    /// The end of the move closes such a Drawer again, unless the window is dropped in it.
    pub(self) opened_drawer: bool,
}

/// Where an interactively moved window lands when it is dropped.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MoveDropTarget {
    /// Among the columns of the open Drawer.
    Drawer(InsertPosition),
    /// On a workspace of the output that the window is dragged over.
    Workspace {
        workspace: InsertWorkspace,
        /// Where the workspace is drawn on the output. Unset for a new workspace.
        geo: Rectangle<f64, Logical>,
        position: InsertPosition,
    },
}

#[derive(Debug)]
pub struct DndData<W: LayoutElement> {
    /// Output where the pointer is currently located.
    output: Output,
    /// Current pointer position within output.
    pointer_pos_within_output: Point<f64, Logical>,
    /// Ongoing DnD hold to activate something.
    hold: Option<DndHold<W>>,
}

#[derive(Debug)]
struct DndHold<W: LayoutElement> {
    /// Time when we started holding on the target.
    start_time: Duration,
    target: DndHoldTarget<W::Id>,
}

#[derive(Debug, PartialEq, Eq)]
enum DndHoldTarget<WindowId> {
    Window(WindowId),
    Workspace(WorkspaceId),
}

#[derive(Debug, Clone, Copy)]
pub struct InteractiveResizeData {
    pub(self) edges: ResizeEdge,
}

#[derive(Debug, Clone, Copy)]
pub enum ConfigureIntent {
    /// A configure is not needed (no changes to server pending state).
    NotNeeded,
    /// A configure is throttled (due to resizing too fast for example).
    Throttled,
    /// Can send the configure if it isn't throttled externally (only size changed).
    CanSend,
    /// Should send the configure regardless of external throttling (something other than size
    /// changed).
    ShouldSend,
}

/// Tile that was just removed from the layout.
pub struct RemovedTile<W: LayoutElement> {
    tile: Tile<W>,
    /// Width of the column the tile was in.
    width: ColumnWidth,
    /// Whether the column the tile was in was full-width.
    is_full_width: bool,
    /// Whether the tile was floating.
    is_floating: bool,
}

/// Whether to activate a newly added window.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ActivateWindow {
    /// Activate unconditionally.
    Yes,
    /// Activate based on heuristics.
    #[default]
    Smart,
    /// Do not activate.
    No,
}

/// Where a column or a window taken out of the Drawer goes.
enum DrawerMoveTarget<'a> {
    /// The workspace at this index on the active output.
    Workspace(usize),
    /// The workspace above the active one, or the active one when it is the first.
    WorkspaceUp,
    /// The workspace below the active one.
    WorkspaceDown,
    /// The workspace at this index on this output, or its active workspace without an index.
    Output(&'a Output, Option<usize>),
}

/// Where to put a newly added window.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AddWindowTarget<'a, W: LayoutElement> {
    /// No particular preference.
    #[default]
    Auto,
    /// On this output.
    Output(&'a Output),
    /// On this workspace.
    Workspace(WorkspaceId),
    /// Next to this existing window.
    NextTo(&'a W::Id),
    /// In the Drawer, as a new column.
    Drawer,
}

/// Type of the window hit from `window_under()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HitType {
    /// The hit is within a window's input region and can be used for sending events to it.
    Input {
        /// Position of the window's buffer.
        win_pos: Point<f64, Logical>,
    },
    /// The hit can activate a window, but it is not in the input region so cannot send events.
    ///
    /// For example, this could be clicking on a tile border outside the window.
    Activate {
        /// Whether the hit was on the tab indicator.
        is_tab_indicator: bool,
    },
}

/// Where the Drawer is in the stacking order of its output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerPlace {
    /// Above all workspace windows, floating ones included. This is the place in the overview,
    /// where the Drawer is not zoomed and the workspaces are.
    AboveWorkspaces,
    /// Below the floating windows of the workspaces and above their tiled windows. This is the
    /// place in the normal view and during a workspace switch.
    BelowFloating,
}

/// What the layout has on top at a point of an output.
#[derive(Debug)]
pub enum LayoutHit<'a, W: LayoutElement> {
    /// A workspace window.
    Window(&'a W, HitType),
    /// The Drawer: one of its windows, or its panel.
    Drawer(DrawerHit<'a, W>),
}

#[derive(Debug)]
enum OverviewProgress {
    Animation(Animation),
    Gesture(OverviewGesture),
    Open,
}

#[derive(Debug)]
struct OverviewGesture {
    tracker: SwipeTracker,
    /// Start point.
    start: f64,
    /// Current progress.
    value: f64,
}

/// Layer of windows to render.
#[derive(Clone, Copy)]
pub enum RenderLayer {
    Normal,
    /// Windows currently moving between workspaces.
    MovingBetweenWorkspaces,
}

impl SizingMode {
    #[must_use]
    pub fn is_normal(&self) -> bool {
        matches!(self, Self::Normal)
    }

    #[must_use]
    pub fn is_fullscreen(&self) -> bool {
        matches!(self, Self::Fullscreen)
    }

    #[must_use]
    pub fn is_maximized(&self) -> bool {
        matches!(self, Self::Maximized)
    }
}

impl<W: LayoutElement> InteractiveMoveState<W> {
    fn moving(&self) -> Option<&InteractiveMoveData<W>> {
        match self {
            InteractiveMoveState::Moving(move_) => Some(move_),
            _ => None,
        }
    }

    fn moving_mut(&mut self) -> Option<&mut InteractiveMoveData<W>> {
        match self {
            InteractiveMoveState::Moving(move_) => Some(move_),
            _ => None,
        }
    }
}

impl<W: LayoutElement> InteractiveMoveData<W> {
    fn tile_render_location(&self, zoom: f64) -> Point<f64, Logical> {
        let scale = Scale::from(self.output.current_scale().fractional_scale());
        let window_size = self.tile.window_size();
        let pointer_offset_within_window = Point::from((
            window_size.w * self.pointer_ratio_within_window.0,
            window_size.h * self.pointer_ratio_within_window.1,
        ));
        let pos = self.pointer_pos_within_output
            - (pointer_offset_within_window + self.tile.window_loc() - self.tile.render_offset())
                .upscale(zoom);
        // Round to physical pixels.
        pos.to_physical_precise_round(scale).to_logical(scale)
    }
}

impl ActivateWindow {
    pub fn map_smart(self, f: impl FnOnce() -> bool) -> bool {
        match self {
            ActivateWindow::Yes => true,
            ActivateWindow::Smart => f(),
            ActivateWindow::No => false,
        }
    }
}

impl HitType {
    pub fn offset_win_pos(mut self, offset: Point<f64, Logical>) -> Self {
        match &mut self {
            HitType::Input { win_pos } => *win_pos += offset,
            HitType::Activate { .. } => (),
        }
        self
    }

    pub fn hit_tile<W: LayoutElement>(
        tile: &Tile<W>,
        tile_pos: Point<f64, Logical>,
        point: Point<f64, Logical>,
    ) -> Option<(&W, Self)> {
        let pos_within_tile = point - tile_pos;
        tile.hit(pos_within_tile)
            .map(|hit| (tile.window(), hit.offset_win_pos(tile_pos)))
    }

    pub fn to_activate(self) -> Self {
        match self {
            HitType::Input { .. } => HitType::Activate {
                is_tab_indicator: false,
            },
            HitType::Activate { .. } => self,
        }
    }
}

impl Options {
    fn from_config(config: &Config) -> Self {
        Self {
            layout: config.layout.clone(),
            animations: config.animations.clone(),
            gestures: config.gestures,
            overview: config.overview,
            blur: config.blur,
            drawer: config.drawer,
            background_images: Vec::new(),
            workspace_background_images: Vec::new(),
            scene_viewpoints: config.scene.viewpoints.clone(),
            workspace_viewpoints: config
                .workspaces
                .iter()
                .filter_map(|ws| Some((ws.name.0.clone(), ws.viewpoint.clone()?)))
                .collect(),
            disable_resize_throttling: config.debug.disable_resize_throttling,
            disable_transactions: config.debug.disable_transactions,
            deactivate_unfocused_windows: config.debug.deactivate_unfocused_windows,
        }
    }

    /// Returns the background image of the workspace at position `idx` on its output, counted
    /// from zero: the images in order, starting again from the first one past the end of the
    /// list.
    pub fn background_image_for_position(&self, idx: usize) -> Option<Rc<BackgroundImage>> {
        let images = &self.background_images;
        if images.is_empty() {
            return None;
        }
        Some(images[idx % images.len()].clone())
    }

    /// Returns the name of the own Viewpoint of a workspace with the given name, if the
    /// workspace has one.
    pub fn viewpoint_for_workspace(&self, name: &str) -> Option<&str> {
        self.workspace_viewpoints
            .iter()
            .find(|(ws_name, _)| ws_name.eq_ignore_ascii_case(name))
            .map(|(_, viewpoint)| viewpoint.as_str())
    }

    /// Returns the first Viewpoint name of the config that is not the name of one of
    /// `viewpoints`: the names of the list first, then the own names of the named workspaces.
    ///
    /// An own name counts also while no workspace has the name of its workspace.
    pub fn unknown_scene_viewpoint(&self, viewpoints: &[Viewpoint]) -> Option<&str> {
        let own = self.workspace_viewpoints.iter().map(|(_, name)| name);
        self.scene_viewpoints
            .iter()
            .chain(own)
            .map(String::as_str)
            .find(|name| !viewpoints.iter().any(|v| v.name == *name))
    }

    /// Returns the background image of a workspace with the given name at position `idx` on its
    /// output, counted from zero: the own image set for the name, or else the image for the
    /// position.
    pub fn background_image_for_workspace(
        &self,
        name: Option<&str>,
        idx: usize,
    ) -> Option<Rc<BackgroundImage>> {
        let own = name.and_then(|name| {
            self.workspace_background_images
                .iter()
                .find(|(ws_name, _)| ws_name.eq_ignore_ascii_case(name))
        });
        match own {
            Some((_, image)) => Some(image.clone()),
            None => self.background_image_for_position(idx),
        }
    }

    fn with_merged_layout(mut self, part: Option<&niri_config::LayoutPart>) -> Self {
        if let Some(part) = part {
            self.layout.merge_with(part);
        }
        self
    }

    fn adjusted_for_scale(mut self, scale: f64) -> Self {
        self.layout.gaps = round_logical_in_physical_max1(scale, self.layout.gaps);
        self
    }
}

impl OverviewProgress {
    fn value(&self) -> f64 {
        match self {
            OverviewProgress::Animation(anim) => anim.value(),
            OverviewProgress::Gesture(gesture) => gesture.value,
            OverviewProgress::Open => 1.,
        }
    }

    fn is_animation(&self) -> bool {
        matches!(self, OverviewProgress::Animation(_))
    }
}

impl RenderLayer {
    /// Returns `true` if the render layer is [`Normal`].
    ///
    /// [`Normal`]: RenderLayer::Normal
    #[must_use]
    pub fn is_normal(&self) -> bool {
        matches!(self, Self::Normal)
    }
}

impl<W: LayoutElement> Layout<W> {
    pub fn new(clock: Clock, config: &Config) -> Self {
        Self::with_options_and_workspaces(clock, config, Options::from_config(config))
    }

    pub fn with_options(clock: Clock, options: Options) -> Self {
        let options = Rc::new(options);

        Self {
            monitor_set: MonitorSet::NoOutputs { workspaces: vec![] },
            drawer: Drawer::new(clock.clone(), options.clone()),
            focus_target: FocusTarget::Workspace,
            is_active: true,
            last_active_workspace_id: HashMap::new(),
            interactive_move: None,
            dnd: None,
            clock,
            update_render_elements_time: Duration::ZERO,
            overview_open: false,
            overview_progress: None,
            options,
        }
    }

    fn with_options_and_workspaces(clock: Clock, config: &Config, options: Options) -> Self {
        let opts = Rc::new(options);

        let workspaces = config
            .workspaces
            .iter()
            .map(|ws| {
                Workspace::new_with_config_no_outputs(Some(ws.clone()), clock.clone(), opts.clone())
            })
            .collect();

        Self {
            monitor_set: MonitorSet::NoOutputs { workspaces },
            drawer: Drawer::new(clock.clone(), opts.clone()),
            focus_target: FocusTarget::Workspace,
            is_active: true,
            last_active_workspace_id: HashMap::new(),
            interactive_move: None,
            dnd: None,
            clock,
            update_render_elements_time: Duration::ZERO,
            overview_open: false,
            overview_progress: None,
            options: opts,
        }
    }

    pub fn add_output(&mut self, output: Output, layout_config: Option<LayoutPart>) {
        self.monitor_set = match mem::take(&mut self.monitor_set) {
            MonitorSet::Normal {
                mut monitors,
                primary_idx,
                active_monitor_idx,
            } => {
                let new_output_idx = monitors.len();
                let mut workspaces = vec![];
                for source_idx in 0..monitors.len() {
                    let camera_view = monitors[source_idx].camera_view();
                    let mut stopped_ws_switch = false;

                    for i in (0..monitors[source_idx].workspaces.len()).rev() {
                        let preferred = monitors[source_idx].workspaces[i].find_preferred_output(
                            monitors
                                .iter()
                                .map(|monitor| &monitor.output)
                                .chain(std::iter::once(&output)),
                        ) == Some(new_output_idx);
                        if !preferred {
                            continue;
                        }

                        let source = &mut monitors[source_idx];
                        let ws = source.workspaces.remove(i);

                        // FIXME: this can be coded in a way that the workspace switch won't be
                        // affected if the removed workspace is invisible. But this is good enough
                        // for now.
                        if source.workspace_switch.is_some() {
                            source.workspace_switch = None;
                            stopped_ws_switch = true;
                        }

                        // The user could've closed a window while remaining on this workspace, on
                        // another monitor. However, we will add an empty workspace in the end
                        // instead.
                        if ws.has_windows_or_name() {
                            workspaces.push(ws);
                        }

                        if i <= source.active_workspace_idx
                            // Generally when moving the currently active workspace, we want to
                            // fall back to the workspace above, so as not to end up on the last
                            // empty workspace. However, with empty workspace above first, when
                            // moving the workspace at index 1 (first non-empty), we want to stay
                            // at index 1, so as once again not to end up on an empty workspace.
                            //
                            // This comes into play at compositor startup when having named
                            // workspaces set up across multiple monitors. Without this check, the
                            // first monitor to connect can end up with the first empty workspace
                            // focused instead of the first named workspace.
                            && !(source.options.layout.empty_workspace_above_first
                                && source.active_workspace_idx == 1)
                        {
                            source.active_workspace_idx =
                                source.active_workspace_idx.saturating_sub(1);
                        }
                    }

                    let source = &mut monitors[source_idx];

                    // If we stopped a workspace switch, then we might need to clean up workspaces.
                    // Also if empty_workspace_above_first is set and there are only 2 workspaces
                    // left, both will be empty and one of them needs to be removed.
                    // clean_up_workspaces takes care of this.
                    if stopped_ws_switch
                        || (source.options.layout.empty_workspace_above_first
                            && source.workspaces.len() == 2)
                    {
                        source.clean_up_workspaces();
                    }
                    source.update_workspace_backgrounds();
                    source.keep_camera_view(camera_view);
                }
                workspaces.reverse();

                let ws_id_to_activate = self.last_active_workspace_id.remove(&output.name());

                let mut monitor = Monitor::new(
                    output,
                    workspaces,
                    ws_id_to_activate,
                    self.clock.clone(),
                    self.options.clone(),
                    layout_config,
                );
                monitor.overview_open = self.overview_open;
                monitor.set_overview_progress(self.overview_progress.as_ref());
                monitors.push(monitor);

                MonitorSet::Normal {
                    monitors,
                    primary_idx,
                    active_monitor_idx,
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                let ws_id_to_activate = self.last_active_workspace_id.remove(&output.name());

                let mut monitor = Monitor::new(
                    output,
                    workspaces,
                    ws_id_to_activate,
                    self.clock.clone(),
                    self.options.clone(),
                    layout_config,
                );
                monitor.overview_open = self.overview_open;
                monitor.set_overview_progress(self.overview_progress.as_ref());

                MonitorSet::Normal {
                    monitors: vec![monitor],
                    primary_idx: 0,
                    active_monitor_idx: 0,
                }
            }
        };

        self.update_drawer_output();
    }

    pub fn remove_output(&mut self, output: &Output) {
        self.monitor_set = match mem::take(&mut self.monitor_set) {
            MonitorSet::Normal {
                mut monitors,
                mut primary_idx,
                mut active_monitor_idx,
            } => {
                let idx = monitors
                    .iter()
                    .position(|mon| &mon.output == output)
                    .expect("trying to remove non-existing output");
                let monitor = monitors.remove(idx);

                self.last_active_workspace_id.insert(
                    monitor.output_name().clone(),
                    monitor.workspaces[monitor.active_workspace_idx].id(),
                );

                let mut workspaces = monitor.into_workspaces();

                if monitors.is_empty() {
                    // Removed the last monitor.

                    for ws in &mut workspaces {
                        // Reset base options to layout ones.
                        ws.update_config(self.options.clone());
                    }

                    MonitorSet::NoOutputs { workspaces }
                } else {
                    if primary_idx >= idx {
                        // Update primary_idx to either still point at the same monitor, or at some
                        // other monitor if the primary has been removed.
                        primary_idx = primary_idx.saturating_sub(1);
                    }
                    if active_monitor_idx >= idx {
                        // Update active_monitor_idx to either still point at the same monitor, or
                        // at some other monitor if the active monitor has
                        // been removed.
                        active_monitor_idx = active_monitor_idx.saturating_sub(1);
                    }

                    for target_idx in 0..monitors.len() {
                        let target_workspaces = workspaces
                            .extract_if(.., |ws| {
                                ws.find_preferred_output(
                                    monitors.iter().map(|monitor| &monitor.output),
                                )
                                .unwrap_or(primary_idx)
                                    == target_idx
                            })
                            .collect();
                        monitors[target_idx].append_workspaces(target_workspaces);
                    }

                    MonitorSet::Normal {
                        monitors,
                        primary_idx,
                        active_monitor_idx,
                    }
                }
            }
            MonitorSet::NoOutputs { .. } => {
                panic!("tried to remove output when there were already none")
            }
        };

        self.update_drawer_output();
    }

    pub fn add_column_by_idx(
        &mut self,
        monitor_idx: usize,
        workspace_idx: usize,
        column: Column<W>,
        activate: bool,
    ) {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            panic!()
        };

        monitors[monitor_idx].add_column(workspace_idx, column, activate, None);

        if activate {
            *active_monitor_idx = monitor_idx;
        }

        self.update_drawer_output();
    }

    /// Adds a new window to the layout.
    ///
    /// Returns an output that the window was added to, if there were any outputs.
    pub fn add_window(
        &mut self,
        window: W,
        target: AddWindowTarget<W>,
        width: Option<PresetSize>,
        height: Option<PresetSize>,
        is_full_width: bool,
        is_floating: bool,
        activate: ActivateWindow,
    ) -> Option<&Output> {
        let scrolling_height = height.map(SizeChange::from);
        let id = window.id().clone();

        let next_to_location = match target {
            AddWindowTarget::NextTo(next_to) => self.window_location(next_to),
            _ => None,
        };

        // A window that opens next to a Drawer window, such as its dialog, opens in the Drawer.
        let opens_in_drawer = match target {
            AddWindowTarget::Drawer => true,
            AddWindowTarget::NextTo(_) => {
                matches!(next_to_location, Some(HolderLocation::Drawer))
            }
            _ => false,
        };
        if opens_in_drawer {
            let next_to = match target {
                AddWindowTarget::NextTo(next_to) => Some(next_to),
                _ => None,
            };
            self.drawer.add_window(
                window,
                next_to,
                activate,
                width,
                scrolling_height,
                is_full_width,
                is_floating,
            );
            return self.drawer.output();
        }

        let mon_idx = match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                active_monitor_idx,
                ..
            } => {
                let (mon_idx, target) = match target {
                    AddWindowTarget::Auto => (*active_monitor_idx, MonitorAddWindowTarget::Auto),
                    AddWindowTarget::Output(output) => {
                        let mon_idx = monitors
                            .iter()
                            .position(|mon| mon.output == *output)
                            .unwrap();

                        (mon_idx, MonitorAddWindowTarget::Auto)
                    }
                    AddWindowTarget::Drawer => unreachable!("opens_in_drawer returned above"),
                    AddWindowTarget::Workspace(ws_id) => {
                        let mon_idx = monitors.iter().position(|mon| mon.has_ws(ws_id)).unwrap();

                        (
                            mon_idx,
                            MonitorAddWindowTarget::Workspace {
                                id: ws_id,
                                column_idx: None,
                            },
                        )
                    }
                    AddWindowTarget::NextTo(next_to) => {
                        if let Some(output) = self
                            .interactive_move
                            .as_ref()
                            .and_then(|move_| {
                                if let InteractiveMoveState::Moving(move_) = move_ {
                                    Some(move_)
                                } else {
                                    None
                                }
                            })
                            .filter(|move_| next_to == move_.tile.window().id())
                            .map(|move_| move_.output.clone())
                        {
                            // The next_to window is being interactively moved.
                            let mon_idx = monitors
                                .iter()
                                .position(|mon| mon.output == output)
                                .unwrap_or(*active_monitor_idx);

                            (mon_idx, MonitorAddWindowTarget::Auto)
                        } else if let Some(HolderLocation::Workspace {
                            monitor_idx: Some(mon_idx),
                            ..
                        }) = next_to_location
                        {
                            (mon_idx, MonitorAddWindowTarget::NextTo(next_to))
                        } else {
                            // The next_to window is on no workspace.
                            (*active_monitor_idx, MonitorAddWindowTarget::Auto)
                        }
                    }
                };
                let mon = &mut monitors[mon_idx];

                let (ws_idx, _) = mon.resolve_add_window_target(target);
                let ws = &mon.workspaces[ws_idx];
                let scrolling_width = ws.resolve_scrolling_width(&window, width);

                mon.add_window(
                    window,
                    target,
                    activate,
                    scrolling_width,
                    is_full_width,
                    is_floating,
                );

                if activate.map_smart(|| false) {
                    *active_monitor_idx = mon_idx;
                }

                // Set the default height for scrolling windows.
                if !is_floating {
                    if let Some(change) = scrolling_height {
                        let ws = mon
                            .workspaces
                            .iter_mut()
                            .find(|ws| ws.has_window(&id))
                            .unwrap();
                        ws.set_window_height(Some(&id), change);
                    }
                }

                Some(mon_idx)
            }
            MonitorSet::NoOutputs { workspaces } => {
                let (ws_idx, target) = match target {
                    AddWindowTarget::Auto => {
                        if workspaces.is_empty() {
                            workspaces.push(Workspace::new_no_outputs(
                                self.clock.clone(),
                                self.options.clone(),
                            ));
                        }

                        (0, WorkspaceAddWindowTarget::Auto)
                    }
                    AddWindowTarget::Output(_) => panic!(),
                    AddWindowTarget::Drawer => unreachable!("opens_in_drawer returned above"),
                    AddWindowTarget::Workspace(ws_id) => {
                        let ws_idx = workspaces.iter().position(|ws| ws.id() == ws_id).unwrap();
                        (ws_idx, WorkspaceAddWindowTarget::Auto)
                    }
                    AddWindowTarget::NextTo(next_to) => {
                        if let Some(HolderLocation::Workspace {
                            monitor_idx: None,
                            workspace_idx,
                        }) = next_to_location
                        {
                            (workspace_idx, WorkspaceAddWindowTarget::NextTo(next_to))
                        } else {
                            // The next_to window is on no workspace: for example, it is being
                            // interactively moved. If there are no other windows, we may have no
                            // workspaces at all.
                            if workspaces.is_empty() {
                                workspaces.push(Workspace::new_no_outputs(
                                    self.clock.clone(),
                                    self.options.clone(),
                                ));
                            }

                            (0, WorkspaceAddWindowTarget::Auto)
                        }
                    }
                };
                let ws = &mut workspaces[ws_idx];

                let scrolling_width = ws.resolve_scrolling_width(&window, width);

                let tile = ws.make_tile(window);
                ws.add_tile(
                    tile,
                    target,
                    activate,
                    scrolling_width,
                    is_full_width,
                    is_floating,
                    None,
                );

                // Set the default height for scrolling windows.
                if !is_floating {
                    if let Some(change) = scrolling_height {
                        ws.set_window_height(Some(&id), change);
                    }
                }

                None
            }
        };

        // Activating the window may have changed the active monitor.
        self.update_drawer_output();

        let mon_idx = mon_idx?;
        self.monitors().nth(mon_idx).map(|mon| &mon.output)
    }

    pub fn remove_window(
        &mut self,
        window: &W::Id,
        transaction: Transaction,
    ) -> Option<RemovedTile<W>> {
        if let Some(state) = &self.interactive_move {
            match state {
                InteractiveMoveState::Starting { window_id, .. } => {
                    if window_id == window {
                        self.interactive_move_end(window);
                    }
                }
                InteractiveMoveState::Moving(move_) => {
                    if move_.tile.window().id() == window {
                        let Some(InteractiveMoveState::Moving(move_)) =
                            self.interactive_move.take()
                        else {
                            unreachable!()
                        };

                        for mon in self.monitors_mut() {
                            mon.dnd_scroll_gesture_end();
                        }

                        // Unlock the view on the workspaces.
                        self.dnd_scroll_gesture_end_on_spaces();

                        // The move is cancelled, so the Drawer that it opened closes again.
                        if move_.opened_drawer {
                            self.close_drawer();
                        }

                        return Some(RemovedTile {
                            tile: move_.tile,
                            width: move_.width,
                            is_full_width: move_.is_full_width,
                            is_floating: false,
                        });
                    }
                }
            }
        }

        match (self.window_location(window)?, &mut self.monitor_set) {
            (
                HolderLocation::Workspace {
                    monitor_idx: Some(mon_idx),
                    workspace_idx: idx,
                },
                MonitorSet::Normal { monitors, .. },
            ) => {
                let mon = &mut monitors[mon_idx];
                let camera_view = mon.camera_view();
                let ws = &mut mon.workspaces[idx];
                let removed = ws.remove_tile(window, transaction);

                // Clean up empty workspaces that are not active and not last.
                if !ws.has_windows_or_name()
                    && idx != mon.active_workspace_idx
                    && idx != mon.workspaces.len() - 1
                    && mon.workspace_switch.is_none()
                {
                    mon.workspaces.remove(idx);

                    if idx < mon.active_workspace_idx {
                        mon.active_workspace_idx -= 1;
                    }
                }

                // Special case handling when empty_workspace_above_first is set and all
                // workspaces are empty.
                if mon.options.layout.empty_workspace_above_first
                    && mon.workspaces.len() == 2
                    && mon.workspace_switch.is_none()
                {
                    assert!(!mon.workspaces[0].has_windows_or_name());
                    assert!(!mon.workspaces[1].has_windows_or_name());
                    mon.workspaces.remove(1);
                    mon.active_workspace_idx = 0;
                }

                mon.update_workspace_backgrounds();
                mon.keep_camera_view(camera_view);

                Some(removed)
            }
            (
                HolderLocation::Workspace {
                    monitor_idx: None,
                    workspace_idx: idx,
                },
                MonitorSet::NoOutputs { workspaces },
            ) => {
                let ws = &mut workspaces[idx];
                let removed = ws.remove_tile(window, transaction);

                // Clean up empty workspaces.
                if !ws.has_windows_or_name() {
                    workspaces.remove(idx);
                }

                Some(removed)
            }
            (HolderLocation::Drawer, _) => {
                let removed = self.drawer.remove_tile(window, transaction);
                self.update_focus_target();
                Some(removed)
            }
            _ => None,
        }
    }

    pub fn descendants_added(&mut self, id: &W::Id) -> bool {
        self.window_holder_mut(id)
            .is_some_and(|mut holder| holder.descendants_added(id))
    }

    pub fn update_window(&mut self, window: &W::Id, serial: Option<Serial>) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if move_.tile.window().id() == window {
                // Do this before calling update_window() so it can get up-to-date info.
                if let Some(serial) = serial {
                    move_.tile.window_mut().on_commit(serial);
                }

                move_.tile.update_window();
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(window) {
            holder.update_window(window, serial);
        }
    }

    pub fn find_workspace_by_id(&self, id: WorkspaceId) -> Option<(usize, &Workspace<W>)> {
        match &self.monitor_set {
            MonitorSet::Normal { ref monitors, .. } => {
                for mon in monitors {
                    if let Some(index) = mon.idx_of_ws(id) {
                        let workspace = &mon.workspaces[index];
                        return Some((index, workspace));
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                if let Some((index, workspace)) =
                    workspaces.iter().enumerate().find(|(_, w)| w.id() == id)
                {
                    return Some((index, workspace));
                }
            }
        }

        None
    }

    pub fn find_workspace_by_name(&self, workspace_name: &str) -> Option<(usize, &Workspace<W>)> {
        match &self.monitor_set {
            MonitorSet::Normal { ref monitors, .. } => {
                for mon in monitors {
                    if let Some((index, workspace)) =
                        mon.workspaces.iter().enumerate().find(|(_, w)| {
                            w.name
                                .as_ref()
                                .is_some_and(|name| name.eq_ignore_ascii_case(workspace_name))
                        })
                    {
                        return Some((index, workspace));
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                if let Some((index, workspace)) = workspaces.iter().enumerate().find(|(_, w)| {
                    w.name
                        .as_ref()
                        .is_some_and(|name| name.eq_ignore_ascii_case(workspace_name))
                }) {
                    return Some((index, workspace));
                }
            }
        }

        None
    }

    pub fn find_workspace_by_ref(
        &mut self,
        reference: WorkspaceReference,
    ) -> Option<&mut Workspace<W>> {
        if let WorkspaceReference::Index(index) = reference {
            self.active_monitor().and_then(|m| {
                let index = index.saturating_sub(1) as usize;
                m.workspaces.get_mut(index)
            })
        } else {
            self.workspaces_mut().find(|ws| match &reference {
                WorkspaceReference::Name(ref_name) => ws
                    .name
                    .as_ref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(ref_name)),
                WorkspaceReference::Id(id) => ws.id().get() == *id,
                WorkspaceReference::Index(_) => unreachable!(),
            })
        }
    }

    pub fn unname_workspace(&mut self, workspace_name: &str) {
        self.unname_workspace_by_ref(WorkspaceReference::Name(workspace_name.into()));
    }

    pub fn unname_workspace_by_ref(&mut self, reference: WorkspaceReference) {
        let id = self.find_workspace_by_ref(reference).map(|ws| ws.id());
        if let Some(id) = id {
            self.unname_workspace_by_id(id);
        }
    }

    pub fn unname_workspace_by_id(&mut self, id: WorkspaceId) {
        match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    if mon.unname_workspace(id) {
                        return;
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                for (idx, ws) in workspaces.iter_mut().enumerate() {
                    if ws.id() == id {
                        ws.unname();

                        // Clean up empty workspaces.
                        if !ws.has_windows() {
                            workspaces.remove(idx);
                        }

                        return;
                    }
                }
            }
        }
    }

    pub fn find_window_and_output(&self, wl_surface: &WlSurface) -> Option<(&W, Option<&Output>)> {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().is_wl_surface(wl_surface) {
                return Some((move_.tile.window(), Some(&move_.output)));
            }
        }

        if let Some(window) = self.drawer.find_wl_surface(wl_surface) {
            return Some((window, self.drawer.visible_output()));
        }

        match &self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    for ws in &mon.workspaces {
                        if let Some(window) = ws.find_wl_surface(wl_surface) {
                            return Some((window, Some(&mon.output)));
                        }
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                for ws in workspaces {
                    if let Some(window) = ws.find_wl_surface(wl_surface) {
                        return Some((window, None));
                    }
                }
            }
        }

        None
    }

    pub fn find_window_and_output_mut(
        &mut self,
        wl_surface: &WlSurface,
    ) -> Option<(&mut W, Option<&Output>)> {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if move_.tile.window().is_wl_surface(wl_surface) {
                return Some((move_.tile.window_mut(), Some(&move_.output)));
            }
        }

        // Look the output up first: the window borrows the Drawer mutably.
        let drawer_output = self.drawer.visible_output().cloned();
        if self.drawer.find_wl_surface(wl_surface).is_some() {
            let output = match (&self.monitor_set, drawer_output) {
                (MonitorSet::Normal { monitors, .. }, Some(output)) => monitors
                    .iter()
                    .find(|mon| mon.output == output)
                    .map(|mon| &mon.output),
                _ => None,
            };
            let window = self.drawer.find_wl_surface_mut(wl_surface).unwrap();
            return Some((window, output));
        }

        match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    for ws in &mut mon.workspaces {
                        if let Some(window) = ws.find_wl_surface_mut(wl_surface) {
                            return Some((window, Some(&mon.output)));
                        }
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                for ws in workspaces {
                    if let Some(window) = ws.find_wl_surface_mut(wl_surface) {
                        return Some((window, None));
                    }
                }
            }
        }

        None
    }

    /// Computes the window-geometry-relative target rect for popup unconstraining.
    ///
    /// We will try to fit popups inside this rect.
    ///
    /// If `overflow` is true, prefer to return the working area region even for the scrolling
    /// layout where popups are normally kept constrained to the column width. This is used for
    /// IME popups where this is a more expected behavior.
    ///
    /// Returns `None` when the window is not in the layout.
    pub fn popup_target_rect(
        &self,
        window: &W::Id,
        overflow: bool,
    ) -> Option<Rectangle<f64, Logical>> {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                // Follow the scrolling layout logic.
                let output_size = output_size(&move_.output);
                let tile_pos = move_.tile_render_location(1.);

                let target = if overflow {
                    let mut target = Rectangle::from_size(output_size);
                    target.loc -= tile_pos;
                    target.loc -= move_.tile.window_loc();
                    target
                } else {
                    let width = move_.tile.window_size().w;
                    let height = output_size.h;
                    let mut target = Rectangle::from_size(Size::from((width, height)));
                    // FIXME: ideally this shouldn't include the tile render offset, but the code
                    // duplication would be a bit annoying for this edge case.
                    target.loc.y -= tile_pos.y;
                    target.loc.y -= move_.tile.window_loc().y;
                    target
                };

                return Some(target);
            }
        }

        self.window_holder(window)?
            .popup_target_rect(window, overflow)
    }

    pub fn update_output_size(&mut self, output: &Output) {
        let _span = tracy_client::span!("Layout::update_output_size");

        let Some(mon) = self.monitor_for_output_mut(output) else {
            error!("monitor missing in update_output_size()");
            return;
        };

        mon.update_output_size();

        if self.drawer.output() == Some(output) {
            self.drawer.update_output_size();
            self.update_drawer_view_inset(None);
        }
    }

    pub fn scroll_amount_to_activate(&self, window: &W::Id) -> f64 {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                return 0.;
            }
        }

        self.window_holder(window)
            .map_or(0., |holder| holder.scroll_amount_to_activate(window))
    }

    pub fn should_trigger_focus_follows_mouse_on(&self, window: &W::Id) -> bool {
        // During an animation, it's easy to trigger focus-follows-mouse on the previous workspace,
        // especially when clicking to switch workspace on a bar of some kind. This cancels the
        // workspace switch, which is annoying and not intended.
        //
        // This function allows focus-follows-mouse to trigger only on the animation target
        // workspace.
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                return true;
            }
        }

        let MonitorSet::Normal { monitors, .. } = &self.monitor_set else {
            return true;
        };

        let (mon_idx, ws_idx) = match self.window_location(window) {
            Some(HolderLocation::Workspace {
                monitor_idx: Some(mon_idx),
                workspace_idx,
            }) => (mon_idx, workspace_idx),
            // The pointer does not open the Drawer, so it focuses a window of the open one only.
            Some(HolderLocation::Drawer) => return self.drawer.is_open(),
            _ => return false,
        };
        let mon = &monitors[mon_idx];

        // During a gesture, focus-follows-mouse does not cause any unintended workspace switches.
        if let Some(WorkspaceSwitch::Gesture(_)) = mon.workspace_switch {
            return true;
        }

        ws_idx == mon.active_workspace_idx
    }

    /// Focuses the given window, wherever it is.
    ///
    /// Switches to the window's output and workspace. For a window in the Drawer, opens the
    /// Drawer if it is closed and gives it focus, whatever `focus-on-open` says.
    pub fn activate_window(&mut self, window: &W::Id) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                return;
            }
        }

        let (monitor_idx, workspace_idx) = match self.window_location(window) {
            Some(HolderLocation::Workspace {
                monitor_idx: Some(monitor_idx),
                workspace_idx,
            }) => (monitor_idx, workspace_idx),
            Some(HolderLocation::Drawer) => {
                self.focus_drawer_window(window);
                return;
            }
            _ => return,
        };

        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return;
        };

        let mon = &mut monitors[monitor_idx];
        if !mon.workspaces[workspace_idx].activate_window(window) {
            return;
        }

        *active_monitor_idx = monitor_idx;
        self.focus_target = FocusTarget::Workspace;

        // If currently in the middle of a vertical swipe between the target workspace and some
        // other, don't switch the workspace.
        match &mon.workspace_switch {
            Some(WorkspaceSwitch::Gesture(gesture))
                if gesture.current_idx.floor() == workspace_idx as f64
                    || gesture.current_idx.ceil() == workspace_idx as f64 => {}
            _ => mon.switch_workspace(workspace_idx, true),
        }

        self.update_drawer_output();
    }

    pub fn activate_window_without_raising(&mut self, window: &W::Id) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                return;
            }
        }

        let (monitor_idx, workspace_idx) = match self.window_location(window) {
            Some(HolderLocation::Workspace {
                monitor_idx: Some(monitor_idx),
                workspace_idx,
            }) => (monitor_idx, workspace_idx),
            Some(HolderLocation::Drawer) => {
                // Pointer motion, unlike an action that names a window, does not open the
                // closed Drawer: its windows are still under the pointer while it slides out.
                if self.drawer.is_open()
                    && self
                        .drawer
                        .space_mut()
                        .activate_window_without_raising(window)
                {
                    self.focus_target = FocusTarget::Drawer;
                }
                return;
            }
            _ => return,
        };

        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return;
        };

        let mon = &mut monitors[monitor_idx];
        if !mon.workspaces[workspace_idx].activate_window_without_raising(window) {
            return;
        }

        *active_monitor_idx = monitor_idx;
        self.focus_target = FocusTarget::Workspace;

        // If currently in the middle of a vertical swipe between the target workspace and some
        // other, don't switch the workspace.
        match &mon.workspace_switch {
            Some(WorkspaceSwitch::Gesture(gesture))
                if gesture.current_idx.floor() == workspace_idx as f64
                    || gesture.current_idx.ceil() == workspace_idx as f64 => {}
            _ => mon.switch_workspace(workspace_idx, true),
        }

        self.update_drawer_output();
    }

    pub fn active_output(&self) -> Option<&Output> {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &self.monitor_set
        else {
            return None;
        };

        Some(&monitors[*active_monitor_idx].output)
    }

    /// Returns the active workspace of the active monitor.
    ///
    /// Actions on the focused window or column use `focus_target()` instead.
    pub fn active_workspace(&self) -> Option<&Workspace<W>> {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &self.monitor_set
        else {
            return None;
        };

        let mon = &monitors[*active_monitor_idx];
        Some(&mon.workspaces[mon.active_workspace_idx])
    }

    /// Returns the active workspace of the active monitor.
    ///
    /// Actions on the focused window or column use `focus_target_mut()` instead.
    pub fn active_workspace_mut(&mut self) -> Option<&mut Workspace<W>> {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return None;
        };

        let mon = &mut monitors[*active_monitor_idx];
        Some(&mut mon.workspaces[mon.active_workspace_idx])
    }

    /// Returns the location of the focus target: the holder that the actions on the focused
    /// window or column act on.
    ///
    /// This is the single place that decides what "focused" means for those actions. Code that
    /// means the active workspace as such, like a workspace switch or the place where a new
    /// window opens, uses `active_workspace()` and `active_monitor()` instead.
    fn focus_target_location(&self) -> Option<HolderLocation> {
        if self.focus_target == FocusTarget::Drawer {
            return Some(HolderLocation::Drawer);
        }

        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &self.monitor_set
        else {
            return None;
        };

        Some(HolderLocation::Workspace {
            monitor_idx: Some(*active_monitor_idx),
            workspace_idx: monitors[*active_monitor_idx].active_workspace_idx,
        })
    }

    /// Returns the location of the holder of the given window.
    ///
    /// An interactively moved window has no holder.
    fn window_location(&self, window: &W::Id) -> Option<HolderLocation> {
        if self.drawer.has_window(window) {
            return Some(HolderLocation::Drawer);
        }

        match &self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                monitors.iter().enumerate().find_map(|(monitor_idx, mon)| {
                    let workspace_idx = mon.workspaces.iter().position(|ws| ws.has_window(window));
                    workspace_idx.map(|workspace_idx| HolderLocation::Workspace {
                        monitor_idx: Some(monitor_idx),
                        workspace_idx,
                    })
                })
            }
            MonitorSet::NoOutputs { workspaces } => {
                let workspace_idx = workspaces.iter().position(|ws| ws.has_window(window));
                workspace_idx.map(|workspace_idx| HolderLocation::Workspace {
                    monitor_idx: None,
                    workspace_idx,
                })
            }
        }
    }

    fn holder_at(&self, location: HolderLocation) -> HolderRef<'_, W> {
        match (location, &self.monitor_set) {
            (
                HolderLocation::Workspace {
                    monitor_idx: Some(monitor_idx),
                    workspace_idx,
                },
                MonitorSet::Normal { monitors, .. },
            ) => {
                let mon = &monitors[monitor_idx];
                HolderRef::Workspace {
                    monitor: Some(mon),
                    workspace_idx,
                    workspace: &mon.workspaces[workspace_idx],
                }
            }
            (
                HolderLocation::Workspace {
                    monitor_idx: None,
                    workspace_idx,
                },
                MonitorSet::NoOutputs { workspaces },
            ) => HolderRef::Workspace {
                monitor: None,
                workspace_idx,
                workspace: &workspaces[workspace_idx],
            },
            (HolderLocation::Drawer, _) => self.drawer_holder(),
            _ => panic!("holder location does not match the layout"),
        }
    }

    /// Returns the Drawer as a holder.
    fn drawer_holder(&self) -> HolderRef<'_, W> {
        let monitor = self
            .drawer
            .visible_output()
            .and_then(|output| self.monitor_for_output(output));
        HolderRef::Drawer {
            monitor,
            drawer: &self.drawer,
        }
    }

    fn holder_at_mut(&mut self, location: HolderLocation) -> HolderMut<'_, W> {
        match (location, &mut self.monitor_set) {
            (
                HolderLocation::Workspace {
                    monitor_idx: Some(monitor_idx),
                    workspace_idx,
                },
                MonitorSet::Normal { monitors, .. },
            ) => HolderMut::Workspace(&mut monitors[monitor_idx].workspaces[workspace_idx]),
            (
                HolderLocation::Workspace {
                    monitor_idx: None,
                    workspace_idx,
                },
                MonitorSet::NoOutputs { workspaces },
            ) => HolderMut::Workspace(&mut workspaces[workspace_idx]),
            (HolderLocation::Drawer, _) => HolderMut::Drawer(&mut self.drawer),
            _ => panic!("holder location does not match the layout"),
        }
    }

    /// Returns the focus target: the holder that the actions on the focused window or column
    /// act on.
    pub fn focus_target(&self) -> Option<HolderRef<'_, W>> {
        let location = self.focus_target_location()?;
        Some(self.holder_at(location))
    }

    /// Returns the focus target: the holder that the actions on the focused window or column
    /// act on.
    pub fn focus_target_mut(&mut self) -> Option<HolderMut<'_, W>> {
        let location = self.focus_target_location()?;
        Some(self.holder_at_mut(location))
    }

    /// Returns the holder of the given window.
    ///
    /// Returns `None` when the window is not in the layout or is being interactively moved.
    pub fn window_holder(&self, window: &W::Id) -> Option<HolderRef<'_, W>> {
        let location = self.window_location(window)?;
        Some(self.holder_at(location))
    }

    /// Returns the holder of the given window.
    ///
    /// Returns `None` when the window is not in the layout or is being interactively moved.
    pub fn window_holder_mut(&mut self, window: &W::Id) -> Option<HolderMut<'_, W>> {
        let location = self.window_location(window)?;
        Some(self.holder_at_mut(location))
    }

    /// Returns the holder of the given window, or the focus target when the window is `None`.
    fn window_holder_or_focus_target_mut(
        &mut self,
        window: Option<&W::Id>,
    ) -> Option<HolderMut<'_, W>> {
        match window {
            Some(window) => self.window_holder_mut(window),
            None => self.focus_target_mut(),
        }
    }

    /// Returns the monitor that the focused window or column is on, for the actions that move
    /// it between the workspaces of that monitor.
    fn focus_target_monitor(&mut self) -> Option<&mut Monitor<W>> {
        let location = self.focus_target_location()?;
        match (location, &mut self.monitor_set) {
            (
                HolderLocation::Workspace {
                    monitor_idx: Some(monitor_idx),
                    ..
                },
                MonitorSet::Normal { monitors, .. },
            ) => Some(&mut monitors[monitor_idx]),
            _ => None,
        }
    }

    pub fn windows_for_output(&self, output: &Output) -> impl Iterator<Item = &W> + '_ {
        let MonitorSet::Normal { monitors, .. } = &self.monitor_set else {
            panic!()
        };

        let moving_window = self
            .interactive_move
            .as_ref()
            .and_then(|x| x.moving())
            .filter(|move_| move_.output == *output)
            .map(|move_| move_.tile.window())
            .into_iter();

        let mon = monitors.iter().find(|mon| &mon.output == output).unwrap();
        let mon_windows = mon.workspaces.iter().flat_map(|ws| ws.windows());

        // The Drawer's windows are on the output that draws the Drawer, and on no output while
        // the Drawer is not visible.
        let drawer_windows = (self.drawer.visible_output() == Some(output))
            .then(|| self.drawer.windows())
            .into_iter()
            .flatten();

        moving_window.chain(mon_windows).chain(drawer_windows)
    }

    pub fn windows_for_output_mut(&mut self, output: &Output) -> impl Iterator<Item = &mut W> + '_ {
        let MonitorSet::Normal { monitors, .. } = &mut self.monitor_set else {
            panic!()
        };

        let moving_window = self
            .interactive_move
            .as_mut()
            .and_then(|x| x.moving_mut())
            .filter(|move_| move_.output == *output)
            .map(|move_| move_.tile.window_mut())
            .into_iter();

        let mon = monitors
            .iter_mut()
            .find(|mon| &mon.output == output)
            .unwrap();
        let mon_windows = mon.workspaces.iter_mut().flat_map(|ws| ws.windows_mut());

        let drawer_windows = (self.drawer.visible_output() == Some(output))
            .then(|| self.drawer.windows_mut())
            .into_iter()
            .flatten();

        moving_window.chain(mon_windows).chain(drawer_windows)
    }

    pub fn with_windows(
        &self,
        mut f: impl FnMut(&W, Option<&Output>, Option<WorkspaceId>, WindowLayout),
    ) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            // We don't fill any positions for interactively moved windows.
            let layout = move_.tile.ipc_layout_template();
            f(move_.tile.window(), Some(&move_.output), None, layout);
        }

        match &self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    for ws in &mon.workspaces {
                        for (tile, layout) in ws.tiles_with_ipc_layouts() {
                            f(tile.window(), Some(&mon.output), Some(ws.id()), layout);
                        }
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                for ws in workspaces {
                    for (tile, layout) in ws.tiles_with_ipc_layouts() {
                        f(tile.window(), None, Some(ws.id()), layout);
                    }
                }
            }
        }

        // A Drawer window is on no workspace.
        let drawer_output = self.drawer.visible_output();
        for (tile, layout) in self.drawer.tiles_with_ipc_layouts() {
            f(tile.window(), drawer_output, None, layout);
        }
    }

    pub fn with_windows_mut(&mut self, mut f: impl FnMut(&mut W, Option<&Output>)) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            f(move_.tile.window_mut(), Some(&move_.output));
        }

        match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    for ws in &mut mon.workspaces {
                        for win in ws.windows_mut() {
                            f(win, Some(&mon.output));
                        }
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                for ws in workspaces {
                    for win in ws.windows_mut() {
                        f(win, None);
                    }
                }
            }
        }

        let drawer_output = self.drawer.visible_output().cloned();
        for win in self.drawer.windows_mut() {
            f(win, drawer_output.as_ref());
        }
    }

    /// Returns the active monitor.
    ///
    /// Actions that move the focused window or column between workspaces use
    /// `focus_target_monitor()` instead.
    fn active_monitor(&mut self) -> Option<&mut Monitor<W>> {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return None;
        };

        Some(&mut monitors[*active_monitor_idx])
    }

    pub fn active_monitor_ref(&self) -> Option<&Monitor<W>> {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &self.monitor_set
        else {
            return None;
        };

        Some(&monitors[*active_monitor_idx])
    }

    pub fn monitors(&self) -> impl Iterator<Item = &Monitor<W>> + '_ {
        let monitors = if let MonitorSet::Normal { monitors, .. } = &self.monitor_set {
            &monitors[..]
        } else {
            &[][..]
        };

        monitors.iter()
    }

    pub fn monitors_mut(&mut self) -> impl Iterator<Item = &mut Monitor<W>> + '_ {
        let monitors = if let MonitorSet::Normal { monitors, .. } = &mut self.monitor_set {
            &mut monitors[..]
        } else {
            &mut [][..]
        };

        monitors.iter_mut()
    }

    pub fn monitor_for_output(&self, output: &Output) -> Option<&Monitor<W>> {
        self.monitors().find(|mon| &mon.output == output)
    }

    pub fn monitor_for_output_mut(&mut self, output: &Output) -> Option<&mut Monitor<W>> {
        self.monitors_mut().find(|mon| &mon.output == output)
    }

    pub fn monitor_for_workspace(&self, workspace_name: &str) -> Option<&Monitor<W>> {
        self.monitors().find(|monitor| {
            monitor.workspaces.iter().any(|ws| {
                ws.name
                    .as_ref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(workspace_name))
            })
        })
    }

    pub fn outputs(&self) -> impl Iterator<Item = &Output> + '_ {
        self.monitors().map(|mon| &mon.output)
    }

    pub fn move_left(&mut self, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.move_left(focus);
    }

    pub fn move_right(&mut self, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.move_right(focus);
    }

    pub fn move_column_to_first(&mut self, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.move_column_to_first(focus);
    }

    pub fn move_column_to_last(&mut self, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.move_column_to_last(focus);
    }

    pub fn move_column_left_or_to_output(&mut self, output: &Output) -> bool {
        if let Some(mut target) = self.focus_target_mut() {
            if target.move_left(true) {
                return false;
            }
        }

        self.move_column_to_output(output, None, true);
        true
    }

    pub fn move_column_right_or_to_output(&mut self, output: &Output) -> bool {
        if let Some(mut target) = self.focus_target_mut() {
            if target.move_right(true) {
                return false;
            }
        }

        self.move_column_to_output(output, None, true);
        true
    }

    pub fn move_column_to_index(&mut self, index: usize, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.move_column_to_index(index, focus);
    }

    pub fn move_down(&mut self, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.move_down(focus);
    }

    pub fn move_up(&mut self, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.move_up(focus);
    }

    pub fn move_down_or_to_workspace_down(&mut self) {
        if self.drawer_has_focus() {
            // A Drawer window is on no workspace: it moves only inside its column.
            self.move_down(true);
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        monitor.move_down_or_to_workspace_down();
    }

    pub fn move_up_or_to_workspace_up(&mut self) {
        if self.drawer_has_focus() {
            // A Drawer window is on no workspace: it moves only inside its column.
            self.move_up(true);
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        monitor.move_up_or_to_workspace_up();
    }

    pub fn consume_or_expel_window_left(&mut self, window: Option<&W::Id>) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.consume_or_expel_window_left(window);
    }

    pub fn consume_or_expel_window_right(&mut self, window: Option<&W::Id>) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.consume_or_expel_window_right(window);
    }

    pub fn focus_left(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_left();
    }

    pub fn focus_right(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_right();
    }

    pub fn focus_column_first(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_column_first();
    }

    pub fn focus_column_last(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_column_last();
    }

    pub fn focus_column_right_or_first(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_column_right_or_first();
    }

    pub fn focus_column_left_or_last(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_column_left_or_last();
    }

    pub fn focus_column(&mut self, index: usize) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_column(index);
    }

    pub fn focus_window_up_or_output(&mut self, output: &Output) -> bool {
        if let Some(mut target) = self.focus_target_mut() {
            if target.focus_up() {
                return false;
            }
        }

        self.focus_output(output);
        true
    }

    pub fn focus_window_down_or_output(&mut self, output: &Output) -> bool {
        if let Some(mut target) = self.focus_target_mut() {
            if target.focus_down() {
                return false;
            }
        }

        self.focus_output(output);
        true
    }

    pub fn focus_column_left_or_output(&mut self, output: &Output) -> bool {
        if let Some(mut target) = self.focus_target_mut() {
            if target.focus_left() {
                return false;
            }
        }

        self.focus_output(output);
        true
    }

    pub fn focus_column_right_or_output(&mut self, output: &Output) -> bool {
        if let Some(mut target) = self.focus_target_mut() {
            if target.focus_right() {
                return false;
            }
        }

        self.focus_output(output);
        true
    }

    pub fn focus_window_in_column(&mut self, index: u8) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_window_in_column(index);
    }

    pub fn focus_down(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_down();
    }

    pub fn focus_up(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_up();
    }

    pub fn focus_down_or_left(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_down_or_left();
    }

    pub fn focus_down_or_right(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_down_or_right();
    }

    pub fn focus_up_or_left(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_up_or_left();
    }

    pub fn focus_up_or_right(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_up_or_right();
    }

    pub fn focus_window_or_workspace_down(&mut self) {
        if self.drawer_has_focus() {
            if !self.drawer.space_mut().focus_down() {
                self.switch_workspace_down(true);
            }
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        monitor.focus_window_or_workspace_down();
    }

    pub fn focus_window_or_workspace_up(&mut self) {
        if self.drawer_has_focus() {
            if !self.drawer.space_mut().focus_up() {
                self.switch_workspace_up(true);
            }
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        monitor.focus_window_or_workspace_up();
    }

    pub fn focus_window_top(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_window_top();
    }

    pub fn focus_window_bottom(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_window_bottom();
    }

    pub fn focus_window_down_or_top(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_window_down_or_top();
    }

    pub fn focus_window_up_or_bottom(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_window_up_or_bottom();
    }

    pub fn move_to_workspace_up(&mut self, focus: bool) {
        if self.drawer_has_focus() {
            self.move_drawer_window_out(None, DrawerMoveTarget::WorkspaceUp, focus);
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        let activate = if focus {
            ActivateWindow::Smart
        } else {
            ActivateWindow::No
        };
        monitor.move_to_workspace_up(activate);
    }

    pub fn move_to_workspace_down(&mut self, focus: bool) {
        if self.drawer_has_focus() {
            self.move_drawer_window_out(None, DrawerMoveTarget::WorkspaceDown, focus);
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        let activate = if focus {
            ActivateWindow::Smart
        } else {
            ActivateWindow::No
        };
        monitor.move_to_workspace_down(activate);
    }

    pub fn move_to_workspace(
        &mut self,
        window: Option<&W::Id>,
        idx: usize,
        activate: ActivateWindow,
    ) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        if self.is_drawer_move_source(window) {
            let activate = self.activate_drawer_window_moved_out(window, activate);
            self.move_drawer_window_out(window, DrawerMoveTarget::Workspace(idx), activate);
            return;
        }

        let monitor = if let Some(window) = window {
            let Some(HolderLocation::Workspace {
                monitor_idx: Some(mon_idx),
                ..
            }) = self.window_location(window)
            else {
                return;
            };
            let MonitorSet::Normal { monitors, .. } = &mut self.monitor_set else {
                return;
            };
            &mut monitors[mon_idx]
        } else {
            let Some(monitor) = self.focus_target_monitor() else {
                return;
            };
            monitor
        };
        monitor.move_to_workspace(window, idx, activate);
    }

    /// Moves the focused window to a new workspace right below or above the reference workspace.
    ///
    /// Without a reference, uses the active workspace. A reference without an output means the
    /// active output.
    pub fn move_to_new_workspace(
        &mut self,
        reference: Option<(Option<Output>, usize)>,
        below: bool,
        focus: bool,
    ) {
        let Some((output, idx)) = self.add_workspace_for_move(reference, below) else {
            return;
        };

        let activate = if focus {
            ActivateWindow::Smart
        } else {
            ActivateWindow::No
        };

        if let Some(output) = output {
            self.move_to_output(None, &output, Some(idx), activate);
        } else if self.drawer_has_focus() {
            self.move_drawer_window_out(None, DrawerMoveTarget::Workspace(idx), focus);
        } else {
            // This animates the window and the view the same way as move-window-to-workspace,
            // since the new workspace is a regular workspace by now.
            let Some(monitor) = self.focus_target_monitor() else {
                return;
            };
            monitor.move_to_workspace(None, idx, activate);
        }
    }

    /// Moves the focused column to a new workspace right below or above the reference workspace.
    ///
    /// Without a reference, uses the active workspace. A reference without an output means the
    /// active output.
    pub fn move_column_to_new_workspace(
        &mut self,
        reference: Option<(Option<Output>, usize)>,
        below: bool,
        focus: bool,
    ) {
        let Some((output, idx)) = self.add_workspace_for_move(reference, below) else {
            return;
        };

        if let Some(output) = output {
            self.move_column_to_output(&output, Some(idx), focus);
        } else if self.drawer_has_focus() {
            self.move_drawer_column_out(DrawerMoveTarget::Workspace(idx), focus);
        } else {
            let Some(monitor) = self.focus_target_monitor() else {
                return;
            };
            monitor.move_column_to_workspace(idx, focus);
        }
    }

    /// Adds a workspace right below or above the reference workspace to move the focused window
    /// or column to.
    ///
    /// Returns the workspace's output (`None` for the active output) and index, or `None` if
    /// there's nothing to move.
    fn add_workspace_for_move(
        &mut self,
        reference: Option<(Option<Output>, usize)>,
        below: bool,
    ) -> Option<(Option<Output>, usize)> {
        if let Some(InteractiveMoveState::Moving(_)) = &self.interactive_move {
            return None;
        }

        // Check this before adding a workspace so that we don't leave a stray empty one.
        self.focus_target()?.active_window()?;

        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return None;
        };

        let (mon_idx, ref_idx) = match reference {
            Some((Some(output), ref_idx)) => {
                let mon_idx = monitors.iter().position(|mon| mon.output == output)?;
                (mon_idx, ref_idx)
            }
            Some((None, ref_idx)) => (*active_monitor_idx, ref_idx),
            None => {
                let mon_idx = *active_monitor_idx;
                (mon_idx, monitors[mon_idx].active_workspace_idx)
            }
        };

        let mon = &mut monitors[mon_idx];
        let ref_idx = ref_idx.min(mon.workspaces.len() - 1);
        let idx = if below { ref_idx + 1 } else { ref_idx };
        let new_idx = mon.add_or_reuse_empty_workspace_at(idx);

        let output = (mon_idx != *active_monitor_idx).then(|| mon.output.clone());
        Some((output, new_idx))
    }

    pub fn move_column_to_workspace_up(&mut self, activate: bool) {
        if self.drawer_has_focus() {
            self.move_drawer_column_out(DrawerMoveTarget::WorkspaceUp, activate);
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        monitor.move_column_to_workspace_up(activate);
    }

    pub fn move_column_to_workspace_down(&mut self, activate: bool) {
        if self.drawer_has_focus() {
            self.move_drawer_column_out(DrawerMoveTarget::WorkspaceDown, activate);
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        monitor.move_column_to_workspace_down(activate);
    }

    pub fn move_column_to_workspace(&mut self, idx: usize, activate: bool) {
        if self.drawer_has_focus() {
            self.move_drawer_column_out(DrawerMoveTarget::Workspace(idx), activate);
            return;
        }

        let Some(monitor) = self.focus_target_monitor() else {
            return;
        };
        monitor.move_column_to_workspace(idx, activate);
    }

    pub fn switch_workspace_up(&mut self, animate: bool) {
        let Some(monitor) = self.active_monitor() else {
            return;
        };
        monitor.switch_workspace_up(animate);
    }

    pub fn switch_workspace_down(&mut self, animate: bool) {
        let Some(monitor) = self.active_monitor() else {
            return;
        };
        monitor.switch_workspace_down(animate);
    }

    pub fn switch_workspace(&mut self, idx: usize, animate: bool) {
        let Some(monitor) = self.active_monitor() else {
            return;
        };
        monitor.switch_workspace(idx, animate);
    }

    pub fn switch_workspace_auto_back_and_forth(&mut self, idx: usize, animate: bool) {
        let Some(monitor) = self.active_monitor() else {
            return;
        };
        monitor.switch_workspace_auto_back_and_forth(idx, animate);
    }

    pub fn switch_workspace_previous(&mut self, animate: bool) {
        let Some(monitor) = self.active_monitor() else {
            return;
        };
        monitor.switch_workspace_previous(animate);
    }

    pub fn consume_into_column(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.consume_into_column();
    }

    pub fn expel_from_column(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.expel_from_column();
    }

    pub fn swap_window_in_direction(&mut self, direction: ScrollDirection, focus: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.swap_window_in_direction(direction, focus);
    }

    pub fn toggle_column_tabbed_display(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.toggle_column_tabbed_display();
    }

    pub fn set_column_display(&mut self, display: ColumnDisplay) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.set_column_display(display);
    }

    pub fn center_column(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.center_column();
    }

    pub fn center_window(&mut self, id: Option<&W::Id>) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if id.is_none() || id == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(id) else {
            return;
        };
        holder.center_window(id);
    }

    pub fn center_visible_columns(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.center_visible_columns();
    }

    pub fn focus(&self) -> Option<&W> {
        self.focus_with_output().map(|(win, _out)| win)
    }

    pub fn focus_with_output(&self) -> Option<(&W, &Output)> {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            return Some((move_.tile.window(), &move_.output));
        }

        let target = self.focus_target()?;
        target.active_window().zip(target.output())
    }

    /// Returns the rectangle that the focused window is shown at on the active output, in
    /// output coordinates.
    ///
    /// Returns `None` when there is no focused window, and while the overview is open.
    pub fn focused_window_visual_rectangle(&self) -> Option<Rectangle<f64, Logical>> {
        let mon = self.active_monitor_ref()?;

        if self.drawer_has_focus() {
            if self.overview_open {
                return None;
            }
            return self.drawer.active_window_visual_rectangle();
        }

        mon.active_window_visual_rectangle()
    }

    pub fn interactive_moved_window_under(
        &self,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<(&W, HitType)> {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.output == *output {
                if self.overview_progress.is_some() {
                    let zoom = self.overview_zoom();
                    let tile_pos = move_.tile_render_location(zoom);
                    let pos_within_tile = (pos_within_output - tile_pos).downscale(zoom);
                    // During the overview animation, we cannot do input hits because we cannot
                    // really represent scaled windows properly.
                    let (win, hit) =
                        HitType::hit_tile(&move_.tile, Point::from((0., 0.)), pos_within_tile)?;
                    Some((win, hit.to_activate()))
                } else {
                    let tile_pos = move_.tile_render_location(1.);
                    HitType::hit_tile(&move_.tile, tile_pos, pos_within_output)
                }
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Returns where the Drawer is in the stacking order of the given output now.
    ///
    /// Returns `None` when the output does not show the Drawer. Drawing and hit-testing both
    /// take the order from here.
    pub fn drawer_place(&self, output: &Output) -> Option<DrawerPlace> {
        if !self.drawer.is_visible() || !self.is_drawer_layer_shown(output) {
            return None;
        }

        // The same condition as the one that makes workspace window hits activation-only.
        if self.overview_progress.is_some() {
            Some(DrawerPlace::AboveWorkspaces)
        } else {
            Some(DrawerPlace::BelowFloating)
        }
    }

    /// Returns whether the given output shows what belongs to the Drawer: the Drawer itself
    /// while it is open or sliding, and the urgent line of the closed Drawer.
    ///
    /// This is the rule for floating windows, applied to the output: a fullscreen workspace
    /// window that has focus hides the Drawer, as it hides the bar. The Drawer shows over that
    /// window while the Drawer has focus. A Drawer hidden this way stays open.
    pub fn is_drawer_layer_shown(&self, output: &Output) -> bool {
        if self.drawer.output() != Some(output) {
            return false;
        }
        let Some(mon) = self.monitor_for_output(output) else {
            return false;
        };

        self.drawer_has_focus() || !mon.render_above_top_layer()
    }

    /// Returns whether the given output shows the Drawer now.
    #[cfg(test)]
    pub fn is_drawer_shown(&self, output: &Output) -> bool {
        self.drawer_place(output).is_some()
    }

    /// Returns what the layout has on top at the given point of the output: a workspace window,
    /// or the Drawer.
    ///
    /// The order matches the order of drawing: see `DrawerPlace`.
    pub fn hit_under(
        &self,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<LayoutHit<'_, W>> {
        let mon = self.monitor_for_output(output)?;

        let window = |(window, hit)| LayoutHit::Window(window, hit);
        let drawer = || self.drawer.hit(pos_within_output).map(LayoutHit::Drawer);

        match self.drawer_place(output) {
            None => mon.window_under(pos_within_output).map(window),
            Some(DrawerPlace::AboveWorkspaces) => {
                drawer().or_else(|| mon.window_under(pos_within_output).map(window))
            }
            Some(DrawerPlace::BelowFloating) => mon
                .floating_window_under(pos_within_output)
                .map(window)
                .or_else(drawer)
                .or_else(|| mon.scrolling_window_under(pos_within_output).map(window)),
        }
    }

    /// Returns what the Drawer has under the given point of the output.
    ///
    /// Returns `None` when the Drawer is not on top at the point: it is not shown on this
    /// output, the point is beside it, or a floating workspace window covers it there.
    pub fn drawer_under(
        &self,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<DrawerHit<'_, W>> {
        match self.hit_under(output, pos_within_output)? {
            LayoutHit::Drawer(hit) => Some(hit),
            LayoutHit::Window(..) => None,
        }
    }

    /// Returns the window under the cursor and the hit type.
    ///
    /// Returns `None` where the Drawer's panel is on top with no window on it.
    pub fn window_under(
        &self,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<(&W, HitType)> {
        match self.hit_under(output, pos_within_output)? {
            LayoutHit::Window(window, hit) => Some((window, hit)),
            LayoutHit::Drawer(DrawerHit::Window(window, hit)) => Some((window, hit)),
            LayoutHit::Drawer(DrawerHit::Panel) => None,
        }
    }

    pub fn resize_edges_under(
        &self,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<ResizeEdge> {
        // Only the window that is on top at the point can be resized from there.
        match self.hit_under(output, pos_within_output)? {
            LayoutHit::Window(..) => {
                let mon = self.monitor_for_output(output)?;
                mon.resize_edges_under(pos_within_output)
            }
            LayoutHit::Drawer(DrawerHit::Window(..)) => {
                self.drawer.resize_edges_under(pos_within_output)
            }
            LayoutHit::Drawer(DrawerHit::Panel) => None,
        }
    }

    pub fn workspace_under(
        &self,
        extended_bounds: bool,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<&Workspace<W>> {
        if self
            .interactive_moved_window_under(output, pos_within_output)
            .is_some()
        {
            return None;
        }

        if self.drawer_under(output, pos_within_output).is_some() {
            return None;
        }

        let mon = self.monitor_for_output(output)?;
        if extended_bounds {
            mon.workspace_under(pos_within_output).map(|(ws, _)| ws)
        } else {
            mon.workspace_under_narrow(pos_within_output)
        }
    }

    pub fn overview_zoom(&self) -> f64 {
        let progress = self.overview_progress.as_ref().map(|p| p.value());
        compute_overview_zoom(&self.options, progress)
    }

    #[cfg(test)]
    fn verify_invariants(&self) {
        use std::collections::HashSet;

        use approx::assert_abs_diff_eq;

        let zoom = self.overview_zoom();

        let images = &self.options.background_images;
        let own_images = &self.options.workspace_background_images;
        for (mon, idx, ws) in self.workspaces() {
            let own = own_images
                .iter()
                .find(|(name, _)| ws.name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
                .map(|(_, image)| image);
            let expected = match mon {
                Some(_) if own.is_some() => own,
                Some(_) if !images.is_empty() => Some(&images[idx % images.len()]),
                _ => None,
            };
            assert_eq!(
                ws.background_image().map(Rc::as_ptr),
                expected.map(Rc::as_ptr),
                "workspace {:?} at position {idx} must have its own background image, or else \
                 the one for its position, and no image without an output",
                ws.name(),
            );
        }

        let viewpoints = &self.options.scene_viewpoints;
        let own_viewpoints = &self.options.workspace_viewpoints;
        for (mon, idx, ws) in self.workspaces() {
            let Some(mon) = mon else { continue };
            let own = own_viewpoints
                .iter()
                .find(|(name, _)| ws.name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
                .map(|(_, viewpoint)| viewpoint);
            let for_position = |position: usize| {
                (!viewpoints.is_empty()).then(|| &viewpoints[position % viewpoints.len()])
            };
            assert_eq!(
                mon.viewpoint_at(idx as i64),
                own.or(for_position(idx)).map(String::as_str),
                "workspace {:?} at position {idx} must have its own Viewpoint, or else the one \
                 for its position",
                ws.name(),
            );

            // The positions past the last workspace keep the Viewpoints of the list.
            let past = idx + mon.workspaces.len();
            assert_eq!(
                mon.viewpoint_at(past as i64),
                for_position(past).map(String::as_str),
                "position {past} has no workspace and must have the Viewpoint of the list",
            );
        }

        let mut move_win_id = None;
        if let Some(state) = &self.interactive_move {
            match state {
                InteractiveMoveState::Starting {
                    window_id,
                    pointer_delta: _,
                    pointer_ratio_within_window: _,
                } => {
                    assert!(
                        self.has_window(window_id),
                        "interactive move must be on an existing window"
                    );
                    move_win_id = Some(window_id.clone());
                }
                InteractiveMoveState::Moving(move_) => {
                    assert_eq!(self.clock, move_.tile.clock);
                    assert!(move_.tile.window().pending_sizing_mode().is_normal());

                    move_.tile.verify_invariants();

                    let scale = move_.output.current_scale().fractional_scale();
                    let options = Options::clone(&self.options)
                        .with_merged_layout(move_.output_config.as_ref())
                        .with_merged_layout(move_.workspace_config.as_ref().map(|(_, c)| c))
                        .adjusted_for_scale(scale);
                    assert_eq!(
                        &*move_.tile.options, &options,
                        "interactive moved tile options must be \
                         base options adjusted for output scale"
                    );

                    let tile_pos = move_.tile_render_location(zoom);
                    let rounded_pos = tile_pos.to_physical_precise_round(scale).to_logical(scale);

                    // Tile position must be rounded to physical pixels.
                    assert_abs_diff_eq!(tile_pos.x, rounded_pos.x, epsilon = 1e-5);
                    assert_abs_diff_eq!(tile_pos.y, rounded_pos.y, epsilon = 1e-5);

                    if let Some(alpha) = &move_.tile.alpha_animation {
                        if move_.is_floating {
                            assert_eq!(
                                alpha.anim.to(),
                                1.,
                                "interactively moved floating tile can animate alpha only to 1"
                            );

                            assert!(
                                !alpha.hold_after_done,
                                "interactively moved floating tile \
                                 cannot have held alpha animation"
                            );
                        } else {
                            assert_ne!(
                                alpha.anim.to(),
                                1.,
                                "interactively moved scrolling tile must animate alpha to not 1"
                            );

                            assert!(
                                alpha.hold_after_done,
                                "interactively moved scrolling tile \
                                 must have held alpha animation"
                            );
                        }
                    }
                }
            }
        }

        // Checked before the Drawer's own invariants, which assume it.
        //
        // Windowed fullscreen is committed only when the client acks it, and a window moved into
        // the Drawer while fullscreen stays committed fullscreen until its client commits, so
        // only the pending state is certain.
        for win in self.drawer.windows() {
            assert!(
                !win.pending_sizing_mode().is_fullscreen(),
                "a Drawer window must not be pending true fullscreen"
            );
        }
        self.drawer
            .verify_invariants(&self.clock, &self.options, move_win_id.as_ref());
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.opened_drawer {
                assert!(
                    self.drawer.is_open(),
                    "the Drawer that an interactive move opened must be open: \
                     opening or closing it by other means takes it from the move"
                );
            }
        }
        if self.focus_target == FocusTarget::Drawer {
            assert!(
                self.drawer.is_open(),
                "the Drawer can have focus only while it is open"
            );
            assert!(
                self.drawer.active_window().is_some(),
                "the Drawer can have focus only while it holds a window"
            );
        }
        assert_eq!(
            matches!(self.focus_target(), Some(HolderRef::Drawer { .. })),
            self.drawer_has_focus(),
            "actions on the focused window must act on the Drawer exactly while it has focus"
        );
        for mon in self.monitors() {
            let inset = if self.drawer.output() == Some(mon.output()) {
                self.drawer.view_inset()
            } else {
                ViewInset::default()
            };
            assert_eq!(
                mon.view_inset(),
                inset,
                "only the open Drawer's output must have a view inset, of the Drawer's width"
            );
        }
        assert_eq!(
            self.drawer.output(),
            self.active_output(),
            "the Drawer must be on the active output"
        );
        for win in self.drawer.windows() {
            let id = win.id();
            assert!(
                !self.workspaces().any(|(_, _, ws)| ws.has_window(id)),
                "a Drawer window must be on no workspace"
            );
            if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
                assert!(
                    move_.tile.window().id() != id,
                    "the interactively moved window must not be in the Drawer"
                );
            }
        }

        let mut seen_workspace_id = HashSet::new();
        let mut seen_workspace_name = Vec::<String>::new();

        let (monitors, &primary_idx, &active_monitor_idx) = match &self.monitor_set {
            MonitorSet::Normal {
                monitors,
                primary_idx,
                active_monitor_idx,
            } => (monitors, primary_idx, active_monitor_idx),
            MonitorSet::NoOutputs { workspaces } => {
                for workspace in workspaces {
                    assert!(
                        workspace.has_windows_or_name(),
                        "with no outputs there cannot be empty unnamed workspaces"
                    );

                    assert_eq!(self.clock, workspace.clock);

                    assert_eq!(
                        workspace.base_options, self.options,
                        "workspace base options must be synchronized with layout"
                    );

                    assert!(
                        seen_workspace_id.insert(workspace.id()),
                        "workspace id must be unique"
                    );

                    if let Some(name) = &workspace.name {
                        assert!(
                            !seen_workspace_name
                                .iter()
                                .any(|n| n.eq_ignore_ascii_case(name)),
                            "workspace name must be unique"
                        );
                        seen_workspace_name.push(name.clone());
                    }

                    workspace.verify_invariants(move_win_id.as_ref());
                }

                return;
            }
        };

        assert!(primary_idx < monitors.len());
        assert!(active_monitor_idx < monitors.len());

        let mut saw_view_offset_gesture = false;

        for (idx, monitor) in monitors.iter().enumerate() {
            assert_eq!(self.clock, monitor.clock);
            assert_eq!(
                monitor.base_options, self.options,
                "monitor base options must be synchronized with layout"
            );

            assert_eq!(self.overview_open, monitor.overview_open);
            assert_eq!(
                self.overview_progress.as_ref().map(|p| p.value()),
                monitor.overview_progress_value()
            );

            monitor.verify_invariants();

            for workspace in &monitor.workspaces {
                let preferred =
                    workspace.find_preferred_output(monitors.iter().map(|monitor| &monitor.output));
                let Some(preferred_idx) = preferred else {
                    assert_eq!(
                        idx, primary_idx,
                        "workspace without a connected output candidate must be on the primary monitor"
                    );
                    continue;
                };
                assert_eq!(
                    idx, preferred_idx,
                    "workspace must be on its preferred connected output"
                );
            }

            for workspace in &monitor.workspaces {
                assert!(
                    seen_workspace_id.insert(workspace.id()),
                    "workspace id must be unique"
                );

                if let Some(name) = &workspace.name {
                    assert!(
                        !seen_workspace_name
                            .iter()
                            .any(|n| n.eq_ignore_ascii_case(name)),
                        "workspace name must be unique"
                    );
                    seen_workspace_name.push(name.clone());
                }

                workspace.verify_invariants(move_win_id.as_ref());

                let has_view_offset_gesture = workspace.scrolling().view_offset().is_gesture();
                if self.dnd.is_some() || self.interactive_move.is_some() {
                    // We'd like to check that all workspaces have the gesture here, furthermore we
                    // want to check that they have the gesture only if the interactive move
                    // targets the scrolling layout. However, we cannot do that because we start
                    // and stop the gesture lazily. Otherwise the gesture code would pollute a lot
                    // of places like adding new workspaces, implicitly moving windows between
                    // floating and tiling on fullscreen, etc.
                    //
                    // assert!(
                    //     has_view_offset_gesture,
                    //     "during an interactive move in the scrolling layout, \
                    //      all workspaces should be in a view offset gesture"
                    // );
                } else if saw_view_offset_gesture {
                    assert!(
                        !has_view_offset_gesture,
                        "only one workspace can have an ongoing view offset gesture"
                    );
                }
                saw_view_offset_gesture = has_view_offset_gesture;
            }
        }
    }

    pub fn advance_animations(&mut self) {
        let _span = tracy_client::span!("Layout::advance_animations");

        let mut dnd_scroll = None;
        let mut is_dnd = false;
        if let Some(dnd) = &self.dnd {
            dnd_scroll = Some((dnd.output.clone(), dnd.pointer_pos_within_output, true));
            is_dnd = true;
        }

        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            move_.tile.advance_animations();

            if dnd_scroll.is_none() {
                dnd_scroll = Some((
                    move_.output.clone(),
                    move_.pointer_pos_within_output,
                    !move_.is_floating,
                ));
            }
        }

        let is_overview_open = self.overview_open;

        // A window held at the closed Drawer's edge opens the Drawer, and does not scroll the
        // workspace below.
        let is_at_closed_drawer_edge = self.advance_drawer_hold();

        // Scroll the view if needed.
        if let Some((output, pos_within_output, is_scrolling)) = dnd_scroll {
            // The Drawer hides the workspace windows below it from the DnD hold.
            let is_over_drawer = self.drawer_under(&output, pos_within_output).is_some();

            // Over the Drawer, a held window scrolls the Drawer's columns, not the workspace
            // below.
            let drawer_scrolled = is_scrolling
                && is_over_drawer
                && self.drawer.dnd_scroll_gesture_scroll(pos_within_output);

            if let Some(mon) = self.monitor_for_output_mut(&output) {
                let mut scrolled = drawer_scrolled;

                let zoom = mon.overview_zoom();
                scrolled |= mon.dnd_scroll_gesture_scroll(pos_within_output, 1. / zoom);

                if is_scrolling && !is_over_drawer && !is_at_closed_drawer_edge {
                    if let Some((ws, geo)) = mon.workspace_under(pos_within_output) {
                        let idx = mon.idx_of_ws(ws.id()).unwrap();
                        let ws = &mut mon.workspaces[idx];
                        // As far as the DnD scroll gesture is concerned, the workspace spans across
                        // the whole monitor horizontally.
                        let ws_pos = Point::from((0., geo.loc.y));
                        scrolled |=
                            ws.dnd_scroll_gesture_scroll(pos_within_output - ws_pos, 1. / zoom);
                    }
                }

                if scrolled {
                    // Don't trigger DnD hold while scrolling.
                    if let Some(dnd) = &mut self.dnd {
                        dnd.hold = None;
                    }
                } else if is_dnd {
                    let target = mon
                        .window_under(pos_within_output)
                        .map(|(win, _)| DndHoldTarget::Window(win.id().clone()))
                        .or_else(|| {
                            mon.workspace_under_narrow(pos_within_output)
                                .map(|ws| DndHoldTarget::Workspace(ws.id()))
                        })
                        .filter(|_| !is_over_drawer);

                    let dnd = self.dnd.as_mut().unwrap();
                    if let Some(target) = target {
                        let now = self.clock.now_unadjusted();
                        let start_time = if let Some(hold) = &mut dnd.hold {
                            if hold.target != target {
                                hold.start_time = now;
                            }
                            hold.target = target;
                            hold.start_time
                        } else {
                            let hold = dnd.hold.insert(DndHold {
                                start_time: now,
                                target,
                            });
                            hold.start_time
                        };

                        // Delay copied from gnome-shell.
                        let delay = Duration::from_millis(750);
                        if delay <= now.saturating_sub(start_time) {
                            let hold = dnd.hold.take().unwrap();

                            // Synchronize workspace switch to overview close to get a monotonic
                            // animation.
                            let config = is_overview_open
                                .then_some(self.options.animations.overview_open_close.0);

                            let mon = self.monitor_for_output_mut(&output).unwrap();

                            let ws_idx = match hold.target {
                                DndHoldTarget::Window(id) => mon
                                    .workspaces
                                    .iter_mut()
                                    .position(|ws| ws.activate_window(&id))
                                    .unwrap(),
                                DndHoldTarget::Workspace(id) => mon.idx_of_ws(id).unwrap(),
                            };

                            mon.dnd_scroll_gesture_end();
                            mon.activate_workspace_with_anim_config(ws_idx, config);

                            self.focus_output(&output);

                            if is_overview_open {
                                self.close_overview();
                            }
                        }
                    } else {
                        // No target, reset the hold timer.
                        dnd.hold = None;
                    }
                }
            }
        }

        if let Some(OverviewProgress::Animation(anim)) = &mut self.overview_progress {
            if anim.is_done() {
                if self.overview_open {
                    self.overview_progress = Some(OverviewProgress::Open);
                } else {
                    self.overview_progress = None;
                }
            }
        }

        match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    mon.set_overview_progress(self.overview_progress.as_ref());
                    mon.advance_animations();
                }
            }
            MonitorSet::NoOutputs { workspaces, .. } => {
                for ws in workspaces {
                    ws.advance_animations();
                }
            }
        }

        self.drawer.advance_animations();
    }

    pub fn are_animations_ongoing(&self, output: Option<&Output>) -> bool {
        // Keep advancing animations if we might need to scroll the view.
        if let Some(dnd) = &self.dnd {
            if output.is_none_or(|output| *output == dnd.output) {
                return true;
            }
        }

        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if output.is_none_or(|output| *output == move_.output) {
                if move_.tile.are_animations_ongoing() {
                    return true;
                }

                // Keep advancing animations if we might need to scroll the view.
                if !move_.is_floating || self.overview_open {
                    return true;
                }
            }
        }

        if self
            .overview_progress
            .as_ref()
            .is_some_and(|p| p.is_animation())
        {
            return true;
        }

        for mon in self.monitors() {
            if output.is_some_and(|output| mon.output != *output) {
                continue;
            }

            if mon.are_animations_ongoing() {
                return true;
            }
        }

        if output.is_none_or(|output| self.drawer.output() == Some(output))
            && self.drawer.are_animations_ongoing()
        {
            return true;
        }

        false
    }

    pub fn update_render_elements(&mut self, output: Option<&Output>) {
        let _span = tracy_client::span!("Layout::update_render_elements");

        self.update_render_elements_time = self.clock.now();

        let zoom = self.overview_zoom();
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if output.is_none_or(|output| move_.output == *output) {
                let pos_within_output = move_.tile_render_location(zoom);

                // We're not on any specific workspace so we can't compute a "workspace view" rect.
                // Let's instead compute a rect relative to the output.
                //
                // FIXME: we could make the colors match up better in the overview by figuring out
                // where a centered workspace would currently be, and computing the view rect
                // against that. Since most of the time the dragged window will be on a centered
                // workspace.
                let view_rect =
                    Rectangle::new(pos_within_output.upscale(-1.), output_size(&move_.output))
                        .downscale(zoom);

                move_.tile.update_render_elements(true, view_rect);
            }
        }

        self.update_insert_hint(output);

        let workspace_is_active = self.is_focus_target_active(FocusTarget::Workspace);

        if output.is_none_or(|output| self.drawer.output() == Some(output)) {
            let is_active = self.is_focus_target_active(FocusTarget::Drawer);
            self.drawer.update_render_elements(is_active);
        }

        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            if output.is_some() {
                error!("update_render_elements called with no monitors but Some output");
            }
            return;
        };

        for (idx, mon) in monitors.iter_mut().enumerate() {
            if output.is_none_or(|output| mon.output == *output) {
                let is_active = workspace_is_active && idx == *active_monitor_idx;
                mon.set_overview_progress(self.overview_progress.as_ref());
                mon.update_render_elements(is_active);
            }
        }
    }

    pub fn update_shaders(&mut self) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            move_.tile.update_shaders();
        }

        match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    mon.update_shaders();
                }
            }
            MonitorSet::NoOutputs { workspaces, .. } => {
                for ws in workspaces {
                    ws.update_shaders();
                }
            }
        }

        self.drawer.update_shaders();
    }

    fn update_insert_hint(&mut self, output: Option<&Output>) {
        let _span = tracy_client::span!("Layout::update_insert_hint");

        for mon in self.monitors_mut() {
            mon.insert_hint = None;
        }
        self.drawer.insert_hint = None;

        let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move else {
            return;
        };
        if output.is_some_and(|out| &move_.output != out) {
            return;
        }

        let _span = tracy_client::span!("Layout::update_insert_hint::update");

        let Some(target) = self.interactive_move_drop_target(move_) else {
            return;
        };

        // A new workspace has no columns for the hint to round its corners to.
        let corner_radius = if matches!(
            target,
            MoveDropTarget::Workspace {
                workspace: InsertWorkspace::NewAt(_),
                ..
            }
        ) {
            CornerRadius::default()
        } else {
            let border_width = move_.tile.effective_border_width().unwrap_or(0.);
            move_
                .tile
                .window()
                .geometry_corner_radius()
                .expanded_by(border_width as f32)
        };

        match target {
            MoveDropTarget::Drawer(position) => {
                self.drawer.insert_hint = Some(DrawerInsertHint {
                    position,
                    corner_radius,
                });
            }
            MoveDropTarget::Workspace {
                workspace,
                position,
                ..
            } => {
                let output = move_.output.clone();
                if let Some(mon) = self.monitor_for_output_mut(&output) {
                    mon.insert_hint = Some(InsertHint {
                        workspace,
                        position,
                        corner_radius,
                    });
                }
            }
        }
    }

    /// Returns where a tiled window dropped at the point of the output would go among the
    /// columns of the Drawer.
    ///
    /// Returns `None` when the Drawer takes no drop there: the output does not show it, it is
    /// closed, or the point is beside it.
    ///
    /// The Drawer is not zoomed in the overview, so the point is in output coordinates in the
    /// normal view and in the overview alike.
    fn drawer_insert_position(
        &self,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<InsertPosition> {
        if !self.is_drawer_layer_shown(output) {
            return None;
        }

        self.drawer.insert_position(pos_within_output)
    }

    /// Returns where the interactively moved window lands if it is dropped now.
    ///
    /// The insert hint and the drop both use this, so the hint shows where the window goes.
    ///
    /// Returns `None` when the output that the window is dragged over is gone.
    fn interactive_move_drop_target(
        &self,
        move_: &InteractiveMoveData<W>,
    ) -> Option<MoveDropTarget> {
        let pos = move_.pointer_pos_within_output;

        // The Drawer is above the workspaces, so it comes first. A floating window stays
        // floating on a workspace: the Drawer takes tiled windows only.
        if !move_.is_floating {
            if let Some(position) = self.drawer_insert_position(&move_.output, pos) {
                return Some(MoveDropTarget::Drawer(position));
            }
        }

        let mon = self.monitor_for_output(&move_.output)?;
        let zoom = mon.overview_zoom();

        let (workspace, geo) = mon.insert_position(pos);
        let position = if move_.is_floating {
            InsertPosition::Floating
        } else {
            match workspace {
                InsertWorkspace::Existing(ws_id) => {
                    let ws_idx = mon.idx_of_ws(ws_id).unwrap();
                    let pos_within_workspace = (pos - geo.loc).downscale(zoom);
                    mon.workspaces[ws_idx].scrolling_insert_position(pos_within_workspace)
                }
                InsertWorkspace::NewAt(_) => InsertPosition::NewColumn(0),
            }
        };

        Some(MoveDropTarget::Workspace {
            workspace,
            geo,
            position,
        })
    }

    /// Locks the view of every workspace and of the Drawer for a drag-and-drop or a tiled
    /// interactive move, so that the view scrolls only when the pointer is held at its edge.
    fn dnd_scroll_gesture_begin_on_spaces(&mut self) {
        for ws in self.workspaces_mut() {
            ws.dnd_scroll_gesture_begin();
        }
        self.drawer.space_mut().dnd_scroll_gesture_begin();
    }

    /// Unlocks the view of every workspace and of the Drawer.
    fn dnd_scroll_gesture_end_on_spaces(&mut self) {
        for ws in self.workspaces_mut() {
            ws.dnd_scroll_gesture_end();
        }
        self.drawer.space_mut().dnd_scroll_gesture_end();
    }

    pub fn ensure_named_workspace(&mut self, ws_config: &WorkspaceConfig) {
        if self.find_workspace_by_name(&ws_config.name.0).is_some() {
            return;
        }

        let clock = self.clock.clone();
        let options = self.options.clone();

        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                primary_idx,
                active_monitor_idx,
            } => {
                let mon_idx = if ws_config.open_on_output.is_empty() {
                    *active_monitor_idx
                } else {
                    ws_config
                        .open_on_output
                        .iter()
                        .find_map(|name| {
                            monitors
                                .iter()
                                .position(|monitor| output_matches_name(&monitor.output, name))
                        })
                        .unwrap_or(*primary_idx)
                };
                let mon = &mut monitors[mon_idx];

                let ws = Workspace::new_with_config(
                    mon.output.clone(),
                    Some(ws_config.clone()),
                    clock,
                    options,
                );
                mon.insert_workspace(ws, 0, false);
            }
            MonitorSet::NoOutputs { workspaces } => {
                let ws =
                    Workspace::new_with_config_no_outputs(Some(ws_config.clone()), clock, options);
                workspaces.insert(0, ws);
            }
        }
    }

    pub fn update_config(&mut self, config: &Config) {
        // Update workspace-specific config for all named workspaces.
        for ws in self.workspaces_mut() {
            let Some(name) = ws.name() else { continue };
            if let Some(config) = config.workspaces.iter().find(|w| &w.name.0 == name) {
                ws.update_layout_config(config.layout.clone().map(|x| x.0));
            }
        }

        // The config holds only the paths of the background images. The loaded images are set
        // through set_background_images() and set_workspace_background_images().
        self.update_options(Options {
            background_images: self.options.background_images.clone(),
            workspace_background_images: self.options.workspace_background_images.clone(),
            ..Options::from_config(config)
        });
    }

    /// Sets the background images for workspaces, by workspace position.
    pub fn set_background_images(&mut self, images: Vec<Rc<BackgroundImage>>) {
        if self.options.background_images == images {
            return;
        }

        self.update_options(Options {
            background_images: images,
            ..Options::clone(&self.options)
        });
    }

    /// Returns the first Viewpoint name of the config that is not the name of one of
    /// `viewpoints`, which keeps a Scene with these Viewpoints off every output.
    pub fn unknown_scene_viewpoint(&self, viewpoints: &[Viewpoint]) -> Option<&str> {
        self.options.unknown_scene_viewpoint(viewpoints)
    }

    pub fn background_images(&self) -> &[Rc<BackgroundImage>] {
        &self.options.background_images
    }

    /// Sets the own background images of named workspaces, by workspace name.
    ///
    /// A workspace whose name is in the list shows that image at every position in place of the
    /// image for its position. This holds for a workspace that gets the name later, too.
    pub fn set_workspace_background_images(&mut self, images: Vec<(String, Rc<BackgroundImage>)>) {
        if self.options.workspace_background_images == images {
            return;
        }

        self.update_options(Options {
            workspace_background_images: images,
            ..Options::clone(&self.options)
        });
    }

    pub fn workspace_background_images(&self) -> &[(String, Rc<BackgroundImage>)] {
        &self.options.workspace_background_images
    }

    fn update_options(&mut self, options: Options) {
        let options = Rc::new(options);

        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            let view_size = output_size(&move_.output);
            let scale = move_.output.current_scale().fractional_scale();
            let options = Options::clone(&options)
                .with_merged_layout(move_.output_config.as_ref())
                .with_merged_layout(move_.workspace_config.as_ref().map(|(_, c)| c))
                .adjusted_for_scale(scale);
            move_.tile.update_config(view_size, scale, Rc::new(options));
        }

        match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                for mon in monitors {
                    mon.update_config(options.clone());
                }
            }
            MonitorSet::NoOutputs { workspaces } => {
                for ws in workspaces {
                    ws.update_config(options.clone());
                }
            }
        }

        self.drawer.update_config(options.clone());
        self.update_drawer_view_inset(None);

        self.options = options;
    }

    pub fn toggle_width(&mut self, forwards: bool) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.toggle_width(forwards);
    }

    pub fn toggle_window_width(&mut self, window: Option<&W::Id>, forwards: bool) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.toggle_window_width(window, forwards);
    }

    pub fn toggle_window_height(&mut self, window: Option<&W::Id>, forwards: bool) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.toggle_window_height(window, forwards);
    }

    pub fn toggle_full_width(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.toggle_full_width();
    }

    pub fn set_column_width(&mut self, change: SizeChange) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.set_column_width(change);
    }

    pub fn set_window_width(&mut self, window: Option<&W::Id>, change: SizeChange) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.set_window_width(window, change);
    }

    pub fn set_window_height(&mut self, window: Option<&W::Id>, change: SizeChange) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.set_window_height(window, change);
    }

    pub fn reset_window_height(&mut self, window: Option<&W::Id>) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.reset_window_height(window);
    }

    pub fn expand_column_to_available_width(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.expand_column_to_available_width();
    }

    pub fn toggle_window_floating(&mut self, window: Option<&W::Id>) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                move_.is_floating = !move_.is_floating;

                // When going to floating, restore the floating window size.
                if move_.is_floating {
                    let floating_size = move_.tile.floating_window_size;
                    let win = move_.tile.window_mut();
                    let mut size =
                        floating_size.unwrap_or_else(|| win.expected_size().unwrap_or_default());

                    // Apply min/max size window rules. If requesting a concrete size, apply
                    // completely; if requesting (0, 0), apply only when min/max results in a fixed
                    // size.
                    let min_size = win.min_size();
                    let max_size = win.max_size();
                    size.w = ensure_min_max_size_maybe_zero(size.w, min_size.w, max_size.w);
                    size.h = ensure_min_max_size_maybe_zero(size.h, min_size.h, max_size.h);

                    win.request_size_once(size, true);

                    // Animate the tile back to opaque.
                    move_.tile.animate_alpha(
                        INTERACTIVE_MOVE_ALPHA,
                        1.,
                        self.options.animations.window_movement.0,
                    );

                    // Unlock the view on the workspaces.
                    self.dnd_scroll_gesture_end_on_spaces();
                } else {
                    // Animate the tile back to semitransparent.
                    move_.tile.animate_alpha(
                        1.,
                        INTERACTIVE_MOVE_ALPHA,
                        self.options.animations.window_movement.0,
                    );
                    move_.tile.hold_alpha_animation_after_done();
                }

                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.toggle_window_floating(window);
    }

    pub fn set_window_floating(&mut self, window: Option<&W::Id>, floating: bool) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                if move_.is_floating != floating {
                    self.toggle_window_floating(window);
                }
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(window) else {
            return;
        };
        holder.set_window_floating(window, floating);
    }

    pub fn focus_floating(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_floating();
    }

    pub fn focus_tiling(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.focus_tiling();
    }

    pub fn switch_focus_floating_tiling(&mut self) {
        let Some(mut target) = self.focus_target_mut() else {
            return;
        };
        target.switch_focus_floating_tiling();
    }

    pub fn move_floating_window(
        &mut self,
        id: Option<&W::Id>,
        x: PositionChange,
        y: PositionChange,
        animate: bool,
    ) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if id.is_none() || id == Some(move_.tile.window().id()) {
                return;
            }
        }

        let Some(mut holder) = self.window_holder_or_focus_target_mut(id) else {
            return;
        };
        holder.move_floating_window(id, x, y, animate);
    }

    pub fn focus_output(&mut self, output: &Output) {
        if let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        {
            for (idx, mon) in monitors.iter().enumerate() {
                if &mon.output == output {
                    *active_monitor_idx = idx;
                    break;
                }
            }
        }

        self.update_drawer_output();
    }

    pub fn move_to_output(
        &mut self,
        window: Option<&W::Id>,
        output: &Output,
        target_ws_idx: Option<usize>,
        activate: ActivateWindow,
    ) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        if self.is_drawer_move_source(window) {
            let target = DrawerMoveTarget::Output(output, target_ws_idx);
            let activate = self.activate_drawer_window_moved_out(window, activate);
            self.move_drawer_window_out(window, target, activate);
            return;
        }

        // The window to move comes from its holder, or from the focus target.
        let source = match window {
            Some(window) => self.window_location(window),
            None => self.focus_target_location(),
        };
        let Some(HolderLocation::Workspace {
            monitor_idx: Some(mon_idx),
            workspace_idx: ws_idx,
        }) = source
        else {
            return;
        };

        if let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        {
            let new_idx = monitors
                .iter()
                .position(|mon| &mon.output == output)
                .unwrap();

            let workspace_idx = target_ws_idx.unwrap_or(monitors[new_idx].active_workspace_idx);
            if mon_idx == new_idx && ws_idx == workspace_idx {
                return;
            }

            let mon = &monitors[new_idx];
            if mon.workspaces.len() <= workspace_idx {
                return;
            }

            let ws_id = mon.workspaces[workspace_idx].id();

            let mon = &mut monitors[mon_idx];
            let activate = activate.map_smart(|| {
                window.is_none_or(|win| {
                    mon_idx == *active_monitor_idx
                        && mon.active_window().map(|win| win.id()) == Some(win)
                })
            });
            let activate = if activate {
                ActivateWindow::Yes
            } else {
                ActivateWindow::No
            };

            let ws = &mut mon.workspaces[ws_idx];
            let Some(window) = window.or_else(|| ws.active_window().map(|win| win.id())) else {
                return;
            };
            let window = window.clone();

            let transaction = Transaction::new();
            let mut removed = ws.remove_tile(&window, transaction);

            removed.tile.stop_move_animations();

            let mon = &mut monitors[new_idx];
            mon.add_tile(
                removed.tile,
                MonitorAddWindowTarget::Workspace {
                    id: ws_id,
                    column_idx: None,
                },
                activate,
                true,
                removed.width,
                removed.is_full_width,
                removed.is_floating,
                None,
            );
            if activate.map_smart(|| false) {
                *active_monitor_idx = new_idx;
            }

            let mon = &mut monitors[mon_idx];
            if mon.workspace_switch.is_none() {
                monitors[mon_idx].clean_up_workspaces();
            }
        }

        self.update_drawer_output();
    }

    pub fn move_column_to_output(
        &mut self,
        output: &Output,
        target_ws_idx: Option<usize>,
        activate: bool,
    ) {
        if self.drawer_has_focus() {
            let target = DrawerMoveTarget::Output(output, target_ws_idx);
            self.move_drawer_column_out(target, activate);
            return;
        }

        // The column to move comes from the focus target.
        let Some(HolderLocation::Workspace {
            monitor_idx: Some(mon_idx),
            workspace_idx: ws_idx,
        }) = self.focus_target_location()
        else {
            return;
        };

        if let MonitorSet::Normal { monitors, .. } = &mut self.monitor_set {
            let new_idx = monitors
                .iter()
                .position(|mon| &mon.output == output)
                .unwrap();

            let ws = &mut monitors[mon_idx].workspaces[ws_idx];

            if ws.floating_is_active() {
                let activate = if activate {
                    ActivateWindow::Smart
                } else {
                    ActivateWindow::No
                };
                self.move_to_output(None, output, target_ws_idx, activate);
                return;
            }

            let Some(column) = ws.remove_active_column() else {
                return;
            };

            let workspace_idx = target_ws_idx
                .unwrap_or(monitors[new_idx].active_workspace_idx)
                .min(monitors[new_idx].workspaces.len() - 1);
            self.add_column_by_idx(new_idx, workspace_idx, column, activate);
        }
    }

    pub fn move_workspace_to_output(&mut self, output: &Output) -> bool {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &self.monitor_set
        else {
            return false;
        };

        let idx = monitors[*active_monitor_idx].active_workspace_idx;
        self.move_workspace_to_output_by_id(idx, None, output)
    }

    // FIXME: accept workspace by id
    pub fn move_workspace_to_output_by_id(
        &mut self,
        old_idx: usize,
        old_output: Option<Output>,
        new_output: &Output,
    ) -> bool {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return false;
        };

        let current_idx = if let Some(old_output) = old_output {
            monitors
                .iter()
                .position(|mon| mon.output == old_output)
                .unwrap()
        } else {
            *active_monitor_idx
        };
        let target_idx = monitors
            .iter()
            .position(|mon| mon.output == *new_output)
            .unwrap();

        let current = &mut monitors[current_idx];

        if current.workspaces.len() <= old_idx {
            return false;
        }

        // Do not do anything if the output is already correct
        if current_idx == target_idx {
            // Just update the original output since this is an explicit movement action.
            current.workspaces[old_idx].original_outputs = vec![OutputId::new(&current.output)];

            return false;
        }

        // Only switch active monitor if the workspace to be moved is the currently focused one on
        // the current monitor.
        let activate =
            current_idx == *active_monitor_idx && old_idx == current.active_workspace_idx;

        let mut ws = current.remove_workspace_by_idx(old_idx);
        ws.original_outputs = vec![OutputId::new(new_output)];

        let target = &mut monitors[target_idx];
        target.insert_workspace(ws, target.active_workspace_idx + 1, activate);

        if activate {
            *active_monitor_idx = target_idx;
        }

        self.update_drawer_output();

        activate
    }

    pub fn set_fullscreen(&mut self, id: &W::Id, is_fullscreen: bool) {
        // Check if this is a request to unset the windowed fullscreen state.
        if !is_fullscreen {
            let mut handled = false;
            self.with_windows_mut(|window, _| {
                if window.id() == id && window.is_pending_windowed_fullscreen() {
                    window.request_windowed_fullscreen(false);
                    handled = true;
                }
            });
            if handled {
                return;
            }
        }

        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == id {
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(id) {
            holder.set_fullscreen(id, is_fullscreen);
        }
    }

    pub fn toggle_fullscreen(&mut self, id: &W::Id) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == id {
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(id) {
            holder.toggle_fullscreen(id);
        }
    }

    pub fn set_windowed_fullscreen(&mut self, id: &W::Id, fullscreen: bool) {
        let Some((_, window)) = self.windows().find(|(_, win)| win.id() == id) else {
            return;
        };

        if window.is_pending_windowed_fullscreen() == fullscreen {
            return;
        }

        if window.pending_sizing_mode().is_fullscreen() {
            // Remove the real fullscreen.
            if let Some(mut holder) = self.window_holder_mut(id) {
                holder.set_fullscreen(id, false);
            }
        }

        // This will switch is_pending_fullscreen() to false right away.
        self.with_windows_mut(|window, _| {
            if window.id() == id {
                window.request_windowed_fullscreen(fullscreen);
            }
        });
    }

    pub fn toggle_windowed_fullscreen(&mut self, id: &W::Id) {
        let Some((_, window)) = self.windows().find(|(_, win)| win.id() == id) else {
            return;
        };
        if window.pending_sizing_mode().is_fullscreen() {
            // Remove the real fullscreen.
            if let Some(mut holder) = self.window_holder_mut(id) {
                holder.set_fullscreen(id, false);
            }
        }

        // This will switch is_pending_fullscreen() to false right away.
        self.with_windows_mut(|window, _| {
            if window.id() == id {
                window.request_windowed_fullscreen(!window.is_pending_windowed_fullscreen());
            }
        });
    }

    pub fn set_maximized(&mut self, id: &W::Id, maximize: bool) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == id {
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(id) {
            holder.set_maximized(id, maximize);
        }
    }

    pub fn toggle_maximized(&mut self, id: &W::Id) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == id {
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(id) {
            holder.toggle_maximized(id);
        }
    }

    pub fn workspace_switch_gesture_begin(&mut self, output: &Output, is_touchpad: bool) {
        let monitors = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => monitors,
            MonitorSet::NoOutputs { .. } => unreachable!(),
        };

        for monitor in monitors {
            // Cancel the gesture on other outputs.
            if &monitor.output != output {
                monitor.workspace_switch_gesture_end(None);
                continue;
            }

            monitor.workspace_switch_gesture_begin(is_touchpad);
        }
    }

    pub fn workspace_switch_gesture_update(
        &mut self,
        delta_y: f64,
        timestamp: Duration,
        is_touchpad: bool,
    ) -> Option<Option<Output>> {
        let monitors = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => monitors,
            MonitorSet::NoOutputs { .. } => return None,
        };

        for monitor in monitors {
            if let Some(refresh) =
                monitor.workspace_switch_gesture_update(delta_y, timestamp, is_touchpad)
            {
                if refresh {
                    return Some(Some(monitor.output.clone()));
                } else {
                    return Some(None);
                }
            }
        }

        None
    }

    pub fn workspace_switch_gesture_end(&mut self, is_touchpad: Option<bool>) -> Option<Output> {
        let monitors = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => monitors,
            MonitorSet::NoOutputs { .. } => return None,
        };

        for monitor in monitors {
            if monitor.workspace_switch_gesture_end(is_touchpad) {
                return Some(monitor.output.clone());
            }
        }

        None
    }

    pub fn view_offset_gesture_begin(
        &mut self,
        output: &Output,
        workspace_idx: Option<usize>,
        is_touchpad: bool,
    ) {
        let monitors = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => monitors,
            MonitorSet::NoOutputs { .. } => unreachable!(),
        };

        for monitor in monitors {
            for (idx, ws) in monitor.workspaces.iter_mut().enumerate() {
                // Cancel the gesture on other workspaces.
                if &monitor.output != output
                    || idx != workspace_idx.unwrap_or(monitor.active_workspace_idx)
                {
                    ws.view_offset_gesture_end(None);
                    continue;
                }

                ws.view_offset_gesture_begin(is_touchpad);
            }
        }
    }

    pub fn view_offset_gesture_update(
        &mut self,
        delta_x: f64,
        timestamp: Duration,
        is_touchpad: bool,
    ) -> Option<Option<Output>> {
        let zoom = self.overview_zoom();
        let delta_x = delta_x / zoom;

        let monitors = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => monitors,
            MonitorSet::NoOutputs { .. } => return None,
        };

        for monitor in monitors {
            for ws in &mut monitor.workspaces {
                if let Some(refresh) =
                    ws.view_offset_gesture_update(delta_x, timestamp, is_touchpad)
                {
                    if refresh {
                        return Some(Some(monitor.output.clone()));
                    } else {
                        return Some(None);
                    }
                }
            }
        }

        None
    }

    pub fn view_offset_gesture_end(&mut self, is_touchpad: Option<bool>) -> Option<Output> {
        let monitors = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => monitors,
            MonitorSet::NoOutputs { .. } => return None,
        };

        for monitor in monitors {
            for ws in &mut monitor.workspaces {
                if ws.view_offset_gesture_end(is_touchpad) {
                    return Some(monitor.output.clone());
                }
            }
        }

        None
    }

    pub fn overview_gesture_begin(&mut self) {
        self.overview_open = true;

        let value = self.overview_progress.take().map_or(0., |p| p.value());
        let gesture = OverviewGesture {
            tracker: SwipeTracker::new(),
            start: value,
            value,
        };
        self.overview_progress = Some(OverviewProgress::Gesture(gesture));

        self.set_monitors_overview_state();
    }

    pub fn overview_gesture_update(&mut self, delta_y: f64, timestamp: Duration) -> Option<bool> {
        let Some(OverviewProgress::Gesture(gesture)) = &mut self.overview_progress else {
            return None;
        };

        gesture.tracker.push(delta_y, timestamp);

        let total_height = OVERVIEW_GESTURE_MOVEMENT;
        let pos = gesture.tracker.pos() / total_height;
        let new_value = gesture.start + pos;
        let new_value = OVERVIEW_GESTURE_RUBBER_BAND.clamp(0., 1., new_value);

        if gesture.value == new_value {
            return Some(false);
        }

        gesture.value = new_value;
        self.set_monitors_overview_state();

        Some(true)
    }

    pub fn overview_gesture_end(&mut self) -> bool {
        let Some(OverviewProgress::Gesture(gesture)) = &mut self.overview_progress else {
            return false;
        };

        // Take into account any idle time between the last event and now.
        let now = self.clock.now_unadjusted();
        gesture.tracker.push(0., now);

        let total_height = OVERVIEW_GESTURE_MOVEMENT;

        let mut velocity = gesture.tracker.velocity() / total_height;
        let current_pos = gesture.tracker.pos() / total_height;
        let pos = gesture.tracker.projected_end_pos() / total_height;

        let new_value = gesture.start + pos;
        let new_value = new_value.clamp(0., 1.).round();

        velocity *=
            OVERVIEW_GESTURE_RUBBER_BAND.clamp_derivative(0., 1., gesture.start + current_pos);

        self.overview_open = new_value == 1.;
        self.overview_progress = Some(OverviewProgress::Animation(Animation::new(
            self.clock.clone(),
            gesture.value,
            new_value,
            velocity,
            self.options.animations.overview_open_close.0,
        )));

        self.set_monitors_overview_state();

        true
    }

    /// Returns the workspace that holds the window, with its monitor and its render geometry.
    ///
    /// Returns `None` when the window is on no workspace, or when its workspace is not visible
    /// on a monitor.
    fn visible_workspace_of_window(&self, window: &W::Id) -> Option<VisibleWorkspace<'_, W>> {
        let HolderRef::Workspace {
            monitor,
            workspace_idx,
            workspace,
        } = self.window_holder(window)?
        else {
            return None;
        };
        let mon = monitor?;
        let (_, geo) = mon
            .workspaces_with_render_geo_idx()
            .find(|((idx, _), _)| *idx == workspace_idx)?;
        Some(VisibleWorkspace {
            mon,
            ws: workspace,
            ws_geo: geo,
        })
    }

    pub fn interactive_move_begin(
        &mut self,
        window_id: W::Id,
        output: &Output,
        start_pos_within_output: Point<f64, Logical>,
    ) -> bool {
        if self.interactive_move.is_some() {
            return false;
        }

        // Find the tile, where it is drawn on the output, and the zoom it is drawn with.
        let (space, tile_pos, zoom) = if self.drawer.has_window(&window_id) {
            if self.drawer.visible_output() != Some(output) {
                return false;
            }
            // The Drawer's floating windows are the dialogs of its windows. A dragged floating
            // window lands on a workspace, so these stay where they are.
            if self.drawer.space().is_floating(&window_id) {
                return false;
            }
            let Some(tile_pos) = self.drawer.tile_render_location(&window_id) else {
                return false;
            };

            // The Drawer is not zoomed in the overview.
            (self.drawer.space(), tile_pos, 1.)
        } else {
            let Some(VisibleWorkspace { mon, ws, ws_geo }) =
                self.visible_workspace_of_window(&window_id)
            else {
                return false;
            };

            if mon.output() != output {
                return false;
            }

            let zoom = mon.overview_zoom();
            let (_, tile_offset, _visible) = ws
                .tiles_with_render_positions()
                .find(|(tile, _, _)| tile.window().id() == &window_id)
                .unwrap();

            (ws, ws_geo.loc + tile_offset.upscale(zoom), zoom)
        };

        let is_floating = space.is_floating(&window_id);
        let tile = space
            .tiles()
            .find(|tile| tile.window().id() == &window_id)
            .unwrap();
        let window_offset = tile.window_loc();

        let pointer_offset_within_window =
            start_pos_within_output - tile_pos - window_offset.upscale(zoom);
        let window_size = tile.window_size().upscale(zoom);
        let pointer_ratio_within_window = (
            f64::clamp(pointer_offset_within_window.x / window_size.w, 0., 1.),
            f64::clamp(pointer_offset_within_window.y / window_size.h, 0., 1.),
        );

        self.interactive_move = Some(InteractiveMoveState::Starting {
            window_id,
            pointer_delta: Point::from((0., 0.)),
            pointer_ratio_within_window,
        });

        for mon in self.monitors_mut() {
            mon.dnd_scroll_gesture_begin();
        }

        // Lock the view for scrolling interactive move.
        if !is_floating {
            self.dnd_scroll_gesture_begin_on_spaces();
        }

        true
    }

    pub fn interactive_move_update(
        &mut self,
        window: &W::Id,
        delta: Point<f64, Logical>,
        output: Output,
        pointer_pos_within_output: Point<f64, Logical>,
    ) -> bool {
        let Some(state) = self.interactive_move.take() else {
            return false;
        };

        match state {
            InteractiveMoveState::Starting {
                window_id,
                mut pointer_delta,
                pointer_ratio_within_window,
            } => {
                if window_id != *window {
                    self.interactive_move = Some(InteractiveMoveState::Starting {
                        window_id,
                        pointer_delta,
                        pointer_ratio_within_window,
                    });
                    return false;
                }

                let zoom = self.overview_zoom();
                let delta = delta.downscale(zoom);

                pointer_delta += delta;

                let (cx, cy) = (pointer_delta.x, pointer_delta.y);
                let sq_dist = cx * cx + cy * cy;

                let factor = RubberBand {
                    stiffness: 1.0,
                    limit: 0.5,
                }
                .band(sq_dist / INTERACTIVE_MOVE_START_THRESHOLD);

                // If the window is gone from the layout, the move is over.
                let Some(holder) = self.window_holder_mut(&window_id) else {
                    return false;
                };
                let (ws, from_drawer) = match holder {
                    HolderMut::Workspace(ws) => (ws, false),
                    HolderMut::Drawer(drawer) => (drawer.space_mut(), true),
                };
                // The Drawer's own layout overrides stay with the Drawer.
                let workspace_config = if from_drawer {
                    None
                } else {
                    ws.layout_config().cloned().map(|c| (ws.id(), c))
                };
                let is_floating = ws.is_floating(&window_id);
                let tile = ws
                    .tiles_mut()
                    .find(|tile| *tile.window().id() == window_id)
                    .unwrap();
                tile.interactive_move_offset = pointer_delta.upscale(factor);

                // Put it back to be able to easily return.
                self.interactive_move = Some(InteractiveMoveState::Starting {
                    window_id: window_id.clone(),
                    pointer_delta,
                    pointer_ratio_within_window,
                });

                if !is_floating && sq_dist < INTERACTIVE_MOVE_START_THRESHOLD {
                    return true;
                }

                let output_config = self
                    .monitors()
                    .find(|mon| mon.output() == &output)
                    .and_then(|mon| mon.layout_config().cloned());

                // If the pointer is currently on the window's own output, then we can animate the
                // window movement from its current (rubberbanded and possibly moved away) position
                // to the pointer. Otherwise, we just teleport it as the layout code is not aware
                // of monitor positions.
                //
                // FIXME: when and if the layout code knows about monitor positions, this will be
                // potentially animatable.
                let mut tile_pos = None;
                if from_drawer {
                    if self.drawer.visible_output() == Some(&output) {
                        // The Drawer draws the tile at full size, and the move draws it with
                        // the zoom of the overview.
                        let zoom = self.overview_zoom();
                        tile_pos = self
                            .drawer
                            .tile_render_location(window)
                            .map(|pos| (pos, zoom));
                    }
                } else if let Some(VisibleWorkspace { mon, ws, ws_geo }) =
                    self.visible_workspace_of_window(window)
                {
                    if mon.output() == &output {
                        let (_, tile_offset, _) = ws
                            .tiles_with_render_positions()
                            .find(|(tile, _, _)| tile.window().id() == window)
                            .unwrap();

                        let zoom = mon.overview_zoom();
                        tile_pos = Some((ws_geo.loc + tile_offset.upscale(zoom), zoom));
                    }
                }

                // Clear it before calling remove_window() to avoid running interactive_move_end()
                // in the middle of interactive_move_update() and the confusion that causes.
                self.interactive_move = None;

                // Unset fullscreen before removing the tile. This will restore its size properly,
                // and move it to floating if needed, so we don't have to deal with that here.
                if let Some(mut holder) = self.window_holder_mut(&window_id) {
                    holder.set_fullscreen(window, false);
                    holder.set_maximized(window, false);
                }

                let RemovedTile {
                    mut tile,
                    width,
                    is_full_width,
                    is_floating,
                } = self.remove_window(window, Transaction::new()).unwrap();

                tile.stop_move_animations();
                tile.interactive_move_offset = Point::from((0., 0.));
                tile.window().output_enter(&output);
                tile.window().set_preferred_scale_transform(
                    output.current_scale(),
                    output.current_transform(),
                );

                let view_size = output_size(&output);
                let scale = output.current_scale().fractional_scale();
                let options = Options::clone(&self.options)
                    .with_merged_layout(output_config.as_ref())
                    .with_merged_layout(workspace_config.as_ref().map(|(_, c)| c))
                    .adjusted_for_scale(scale);
                tile.update_config(view_size, scale, Rc::new(options));

                if is_floating {
                    // Unlock the view in case we locked it moving a fullscreen window that is
                    // going to unfullscreen to floating.
                    self.dnd_scroll_gesture_end_on_spaces();
                } else {
                    // Animate to semitransparent.
                    tile.animate_alpha(
                        1.,
                        INTERACTIVE_MOVE_ALPHA,
                        self.options.animations.window_movement.0,
                    );
                    tile.hold_alpha_animation_after_done();
                }

                let mut data = InteractiveMoveData {
                    tile,
                    output,
                    pointer_pos_within_output,
                    width,
                    is_full_width,
                    is_floating,
                    pointer_ratio_within_window,
                    output_config,
                    workspace_config,
                    from_drawer,
                    drawer_hold_start: None,
                    opened_drawer: false,
                };

                if let Some((tile_pos, zoom)) = tile_pos {
                    let new_tile_pos = data.tile_render_location(zoom);
                    data.tile
                        .animate_move_from((tile_pos - new_tile_pos).downscale(zoom));
                }

                self.interactive_move = Some(InteractiveMoveState::Moving(data));
            }
            InteractiveMoveState::Moving(mut move_) => {
                if window != move_.tile.window().id() {
                    self.interactive_move = Some(InteractiveMoveState::Moving(move_));
                    return false;
                }

                let mut ws_id = None;
                if let Some(MoveDropTarget::Workspace {
                    workspace: InsertWorkspace::Existing(id),
                    ..
                }) = self.interactive_move_drop_target(&move_)
                {
                    ws_id = Some(id);
                }

                // If moved over a different workspace, reset the config override.
                let mut update_config = false;
                if let Some((id, _)) = &move_.workspace_config {
                    if Some(*id) != ws_id {
                        move_.workspace_config = None;
                        update_config = true;
                    }
                }

                if output != move_.output {
                    move_.tile.window().output_leave(&move_.output);
                    move_.tile.window().output_enter(&output);
                    move_.tile.window().set_preferred_scale_transform(
                        output.current_scale(),
                        output.current_transform(),
                    );
                    move_.output = output.clone();
                    self.focus_output(&output);

                    move_.output_config = self
                        .monitor_for_output(&output)
                        .and_then(|mon| mon.layout_config().cloned());

                    update_config = true;
                }

                if update_config {
                    let view_size = output_size(&output);
                    let scale = output.current_scale().fractional_scale();
                    let options = Options::clone(&self.options)
                        .with_merged_layout(move_.output_config.as_ref())
                        .with_merged_layout(move_.workspace_config.as_ref().map(|(_, c)| c))
                        .adjusted_for_scale(scale);
                    move_.tile.update_config(view_size, scale, Rc::new(options));
                }

                move_.pointer_pos_within_output = pointer_pos_within_output;

                self.interactive_move = Some(InteractiveMoveState::Moving(move_));
            }
        }

        true
    }

    pub fn interactive_move_end(&mut self, window: &W::Id) {
        let Some(move_) = &self.interactive_move else {
            return;
        };

        let move_ = match move_ {
            InteractiveMoveState::Starting { window_id, .. } => {
                if window_id != window {
                    return;
                }

                let Some(InteractiveMoveState::Starting { window_id, .. }) =
                    self.interactive_move.take()
                else {
                    unreachable!()
                };

                for mon in self.monitors_mut() {
                    mon.dnd_scroll_gesture_end();
                }

                let release = |ws: &mut Workspace<W>| {
                    if let Some(tile) = ws.tiles_mut().find(|tile| *tile.window().id() == window_id)
                    {
                        let offset = tile.interactive_move_offset;
                        tile.interactive_move_offset = Point::from((0., 0.));
                        tile.animate_move_from(offset);
                    }

                    // Unlock the view on the workspaces, but if the moved window was active,
                    // preserve that.
                    let moved_tile_was_active =
                        ws.active_window().is_some_and(|win| *win.id() == window_id);

                    ws.dnd_scroll_gesture_end();

                    if moved_tile_was_active {
                        ws.activate_window(&window_id);
                    }
                };

                for ws in self.workspaces_mut() {
                    release(ws);
                }
                release(self.drawer.space_mut());

                return;
            }
            InteractiveMoveState::Moving(move_) => move_,
        };

        if window != move_.tile.window().id() {
            return;
        }

        let Some(InteractiveMoveState::Moving(mut move_)) = self.interactive_move.take() else {
            unreachable!()
        };

        // Decide where the window lands before anything below changes the layout.
        let target = self.interactive_move_drop_target(&move_);

        for mon in self.monitors_mut() {
            mon.dnd_scroll_gesture_end();
        }

        // Unlock the view on the workspaces.
        if !move_.is_floating {
            self.dnd_scroll_gesture_end_on_spaces();

            // Also animate the tile back to opaque.
            move_.tile.animate_alpha(
                INTERACTIVE_MOVE_ALPHA,
                1.,
                self.options.animations.window_movement.0,
            );
        }

        // The Drawer that this move opened stays open only for a drop in it.
        if move_.opened_drawer && !matches!(target, Some(MoveDropTarget::Drawer(_))) {
            self.close_drawer();
        }

        if let Some(MoveDropTarget::Drawer(position)) = target {
            let win_id = move_.tile.window().id().clone();
            let tile_render_loc = move_.tile_render_location(self.overview_zoom());

            // A window that comes from a workspace gets the Drawer's default column width.
            let (width, is_full_width) = if move_.from_drawer {
                (Some(move_.width), move_.is_full_width)
            } else {
                (None, false)
            };
            self.drawer
                .insert_tile(move_.tile, position, width, is_full_width);
            self.drawer.animate_tile_move_from(&win_id, tile_render_loc);

            // The dropped window has focus in the Drawer.
            self.focus_drawer_window(&win_id);
            return;
        }

        // The dropped window lands on a workspace and is focused there.
        self.focus_target = FocusTarget::Workspace;

        // Dragging in the overview shouldn't switch the workspace and so on.
        let allow_to_activate_workspace = !self.overview_open;

        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                active_monitor_idx,
                ..
            } => {
                let (mon, insert_ws, position, offset, zoom) =
                    if let Some(MoveDropTarget::Workspace {
                        workspace,
                        geo,
                        position,
                    }) = target
                    {
                        // The target is on the monitor of the output that the window is over.
                        let mon = monitors
                            .iter_mut()
                            .find(|mon| mon.output == move_.output)
                            .unwrap();
                        let zoom = mon.overview_zoom();
                        let offset = match workspace {
                            InsertWorkspace::Existing(_) => Some(geo.loc),
                            InsertWorkspace::NewAt(_) => None,
                        };

                        (mon, workspace, position, offset, zoom)
                    } else {
                        let mon = &mut monitors[*active_monitor_idx];
                        let zoom = mon.overview_zoom();
                        // No point in trying to use the pointer position on the wrong output.
                        let ws = &mon.workspaces[0];
                        let ws_geo = mon.workspaces_render_geo().next().unwrap();

                        let position = if move_.is_floating {
                            InsertPosition::Floating
                        } else {
                            ws.scrolling_insert_position(Point::from((0., 0.)))
                        };

                        let insert_ws = InsertWorkspace::Existing(ws.id());
                        (mon, insert_ws, position, Some(ws_geo.loc), zoom)
                    };

                let win_id = move_.tile.window().id().clone();
                let tile_render_loc = move_.tile_render_location(zoom);

                let ws_idx = match insert_ws {
                    InsertWorkspace::Existing(ws_id) => mon.idx_of_ws(ws_id).unwrap(),
                    InsertWorkspace::NewAt(ws_idx) => mon.add_or_reuse_empty_workspace_at(ws_idx),
                };

                // A window that comes from the Drawer gets the default column width of the
                // workspace, as a window moved out of the Drawer does.
                if move_.from_drawer && !move_.is_floating {
                    let ws = &mon.workspaces[ws_idx];
                    move_.width = ws.scrolling_width_for_moved_in(move_.tile.window(), false);
                    move_.is_full_width = false;
                }

                match position {
                    InsertPosition::NewColumn(column_idx) => {
                        let ws_id = mon.workspaces[ws_idx].id();
                        mon.add_tile(
                            move_.tile,
                            MonitorAddWindowTarget::Workspace {
                                id: ws_id,
                                column_idx: Some(column_idx),
                            },
                            ActivateWindow::Yes,
                            allow_to_activate_workspace,
                            move_.width,
                            move_.is_full_width,
                            false,
                            None,
                        );
                    }
                    InsertPosition::InColumn(column_idx, tile_idx) => {
                        mon.add_tile_to_column(
                            ws_idx,
                            column_idx,
                            Some(tile_idx),
                            move_.tile,
                            true,
                            allow_to_activate_workspace,
                        );
                    }
                    InsertPosition::Floating => {
                        let mut tile = move_.tile;
                        tile.floating_pos = None;

                        match insert_ws {
                            InsertWorkspace::Existing(_) => {
                                if let Some(offset) = offset {
                                    let pos = (tile_render_loc - offset).downscale(zoom);
                                    let pos =
                                        mon.workspaces[ws_idx].floating_logical_to_size_frac(pos);
                                    tile.floating_pos = Some(pos);
                                } else {
                                    error!(
                                        "offset unset for inserting a floating tile \
                                         to existing workspace"
                                    );
                                }
                            }
                            InsertWorkspace::NewAt(_) => {
                                // When putting a floating tile on a new workspace, we don't really
                                // have a good pre-existing position.
                            }
                        }

                        // Set the floating size so it takes into account any window resizing that
                        // took place during the move.
                        if let Some(size) = tile.window().expected_size() {
                            tile.floating_window_size = Some(size);
                        }

                        let ws_id = mon.workspaces[ws_idx].id();
                        mon.add_tile(
                            tile,
                            MonitorAddWindowTarget::Workspace {
                                id: ws_id,
                                column_idx: None,
                            },
                            ActivateWindow::Yes,
                            allow_to_activate_workspace,
                            move_.width,
                            move_.is_full_width,
                            true,
                            None,
                        );
                    }
                }

                // needed because empty_workspace_above_first could have modified the idx
                let (tile, tile_offset, ws_geo) = mon
                    .workspaces_with_render_geo_mut(false)
                    .find_map(|(ws, geo)| {
                        ws.tiles_with_render_positions_mut(false)
                            .find(|(tile, _)| tile.window().id() == &win_id)
                            .map(|(tile, tile_offset)| (tile, tile_offset, geo))
                    })
                    .unwrap();
                let new_tile_render_loc = ws_geo.loc + tile_offset.upscale(zoom);

                tile.animate_move_from((tile_render_loc - new_tile_render_loc).downscale(zoom));

                // Interactive move into floating barely animates (it doesn't really move after
                // being dropped), so setting it as moving between workspaces would just cause it to
                // awkwardly sit unclipped for a moment before the animation runs out.
                if !matches!(position, InsertPosition::Floating) {
                    tile.set_anim_y_between_workspaces();
                }
            }
            MonitorSet::NoOutputs { workspaces, .. } => {
                if workspaces.is_empty() {
                    workspaces.push(Workspace::new_no_outputs(
                        self.clock.clone(),
                        self.options.clone(),
                    ));
                }
                let ws = &mut workspaces[0];

                // No point in trying to use the pointer position without outputs.
                ws.add_tile(
                    move_.tile,
                    WorkspaceAddWindowTarget::Auto,
                    ActivateWindow::Yes,
                    move_.width,
                    move_.is_full_width,
                    move_.is_floating,
                    None,
                );
            }
        }
    }

    pub fn interactive_move_is_moving_above_output(&self, output: &Output) -> bool {
        let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move else {
            return false;
        };

        move_.output == *output
    }

    pub fn interactive_move_is_moving(&self) -> bool {
        matches!(
            &self.interactive_move,
            Some(InteractiveMoveState::Moving(_))
        )
    }

    pub fn dnd_update(&mut self, output: Output, pointer_pos_within_output: Point<f64, Logical>) {
        let begin_gesture = self.dnd.is_none();

        self.dnd = Some(DndData {
            output,
            pointer_pos_within_output,
            hold: None,
        });

        if begin_gesture {
            for mon in self.monitors_mut() {
                mon.dnd_scroll_gesture_begin();
            }

            self.dnd_scroll_gesture_begin_on_spaces();
        }
    }

    pub fn dnd_end(&mut self) {
        if self.dnd.is_none() {
            return;
        }

        self.dnd = None;

        for mon in self.monitors_mut() {
            mon.dnd_scroll_gesture_end();
        }

        self.dnd_scroll_gesture_end_on_spaces();
    }

    pub fn interactive_resize_begin(&mut self, window: W::Id, edges: ResizeEdge) -> bool {
        let Some(mut holder) = self.window_holder_mut(&window) else {
            return false;
        };
        holder.interactive_resize_begin(window, edges)
    }

    pub fn interactive_resize_update(
        &mut self,
        window: &W::Id,
        delta: Point<f64, Logical>,
    ) -> bool {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                return false;
            }
        }

        let Some(mut holder) = self.window_holder_mut(window) else {
            return false;
        };
        holder.interactive_resize_update(window, delta)
    }

    pub fn interactive_resize_end(&mut self, window: &W::Id) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(window) {
            holder.interactive_resize_end(Some(window));
        }
    }

    pub fn move_workspace_down(&mut self) {
        let Some(monitor) = self.active_monitor() else {
            return;
        };
        monitor.move_workspace_down();
    }

    pub fn move_workspace_up(&mut self) {
        let Some(monitor) = self.active_monitor() else {
            return;
        };
        monitor.move_workspace_up();
    }

    pub fn move_workspace_to_idx(
        &mut self,
        reference: Option<(Option<Output>, usize)>,
        new_idx: usize,
    ) {
        let (monitor, old_idx) = if let Some((output, old_idx)) = reference {
            let monitor = if let Some(output) = output {
                let Some(monitor) = self.monitor_for_output_mut(&output) else {
                    return;
                };
                monitor
            } else {
                // In case a numbered workspace reference is used, assume the active monitor
                let Some(monitor) = self.active_monitor() else {
                    return;
                };
                monitor
            };

            (monitor, old_idx)
        } else {
            let Some(monitor) = self.active_monitor() else {
                return;
            };
            let index = monitor.active_workspace_idx;
            (monitor, index)
        };

        monitor.move_workspace_to_idx(old_idx, new_idx);
    }

    pub fn set_workspace_name(&mut self, name: String, reference: Option<WorkspaceReference>) {
        // ignore the request if the name is already used by another workspace
        if self.find_workspace_by_name(&name).is_some() {
            return;
        }

        let ws = if let Some(reference) = reference {
            self.find_workspace_by_ref(reference)
        } else {
            self.active_workspace_mut()
        };
        let Some(ws) = ws else {
            return;
        };

        ws.name.replace(name);

        let wsid = ws.id();

        // The new name may have its own background image.
        for mon in self.monitors_mut() {
            mon.update_workspace_backgrounds();
        }

        // if `empty_workspace_above_first` is set and `ws` is the first
        // workspace on a monitor, another empty workspace needs to
        // be added before.
        // Conversely, if `ws` was the last workspace on a monitor, an
        // empty workspace needs to be added after.

        if let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        {
            let monitor = &mut monitors[*active_monitor_idx];
            if monitor.options.layout.empty_workspace_above_first
                && monitor
                    .workspaces
                    .first()
                    .is_some_and(|first| first.id() == wsid)
            {
                monitor.add_workspace_top();
            }
            if monitor
                .workspaces
                .last()
                .is_some_and(|last| last.id() == wsid)
            {
                monitor.add_workspace_bottom();
            }
        }
    }

    pub fn unset_workspace_name(&mut self, reference: Option<WorkspaceReference>) {
        let ws = if let Some(reference) = reference {
            self.find_workspace_by_ref(reference)
        } else {
            self.active_workspace_mut()
        };
        let Some(ws) = ws else {
            return;
        };
        let id = ws.id();

        self.unname_workspace_by_id(id);
    }

    pub fn drawer(&self) -> &Drawer<W> {
        &self.drawer
    }

    /// Puts the Drawer on the active output.
    ///
    /// Everything that can change the active output, or connect or disconnect an output, calls
    /// this afterwards.
    fn update_drawer_output(&mut self) {
        let output = self.active_output().cloned();
        self.drawer.set_output(output);
        self.update_drawer_view_inset(None);
    }

    /// Narrows the view of every workspace on the open Drawer's output by the Drawer's width,
    /// and gives the full view back to all other workspaces.
    ///
    /// Everything that can change the Drawer's open state, output, width or edge calls this
    /// afterwards. The views scroll with `config`, or with the horizontal view movement
    /// animation when it is `None`.
    fn update_drawer_view_inset(&mut self, config: Option<niri_config::Animation>) {
        let MonitorSet::Normal { monitors, .. } = &mut self.monitor_set else {
            return;
        };

        for mon in monitors {
            let inset = if self.drawer.output() == Some(&mon.output) {
                self.drawer.view_inset()
            } else {
                ViewInset::default()
            };
            mon.set_view_inset(inset, config);
        }
    }

    /// Opens or closes the Drawer, and scrolls the workspace views together with its slide.
    ///
    /// A Drawer that the ongoing interactive move opened is from now on as this call leaves it:
    /// the end of the move does not close it.
    fn toggle_drawer_and_view(&mut self) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            move_.opened_drawer = false;
        }

        self.drawer.toggle();

        let config = if self.drawer.is_open() {
            self.options.animations.drawer_open.0
        } else {
            self.options.animations.drawer_close.0
        };
        self.update_drawer_view_inset(Some(config));
    }

    /// Advances the hold that opens the closed Drawer for an interactively moved window.
    ///
    /// The hold runs while a tiled window is dragged at the screen edge of the closed Drawer, on
    /// an output that shows the Drawer. It restarts when the window leaves the edge. Once it has
    /// lasted for the `delay-ms` of `dnd-edge-view-scroll`, the Drawer opens, and focus stays
    /// where it is.
    ///
    /// Returns whether the hold is running.
    fn advance_drawer_hold(&mut self) -> bool {
        let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move else {
            return false;
        };

        let is_held = !move_.is_floating
            && !self.drawer.is_open()
            && self.is_drawer_layer_shown(&move_.output)
            && self
                .drawer
                .is_at_screen_edge(move_.pointer_pos_within_output);

        let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move else {
            unreachable!()
        };

        if !is_held {
            move_.drawer_hold_start = None;
            return false;
        }

        let now = self.clock.now_unadjusted();
        let start_time = *move_.drawer_hold_start.get_or_insert(now);

        let config = &self.options.gestures.dnd_edge_view_scroll;
        let delay = Duration::from_millis(u64::from(config.delay_ms));
        if delay <= now.saturating_sub(start_time) {
            move_.drawer_hold_start = None;

            self.toggle_drawer_and_view();

            let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move else {
                unreachable!()
            };
            move_.opened_drawer = true;
        }

        true
    }

    /// Opens the Drawer if it is closed, and closes it if it is open.
    ///
    /// Opening gives the Drawer focus only with `focus-on-open` set. Closing returns focus to
    /// the workspace.
    pub fn toggle_drawer(&mut self) {
        if !self.open_drawer() {
            self.close_drawer();
        }
    }

    /// Opens the Drawer, and gives it focus only with `focus-on-open` set.
    ///
    /// Returns whether the Drawer was closed.
    pub fn open_drawer(&mut self) -> bool {
        if self.drawer.is_open() {
            return false;
        }

        self.toggle_drawer_and_view();
        if self.options.drawer.focus_on_open {
            self.focus_drawer();
        }
        true
    }

    /// Closes the Drawer, and returns focus to the workspace if the Drawer had it.
    ///
    /// Returns whether the Drawer was open.
    pub fn close_drawer(&mut self) -> bool {
        if !self.drawer.is_open() {
            return false;
        }

        self.toggle_drawer_and_view();
        self.update_focus_target();
        true
    }

    /// Returns whether the Drawer is the focus target. The workspace is when the Drawer is not.
    pub fn drawer_has_focus(&self) -> bool {
        self.focus_target == FocusTarget::Drawer
    }

    /// Returns whether the Drawer can be the focus target now.
    fn drawer_can_take_focus(&self) -> bool {
        self.drawer.is_open() && self.drawer.active_window().is_some()
    }

    /// Returns whether the given focus target shows its active window as the focused one: it
    /// has focus, the layout is active, and no window is being interactively moved.
    fn is_focus_target_active(&self, target: FocusTarget) -> bool {
        self.is_active
            && self.focus_target == target
            && !matches!(self.interactive_move, Some(InteractiveMoveState::Moving(_)))
    }

    /// Gives focus to the Drawer if it can take focus.
    fn focus_drawer(&mut self) {
        if self.drawer_can_take_focus() {
            self.focus_target = FocusTarget::Drawer;
        }
    }

    /// Focuses the given Drawer window, and opens the Drawer first when it is closed, whatever
    /// `focus-on-open` says.
    ///
    /// Does nothing for a window that is not in the Drawer.
    fn focus_drawer_window(&mut self, window: &W::Id) {
        if !self.drawer.space_mut().activate_window(window) {
            return;
        }

        if !self.drawer.is_open() {
            self.toggle_drawer_and_view();
        }
        self.focus_target = FocusTarget::Drawer;
    }

    /// Returns focus to the workspace if the Drawer has focus and can no longer hold it.
    ///
    /// Everything that can close the Drawer or remove a window from it calls this afterwards.
    fn update_focus_target(&mut self) {
        if !self.drawer_can_take_focus() {
            self.focus_target = FocusTarget::Workspace;
        }
    }

    /// Moves focus between the workspace and the Drawer.
    ///
    /// Opens the Drawer first when it is closed. Does nothing when the Drawer has no windows.
    pub fn focus_drawer_toggle(&mut self) {
        if self.drawer_has_focus() {
            self.focus_target = FocusTarget::Workspace;
            return;
        }

        if self.drawer.active_window().is_none() {
            return;
        }

        if !self.drawer.is_open() {
            self.toggle_drawer_and_view();
        }
        self.focus_drawer();
    }

    /// Moves a workspace window into the Drawer: the given window, or the focused window when
    /// `window` is `None`.
    ///
    /// The window becomes the Drawer's active window. Focus stays on the workspace, and the
    /// Drawer stays open or closed as it was.
    pub fn move_window_to_drawer(&mut self, window: Option<&W::Id>) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if window.is_none() || window == Some(move_.tile.window().id()) {
                return;
            }
        }

        let source = match window {
            Some(window) => self.window_holder(window),
            None => self.focus_target(),
        };
        let Some(HolderRef::Workspace { workspace, .. }) = source else {
            return;
        };
        let Some(window) = window.or_else(|| workspace.active_window().map(|win| win.id())) else {
            return;
        };
        let window = window.clone();

        let Some(mut removed) = self.remove_window(&window, Transaction::new()) else {
            return;
        };
        removed.tile.stop_move_animations();

        self.drawer.add_tile(removed.tile);
    }

    /// Moves a Drawer window out to the current workspace as a new column: the given window, or
    /// the Drawer's active window when `window` is `None`.
    ///
    /// The Drawer's active window gets focus on the workspace, so the workspace becomes the
    /// focus target. A window given by id does not get focus, and the focus target changes only
    /// when the Drawer had focus and this was its last window.
    pub fn move_window_out_of_drawer(&mut self, window: Option<&W::Id>) {
        let activate = if window.is_some() {
            ActivateWindow::No
        } else {
            ActivateWindow::Yes
        };

        let Some(window) = window.or_else(|| self.drawer.active_window().map(|win| win.id()))
        else {
            return;
        };
        if !self.drawer.has_window(window) {
            return;
        }
        let window = window.clone();

        let mut removed = self.drawer.remove_tile(&window, Transaction::new());
        removed.tile.stop_move_animations();

        if activate == ActivateWindow::Yes {
            // Focus follows the window to the workspace.
            self.focus_target = FocusTarget::Workspace;
        }
        self.update_focus_target();

        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                active_monitor_idx,
                ..
            } => {
                let mon = &mut monitors[*active_monitor_idx];
                let ws = &mon.workspaces[mon.active_workspace_idx];
                let ws_id = ws.id();
                let width =
                    ws.scrolling_width_for_moved_in(removed.tile.window(), removed.is_floating);

                mon.add_tile(
                    removed.tile,
                    MonitorAddWindowTarget::Workspace {
                        id: ws_id,
                        column_idx: None,
                    },
                    activate,
                    true,
                    width,
                    false,
                    removed.is_floating,
                    None,
                );
            }
            MonitorSet::NoOutputs { workspaces } => {
                if workspaces.is_empty() {
                    workspaces.push(Workspace::new_no_outputs(
                        self.clock.clone(),
                        self.options.clone(),
                    ));
                }
                let ws = &mut workspaces[0];
                let width =
                    ws.scrolling_width_for_moved_in(removed.tile.window(), removed.is_floating);

                ws.add_tile(
                    removed.tile,
                    WorkspaceAddWindowTarget::Auto,
                    activate,
                    width,
                    false,
                    removed.is_floating,
                    None,
                );
            }
        }
    }

    /// Returns the indexes of the monitor and of the workspace that the target of a move out of
    /// the Drawer names now.
    fn resolve_drawer_move_target(&self, target: DrawerMoveTarget<'_>) -> Option<(usize, usize)> {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &self.monitor_set
        else {
            return None;
        };

        let active = &monitors[*active_monitor_idx];
        let (monitor_idx, workspace_idx) = match target {
            DrawerMoveTarget::Workspace(idx) => (*active_monitor_idx, idx),
            DrawerMoveTarget::WorkspaceUp => (
                *active_monitor_idx,
                active.active_workspace_idx.saturating_sub(1),
            ),
            DrawerMoveTarget::WorkspaceDown => {
                (*active_monitor_idx, active.active_workspace_idx + 1)
            }
            DrawerMoveTarget::Output(output, idx) => {
                let monitor_idx = monitors.iter().position(|mon| &mon.output == output)?;
                let idx = idx.unwrap_or(monitors[monitor_idx].active_workspace_idx);
                (monitor_idx, idx)
            }
        };
        let mon = &monitors[monitor_idx];
        let workspace_idx = workspace_idx.min(mon.workspaces.len() - 1);
        Some((monitor_idx, workspace_idx))
    }

    /// Takes the Drawer's active column out to a workspace, as its new column next to that
    /// workspace's active column.
    ///
    /// The column gets the default column width of the workspace, as a window moved out of the
    /// Drawer does. With `activate`, focus follows the column: its workspace and output become
    /// the active ones, and the workspace becomes the focus target. Without it, focus stays in
    /// the Drawer for as long as the Drawer holds a window.
    fn move_drawer_column_out(&mut self, target: DrawerMoveTarget<'_>, activate: bool) {
        let Some((monitor_idx, workspace_idx)) = self.resolve_drawer_move_target(target) else {
            return;
        };
        let MonitorSet::Normal { monitors, .. } = &self.monitor_set else {
            return;
        };
        let ws = &monitors[monitor_idx].workspaces[workspace_idx];

        let Some(mut column) = self.drawer.remove_active_column() else {
            return;
        };

        let (tile, _) = column.tiles().next().unwrap();
        let width = ws.scrolling_width_for_moved_in(tile.window(), false);
        column.set_width(width);

        self.add_column_by_idx(monitor_idx, workspace_idx, column, activate);

        if activate {
            self.focus_target = FocusTarget::Workspace;
        }
        self.update_focus_target();
    }

    /// Returns whether a window move with this `window` argument takes its window from the
    /// Drawer: the given window is a Drawer window, or no window is given and the Drawer has
    /// focus.
    fn is_drawer_move_source(&self, window: Option<&W::Id>) -> bool {
        match window {
            Some(window) => self.drawer.has_window(window),
            None => self.drawer_has_focus(),
        }
    }

    /// Returns whether focus follows a window that a window move takes out of the Drawer.
    ///
    /// With `ActivateWindow::Smart`, focus follows the window that has focus.
    fn activate_drawer_window_moved_out(
        &self,
        window: Option<&W::Id>,
        activate: ActivateWindow,
    ) -> bool {
        activate.map_smart(|| {
            self.drawer_has_focus()
                && window.is_none_or(|window| {
                    self.drawer.active_window().map(|win| win.id()) == Some(window)
                })
        })
    }

    /// Takes a window out of the Drawer to a workspace, as its new column next to that
    /// workspace's active column: the given window, or the Drawer's active window when `window`
    /// is `None`.
    ///
    /// The width and the focus are as in `move_drawer_column_out()`. A dialog of a Drawer window
    /// stays floating on the workspace.
    fn move_drawer_window_out(
        &mut self,
        window: Option<&W::Id>,
        target: DrawerMoveTarget<'_>,
        activate: bool,
    ) {
        let Some((monitor_idx, workspace_idx)) = self.resolve_drawer_move_target(target) else {
            return;
        };

        let Some(window) = window.or_else(|| self.drawer.active_window().map(|win| win.id()))
        else {
            return;
        };
        if !self.drawer.has_window(window) {
            return;
        }
        let window = window.clone();

        let mut removed = self.drawer.remove_tile(&window, Transaction::new());
        removed.tile.stop_move_animations();

        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            unreachable!()
        };

        let mon = &mut monitors[monitor_idx];
        let ws = &mon.workspaces[workspace_idx];
        let ws_id = ws.id();
        let width = ws.scrolling_width_for_moved_in(removed.tile.window(), removed.is_floating);

        let activate_window = if activate {
            ActivateWindow::Yes
        } else {
            ActivateWindow::No
        };
        mon.add_tile(
            removed.tile,
            MonitorAddWindowTarget::Workspace {
                id: ws_id,
                column_idx: None,
            },
            activate_window,
            true,
            width,
            false,
            removed.is_floating,
            None,
        );

        if activate {
            *active_monitor_idx = monitor_idx;
            self.focus_target = FocusTarget::Workspace;
        }
        self.update_focus_target();
        self.update_drawer_output();
    }

    /// Renders the Drawer if the given output shows it now at the given place.
    ///
    /// Call this once for each `DrawerPlace`, at that place in the order of drawing. The Drawer
    /// is drawn by the call whose place is the current one.
    pub fn render_drawer_for_output<R: NiriRenderer>(
        &self,
        ctx: RenderCtx<R>,
        output: &Output,
        place: DrawerPlace,
        focus_ring: bool,
        push: &mut dyn FnMut(DrawerRenderElement<R>),
    ) {
        if self.drawer_place(output) != Some(place) {
            return;
        }

        self.drawer.render(ctx, focus_ring, push);
    }

    /// Returns whether the given output draws the Drawer's urgent line now.
    ///
    /// The line is on the output that the Drawer would open on, while the Drawer is closed and
    /// one of its windows is urgent. A focused fullscreen workspace window hides it, as it
    /// hides the Drawer.
    pub fn is_drawer_urgent_line_shown(&self, output: &Output) -> bool {
        self.is_drawer_layer_shown(output) && self.drawer.is_urgent_line_shown()
    }

    /// Renders the Drawer's urgent line if the given output draws it now.
    pub fn render_drawer_urgent_line_for_output(
        &self,
        output: &Output,
        push: &mut dyn FnMut(SolidColorRenderElement),
    ) {
        if !self.is_drawer_urgent_line_shown(output) {
            return;
        }

        self.drawer.render_urgent_line(push);
    }

    pub fn set_monitors_overview_state(&mut self) {
        let MonitorSet::Normal { monitors, .. } = &mut self.monitor_set else {
            return;
        };

        for mon in monitors {
            mon.overview_open = self.overview_open;
            mon.set_overview_progress(self.overview_progress.as_ref());
        }
    }

    pub fn toggle_overview(&mut self) {
        self.overview_open = !self.overview_open;

        let from = self.overview_progress.take().map_or(0., |p| p.value());
        let to = if self.overview_open { 1. } else { 0. };

        self.overview_progress = Some(OverviewProgress::Animation(Animation::new(
            self.clock.clone(),
            from,
            to,
            0.,
            self.options.animations.overview_open_close.0,
        )));

        self.set_monitors_overview_state();
    }

    pub fn open_overview(&mut self) -> bool {
        if self.overview_open {
            return false;
        }

        self.toggle_overview();
        true
    }

    pub fn close_overview(&mut self) -> bool {
        if !self.overview_open {
            return false;
        }

        self.toggle_overview();
        true
    }

    pub fn toggle_overview_to_workspace(&mut self, ws_idx: usize) {
        let config = self.options.animations.overview_open_close.0;
        if let Some(mon) = self.active_monitor() {
            mon.activate_workspace_with_anim_config(ws_idx, Some(config));
        }
        self.toggle_overview();
    }

    pub fn start_open_animation_for_window(&mut self, window: &W::Id) {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if move_.tile.window().id() == window {
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(window) {
            holder.start_open_animation(window);
        }
    }

    pub fn store_unmap_snapshot(
        &mut self,
        renderer: &mut GlesRenderer,
        xray: Option<&mut Xray>,
        xray_has_blocked_out_layers: bool,
        window: &W::Id,
    ) {
        let _span = tracy_client::span!("Layout::store_unmap_snapshot");

        let zoom = self.overview_zoom();

        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if move_.tile.window().id() == window {
                let pos_within_output = move_.tile_render_location(zoom);

                // Computation matches update_render_elements().
                let view_rect =
                    Rectangle::new(pos_within_output.upscale(-1.), output_size(&move_.output))
                        .downscale(zoom);
                move_.tile.update_render_elements(false, view_rect);

                move_.tile.store_unmap_snapshot_if_empty(
                    renderer,
                    xray,
                    xray_has_blocked_out_layers,
                    XrayPos::new(pos_within_output, zoom),
                );
                return;
            }
        }

        let Some(location) = self.window_location(window) else {
            return;
        };

        match (location, &mut self.monitor_set) {
            (
                HolderLocation::Workspace {
                    monitor_idx: Some(mon_idx),
                    workspace_idx,
                },
                MonitorSet::Normal { monitors, .. },
            ) => {
                let mon = &mut monitors[mon_idx];
                if let Some((ws, geo)) =
                    mon.workspaces_with_render_geo_mut(false).nth(workspace_idx)
                {
                    ws.store_unmap_snapshot_if_empty(
                        renderer,
                        xray,
                        xray_has_blocked_out_layers,
                        XrayPos::new(geo.loc, zoom),
                        window,
                    );
                }
            }
            (
                HolderLocation::Workspace {
                    monitor_idx: None,
                    workspace_idx,
                },
                MonitorSet::NoOutputs { workspaces },
            ) => {
                workspaces[workspace_idx].store_unmap_snapshot_if_empty(
                    renderer,
                    xray,
                    xray_has_blocked_out_layers,
                    XrayPos::default(),
                    window,
                );
            }
            (HolderLocation::Drawer, _) => {
                self.drawer.store_unmap_snapshot_if_empty(
                    renderer,
                    xray,
                    xray_has_blocked_out_layers,
                    window,
                );
            }
            _ => (),
        }
    }

    pub fn clear_unmap_snapshot(&mut self, window: &W::Id) {
        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if move_.tile.window().id() == window {
                let _ = move_.tile.take_unmap_snapshot();
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(window) {
            holder.clear_unmap_snapshot(window);
        }
    }

    pub fn start_close_animation_for_window(
        &mut self,
        renderer: &mut GlesRenderer,
        window: &W::Id,
        blocker: TransactionBlocker,
    ) {
        let _span = tracy_client::span!("Layout::start_close_animation_for_window");

        let zoom = self.overview_zoom();

        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            if move_.tile.window().id() == window {
                let Some(snapshot) = move_.tile.take_unmap_snapshot() else {
                    return;
                };
                let tile_pos = move_.tile_render_location(zoom);
                let tile_size = move_.tile.tile_size();

                let output = move_.output.clone();
                let pointer_pos_within_output = move_.pointer_pos_within_output;
                let Some(mon) = self.monitor_for_output_mut(&output) else {
                    return;
                };
                let Some((ws, ws_geo)) = mon.workspace_under(pointer_pos_within_output) else {
                    return;
                };
                let idx = mon.idx_of_ws(ws.id()).unwrap();
                let ws = &mut mon.workspaces[idx];

                let tile_pos = tile_pos - ws_geo.loc;
                ws.start_close_animation_for_tile(renderer, snapshot, tile_size, tile_pos, blocker);
                return;
            }
        }

        if let Some(mut holder) = self.window_holder_mut(window) {
            holder.start_close_animation_for_window(renderer, window, blocker);
        }
    }

    pub fn render_interactive_move_for_output<R: NiriRenderer>(
        &self,
        ctx: RenderCtx<R>,
        output: &Output,
        push: &mut dyn FnMut(RescaleRenderElement<TileRenderElement<R>>),
    ) {
        if self.update_render_elements_time != self.clock.now() {
            error!("clock moved between updating render elements and rendering");
        }

        let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move else {
            return;
        };

        if &move_.output != output {
            return;
        }

        let scale = Scale::from(move_.output.current_scale().fractional_scale());
        let zoom = self.overview_zoom();
        let pos_in_backdrop = move_.tile_render_location(zoom);
        let xray_pos = XrayPos::new(pos_in_backdrop, zoom);

        move_
            .tile
            .render(ctx, pos_in_backdrop, xray_pos, true, &mut |elem| {
                push(RescaleRenderElement::from_element(
                    elem,
                    pos_in_backdrop.to_physical_precise_round(scale),
                    zoom,
                ));
            });
    }

    pub fn refresh(&mut self, is_active: bool) {
        let _span = tracy_client::span!("Layout::refresh");

        self.is_active = is_active;

        let mut ongoing_scrolling_dnd = self.dnd.is_some().then_some(true);

        if let Some(InteractiveMoveState::Moving(move_)) = &mut self.interactive_move {
            let win = move_.tile.window_mut();

            win.set_active_in_column(true);
            win.set_floating(move_.is_floating);
            win.set_activated(true);

            win.set_interactive_resize(None);

            win.set_bounds(output_size(&move_.output).to_i32_round());

            win.send_pending_configure();
            win.refresh();

            ongoing_scrolling_dnd.get_or_insert(!move_.is_floating);
        } else if let Some(InteractiveMoveState::Starting { window_id, .. }) =
            &self.interactive_move
        {
            ongoing_scrolling_dnd.get_or_insert_with(|| {
                self.window_holder(window_id)
                    .is_some_and(|holder| !holder.is_floating(window_id))
            });
        }

        let workspace_is_active = self.is_focus_target_active(FocusTarget::Workspace);
        let drawer_is_active = self.is_focus_target_active(FocusTarget::Drawer);

        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                active_monitor_idx,
                ..
            } => {
                for (idx, mon) in monitors.iter_mut().enumerate() {
                    let is_active = workspace_is_active && idx == *active_monitor_idx;

                    if ongoing_scrolling_dnd.is_some() && self.overview_open {
                        // Begin the scroll on new monitors and when opening the overview.
                        mon.dnd_scroll_gesture_begin();
                    } else if !self.overview_open {
                        mon.dnd_scroll_gesture_end();
                    }

                    for (ws_idx, ws) in mon.workspaces.iter_mut().enumerate() {
                        let is_focused = is_active && ws_idx == mon.active_workspace_idx;
                        ws.refresh(is_active, is_focused);

                        if let Some(is_scrolling) = ongoing_scrolling_dnd {
                            // Lock or unlock the view for scrolling interactive move.
                            if is_scrolling {
                                ws.dnd_scroll_gesture_begin();
                            } else {
                                ws.dnd_scroll_gesture_end();
                            }
                        } else {
                            // Cancel the view offset gesture after workspace switches, moves, etc.
                            if !self.overview_open && ws_idx != mon.active_workspace_idx {
                                ws.view_offset_gesture_end(None);
                            }
                        }
                    }
                }
            }
            MonitorSet::NoOutputs { workspaces, .. } => {
                for ws in workspaces {
                    ws.refresh(false, false);
                    ws.view_offset_gesture_end(None);
                }
            }
        }

        // Like the workspaces, the Drawer has no active window while there are no outputs.
        let drawer_is_active = drawer_is_active && self.drawer.output().is_some();
        self.drawer.refresh(drawer_is_active, drawer_is_active);

        // Lock or unlock the Drawer's view for scrolling interactive move, as on the workspaces.
        if let Some(is_scrolling) = ongoing_scrolling_dnd {
            if is_scrolling {
                self.drawer.space_mut().dnd_scroll_gesture_begin();
            } else {
                self.drawer.space_mut().dnd_scroll_gesture_end();
            }
        }
    }

    pub fn workspaces(
        &self,
    ) -> impl Iterator<Item = (Option<&Monitor<W>>, usize, &Workspace<W>)> + '_ {
        let (iter_normal, iter_no_outputs) = match &self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                let it = monitors.iter().flat_map(|mon| {
                    mon.workspaces
                        .iter()
                        .enumerate()
                        .map(move |(idx, ws)| (Some(mon), idx, ws))
                });

                (Some(it), None)
            }
            MonitorSet::NoOutputs { workspaces } => {
                let it = workspaces
                    .iter()
                    .enumerate()
                    .map(|(idx, ws)| (None, idx, ws));

                (None, Some(it))
            }
        };

        let iter_normal = iter_normal.into_iter().flatten();
        let iter_no_outputs = iter_no_outputs.into_iter().flatten();
        iter_normal.chain(iter_no_outputs)
    }

    pub fn workspaces_mut(&mut self) -> impl Iterator<Item = &mut Workspace<W>> + '_ {
        let (iter_normal, iter_no_outputs) = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                let it = monitors
                    .iter_mut()
                    .flat_map(|mon| mon.workspaces.iter_mut());

                (Some(it), None)
            }
            MonitorSet::NoOutputs { workspaces } => {
                let it = workspaces.iter_mut();

                (None, Some(it))
            }
        };

        let iter_normal = iter_normal.into_iter().flatten();
        let iter_no_outputs = iter_no_outputs.into_iter().flatten();
        iter_normal.chain(iter_no_outputs)
    }

    pub fn windows(&self) -> impl Iterator<Item = (Option<&Monitor<W>>, &W)> {
        let moving_window = self
            .interactive_move
            .as_ref()
            .and_then(|x| x.moving())
            .map(|move_| (self.monitor_for_output(&move_.output), move_.tile.window()))
            .into_iter();

        let rest = self
            .held_windows()
            .map(|(holder, win)| (holder.monitor(), win));

        moving_window.chain(rest)
    }

    /// Visits every window that a holder holds, with its holder.
    ///
    /// The interactively moved window has no holder and is not visited.
    pub fn held_windows(&self) -> impl Iterator<Item = (HolderRef<'_, W>, &W)> + '_ {
        let workspace_windows =
            self.workspaces()
                .flat_map(|(monitor, workspace_idx, workspace)| {
                    let holder = HolderRef::Workspace {
                        monitor,
                        workspace_idx,
                        workspace,
                    };
                    workspace.windows().map(move |win| (holder, win))
                });

        let drawer = self.drawer_holder();
        let drawer_windows = self.drawer.windows().map(move |win| (drawer, win));

        workspace_windows.chain(drawer_windows)
    }

    /// Visits every window that a holder holds.
    ///
    /// The interactively moved window has no holder and is not visited.
    pub fn held_windows_mut(&mut self) -> impl Iterator<Item = &mut W> + '_ {
        let (iter_normal, iter_no_outputs) = match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                let it = monitors
                    .iter_mut()
                    .flat_map(|mon| mon.workspaces.iter_mut());

                (Some(it), None)
            }
            MonitorSet::NoOutputs { workspaces } => (None, Some(workspaces.iter_mut())),
        };

        let workspace_windows = iter_normal
            .into_iter()
            .flatten()
            .chain(iter_no_outputs.into_iter().flatten())
            .flat_map(|ws| ws.windows_mut());

        workspace_windows.chain(self.drawer.windows_mut())
    }

    /// Returns the urgent window that was marked urgent most recently.
    pub fn most_recent_urgent_window(&self) -> Option<&W> {
        self.windows()
            .filter_map(|(_, win)| Some((win.urgency().serial()?, win)))
            .max_by_key(|(serial, _)| *serial)
            .map(|(_, win)| win)
    }

    pub fn has_window(&self, window: &W::Id) -> bool {
        self.windows().any(|(_, win)| win.id() == window)
    }

    pub fn is_overview_open(&self) -> bool {
        self.overview_open
    }
}

/// A workspace that is visible on its monitor, with its render geometry.
struct VisibleWorkspace<'a, W: LayoutElement> {
    mon: &'a Monitor<W>,
    ws: &'a Workspace<W>,
    ws_geo: Rectangle<f64, Logical>,
}

impl<W: LayoutElement> Default for MonitorSet<W> {
    fn default() -> Self {
        Self::NoOutputs { workspaces: vec![] }
    }
}

fn compute_overview_zoom(options: &Options, overview_progress: Option<f64>) -> f64 {
    // Clamp to some sane values.
    let zoom = options.overview.zoom.clamp(0.0001, 0.75);

    if let Some(p) = overview_progress {
        (1. - p * (1. - zoom)).max(0.0001)
    } else {
        1.
    }
}
