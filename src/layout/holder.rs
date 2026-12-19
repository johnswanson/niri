//! Holders: the places in the layout that hold windows.
//!
//! A window that is not being interactively moved is held by exactly one holder. The layout finds
//! holders through its lookups (`Layout::focus_target()`, `Layout::window_holder()` and their
//! variants), and code that acts on a window or on the focused window goes through the holder
//! instead of reaching for a workspace directly.

use niri_ipc::{ColumnDisplay, PositionChange, SizeChange};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::output::Output;
use smithay::utils::{Logical, Point, Rectangle, Serial};

use super::drawer::Drawer;
use super::monitor::Monitor;
use super::scrolling::ScrollDirection;
use super::workspace::Workspace;
use super::LayoutElement;
use crate::utils::transaction::TransactionBlocker;
use crate::utils::ResizeEdge;

/// Position of a holder in the layout.
///
/// Stays valid only until the layout changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HolderLocation {
    Workspace {
        /// Index of the workspace's monitor, or `None` when there are no outputs.
        monitor_idx: Option<usize>,
        /// Index of the workspace on its monitor, or among all workspaces when there are no
        /// outputs.
        workspace_idx: usize,
    },
    /// The Drawer, which is in the layout once and on no monitor.
    Drawer,
}

/// Which focus target has focus: the place that the actions on the focused window or column act
/// on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FocusTarget {
    /// The active workspace of the active monitor.
    Workspace,
    /// The Drawer. It has focus only while it is open and holds a window.
    Drawer,
}

/// Shared reference to a holder.
pub enum HolderRef<'a, W: LayoutElement> {
    Workspace {
        /// The workspace's monitor, or `None` when there are no outputs.
        monitor: Option<&'a Monitor<W>>,
        /// Index of the workspace on its monitor, or among all workspaces when there are no
        /// outputs.
        workspace_idx: usize,
        workspace: &'a Workspace<W>,
    },
    Drawer {
        /// The monitor that draws the Drawer now, or `None` when the Drawer is not visible or
        /// there are no outputs.
        monitor: Option<&'a Monitor<W>>,
        drawer: &'a Drawer<W>,
    },
}

/// Mutable reference to a holder.
pub enum HolderMut<'a, W: LayoutElement> {
    Workspace(&'a mut Workspace<W>),
    Drawer(&'a mut Drawer<W>),
}

// Manual impls because the derives would require W: Clone.
impl<W: LayoutElement> Clone for HolderRef<'_, W> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<W: LayoutElement> Copy for HolderRef<'_, W> {}

/// Defines methods that forward to the same method of whichever holder this is.
macro_rules! forward_to_holder {
    ($(
        $vis:vis fn $name:ident(&$($mut:ident)? self $(, $arg:ident: $ty:ty)* $(,)?) $(-> $ret:ty)?;
    )*) => {
        $(
            $vis fn $name(&$($mut)? self $(, $arg: $ty)*) $(-> $ret)? {
                match self {
                    Self::Workspace(workspace) => workspace.$name($($arg),*),
                    Self::Drawer(drawer) => drawer.space_mut().$name($($arg),*),
                }
            }
        )*
    };
}

impl<'a, W: LayoutElement> HolderRef<'a, W> {
    /// Monitor that shows this holder, if any.
    pub fn monitor(&self) -> Option<&'a Monitor<W>> {
        match self {
            Self::Workspace { monitor, .. } => *monitor,
            Self::Drawer { monitor, .. } => *monitor,
        }
    }

    /// Output that shows this holder, if any.
    pub fn output(&self) -> Option<&'a Output> {
        self.monitor().map(|mon| mon.output())
    }

    pub fn active_window(&self) -> Option<&'a W> {
        match self {
            Self::Workspace { workspace, .. } => workspace.active_window(),
            Self::Drawer { drawer, .. } => drawer.space().active_window(),
        }
    }

    pub fn is_floating(&self, id: &W::Id) -> bool {
        match self {
            Self::Workspace { workspace, .. } => workspace.is_floating(id),
            Self::Drawer { drawer, .. } => drawer.space().is_floating(id),
        }
    }

    pub fn scroll_amount_to_activate(&self, window: &W::Id) -> f64 {
        match self {
            Self::Workspace { workspace, .. } => workspace.scroll_amount_to_activate(window),
            Self::Drawer { drawer, .. } => drawer.space().scroll_amount_to_activate(window),
        }
    }

    pub fn popup_target_rect(
        &self,
        window: &W::Id,
        overflow: bool,
    ) -> Option<Rectangle<f64, Logical>> {
        match self {
            Self::Workspace { workspace, .. } => workspace.popup_target_rect(window, overflow),
            Self::Drawer { drawer, .. } => drawer.space().popup_target_rect(window, overflow),
        }
    }
}

impl<'a, W: LayoutElement> HolderMut<'a, W> {
    pub fn active_window_mut(self) -> Option<&'a mut W> {
        match self {
            Self::Workspace(workspace) => workspace.active_window_mut(),
            Self::Drawer(drawer) => drawer.space_mut().active_window_mut(),
        }
    }

    /// Moves the window between the floating and the tiling layout.
    ///
    /// Does nothing in the Drawer: its floating layout holds only the dialogs of its windows.
    pub fn toggle_window_floating(&mut self, id: Option<&W::Id>) {
        match self {
            Self::Workspace(workspace) => workspace.toggle_window_floating(id),
            Self::Drawer(_) => (),
        }
    }

    /// Moves the window to the floating or to the tiling layout.
    ///
    /// Does nothing in the Drawer: its floating layout holds only the dialogs of its windows.
    pub fn set_window_floating(&mut self, id: Option<&W::Id>, floating: bool) {
        match self {
            Self::Workspace(workspace) => workspace.set_window_floating(id, floating),
            Self::Drawer(_) => (),
        }
    }

    /// Puts the window in or out of fullscreen.
    ///
    /// In the Drawer, fullscreen is windowed fullscreen: the window is told that it is
    /// fullscreen, and it stays a tile of its column.
    pub fn set_fullscreen(&mut self, window: &W::Id, is_fullscreen: bool) {
        match self {
            Self::Workspace(workspace) => workspace.set_fullscreen(window, is_fullscreen),
            Self::Drawer(drawer) => drawer.set_fullscreen(window, is_fullscreen),
        }
    }

    /// Toggles fullscreen on the window: windowed fullscreen in the Drawer.
    pub fn toggle_fullscreen(&mut self, window: &W::Id) {
        match self {
            Self::Workspace(workspace) => workspace.toggle_fullscreen(window),
            Self::Drawer(drawer) => drawer.toggle_fullscreen(window),
        }
    }

    forward_to_holder! {
        // Actions on the focused window or column.
        pub fn move_left(&mut self, focus: bool) -> bool;
        pub fn move_right(&mut self, focus: bool) -> bool;
        pub fn move_column_to_first(&mut self, focus: bool);
        pub fn move_column_to_last(&mut self, focus: bool);
        pub fn move_column_to_index(&mut self, index: usize, focus: bool);
        pub fn move_down(&mut self, focus: bool) -> bool;
        pub fn move_up(&mut self, focus: bool) -> bool;
        pub fn focus_left(&mut self) -> bool;
        pub fn focus_right(&mut self) -> bool;
        pub fn focus_column_first(&mut self);
        pub fn focus_column_last(&mut self);
        pub fn focus_column_right_or_first(&mut self);
        pub fn focus_column_left_or_last(&mut self);
        pub fn focus_column(&mut self, index: usize);
        pub fn focus_window_in_column(&mut self, index: u8);
        pub fn focus_down(&mut self) -> bool;
        pub fn focus_up(&mut self) -> bool;
        pub fn focus_down_or_left(&mut self);
        pub fn focus_down_or_right(&mut self);
        pub fn focus_up_or_left(&mut self);
        pub fn focus_up_or_right(&mut self);
        pub fn focus_window_top(&mut self);
        pub fn focus_window_bottom(&mut self);
        pub fn focus_window_down_or_top(&mut self);
        pub fn focus_window_up_or_bottom(&mut self);
        pub fn consume_into_column(&mut self);
        pub fn expel_from_column(&mut self);
        pub fn swap_window_in_direction(&mut self, direction: ScrollDirection, focus: bool);
        pub fn toggle_column_tabbed_display(&mut self);
        pub fn set_column_display(&mut self, display: ColumnDisplay);
        pub fn center_column(&mut self);
        pub fn center_visible_columns(&mut self);
        pub fn toggle_width(&mut self, forwards: bool);
        pub fn toggle_full_width(&mut self);
        pub fn set_column_width(&mut self, change: SizeChange);
        pub fn expand_column_to_available_width(&mut self);
        pub fn focus_floating(&mut self);
        pub fn focus_tiling(&mut self);
        pub fn switch_focus_floating_tiling(&mut self);

        // Actions on the given window, or on the focused one when the window is `None`.
        pub fn consume_or_expel_window_left(&mut self, window: Option<&W::Id>);
        pub fn consume_or_expel_window_right(&mut self, window: Option<&W::Id>);
        pub fn center_window(&mut self, id: Option<&W::Id>);
        pub fn toggle_window_width(&mut self, window: Option<&W::Id>, forwards: bool);
        pub fn toggle_window_height(&mut self, window: Option<&W::Id>, forwards: bool);
        pub fn set_window_width(&mut self, window: Option<&W::Id>, change: SizeChange);
        pub fn set_window_height(&mut self, window: Option<&W::Id>, change: SizeChange);
        pub fn reset_window_height(&mut self, window: Option<&W::Id>);
        pub fn move_floating_window(
            &mut self,
            id: Option<&W::Id>,
            x: PositionChange,
            y: PositionChange,
            animate: bool,
        );

        // Operations on a window that this holder holds.
        pub fn update_window(&mut self, window: &W::Id, serial: Option<Serial>);
        pub fn descendants_added(&mut self, id: &W::Id) -> bool;
        pub fn set_maximized(&mut self, window: &W::Id, maximize: bool);
        pub fn toggle_maximized(&mut self, window: &W::Id);
        pub fn interactive_resize_begin(&mut self, window: W::Id, edges: ResizeEdge) -> bool;
        pub fn interactive_resize_update(
            &mut self,
            window: &W::Id,
            delta: Point<f64, Logical>,
        ) -> bool;
        pub fn interactive_resize_end(&mut self, window: Option<&W::Id>);
        pub fn start_open_animation(&mut self, id: &W::Id) -> bool;
        pub fn clear_unmap_snapshot(&mut self, window: &W::Id);
        pub fn start_close_animation_for_window(
            &mut self,
            renderer: &mut GlesRenderer,
            window: &W::Id,
            blocker: TransactionBlocker,
        );
    }
}
