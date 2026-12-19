use super::*;

fn add_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn drawer_window(layout: &Layout<TestWindow>, id: usize) -> &TestWindow {
    layout
        .drawer()
        .windows()
        .find(|win| *win.id() == id)
        .expect("the window must be in the Drawer")
}

fn workspace_window(layout: &Layout<TestWindow>, id: usize) -> &TestWindow {
    layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.windows())
        .find(|win| *win.id() == id)
        .expect("the window must be on a workspace")
}

// Size of the only tile of a Drawer column: the Drawer is a third of the 1280 px wide output,
// less a 16 px gap on each side.
const DRAWER_TILE_SIZE: (i32, i32) = (395, 688);

#[track_caller]
fn assert_windowed_fullscreen_in_drawer_column(layout: &Layout<TestWindow>, id: usize) {
    let win = drawer_window(layout, id);
    assert!(win.is_pending_windowed_fullscreen());
    assert!(!win.pending_sizing_mode().is_fullscreen());
    assert_eq!(win.requested_size(), Some(Size::from(DRAWER_TILE_SIZE)));
}

#[track_caller]
fn assert_ordinary_drawer_column(layout: &Layout<TestWindow>, id: usize) {
    let win = drawer_window(layout, id);
    assert!(!win.is_pending_windowed_fullscreen());
    assert!(!win.pending_sizing_mode().is_fullscreen());
    assert_eq!(win.requested_size(), Some(Size::from(DRAWER_TILE_SIZE)));
}

#[test]
fn set_fullscreen_on_drawer_window_gives_windowed_fullscreen() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::SetFullscreenWindow {
            window: 1,
            is_fullscreen: true,
        },
    ]);

    assert_windowed_fullscreen_in_drawer_column(&layout, 1);
}

#[test]
fn toggle_fullscreen_on_drawer_window_toggles_windowed_fullscreen() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FullscreenWindow(1),
    ]);
    assert_windowed_fullscreen_in_drawer_column(&layout, 1);

    check_ops_on_layout(&mut layout, [Op::Communicate(1), Op::FullscreenWindow(1)]);
    assert_ordinary_drawer_column(&layout, 1);
}

// The `fullscreen-window` bind acts on the window that the layout reports as focused.
#[test]
fn toggle_fullscreen_on_the_focused_window_with_the_drawer_in_focus_leaves_the_workspace_alone() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FocusDrawerToggle,
    ]);
    assert!(layout.drawer_has_focus());

    let focused = *layout.focus().expect("a window must have focus").id();
    assert_eq!(focused, 1);
    layout.toggle_fullscreen(&focused);
    layout.verify_invariants();

    assert_windowed_fullscreen_in_drawer_column(&layout, 1);
    let win = workspace_window(&layout, 2);
    assert!(!win.is_pending_windowed_fullscreen());
    assert!(!win.pending_sizing_mode().is_fullscreen());
}

#[test]
fn unset_fullscreen_returns_drawer_window_to_an_ordinary_tile() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::SetFullscreenWindow {
            window: 1,
            is_fullscreen: true,
        },
        Op::Communicate(1),
        Op::SetFullscreenWindow {
            window: 1,
            is_fullscreen: false,
        },
    ]);

    assert_ordinary_drawer_column(&layout, 1);
}

#[test]
fn window_that_opens_fullscreen_in_the_drawer_gets_windowed_fullscreen() {
    let mut layout = check_ops([Op::AddOutput(1)]);

    // A window that was told at its initial configure to be fullscreen.
    let mut win = TestWindow::new(TestWindowParams::new(1));
    win.request_size(Size::from((1280, 720)), SizingMode::Fullscreen, false, None);
    win.communicate();

    let width = layout.drawer().resolve_default_width(None, false);
    layout.add_window(
        win,
        AddWindowTarget::Drawer,
        width,
        None,
        false,
        false,
        ActivateWindow::default(),
    );
    layout.verify_invariants();

    assert_windowed_fullscreen_in_drawer_column(&layout, 1);
}

#[test]
fn fullscreen_window_moved_to_drawer_arrives_as_an_ordinary_column() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::FullscreenWindow(1),
        Op::Communicate(1),
        Op::MoveWindowToDrawer { id: Some(1) },
    ]);

    assert_ordinary_drawer_column(&layout, 1);
}

#[test]
fn fullscreen_window_that_was_floating_moved_to_drawer_arrives_as_an_ordinary_column() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams {
                is_floating: true,
                ..TestWindowParams::new(1)
            },
        },
        Op::FullscreenWindow(1),
        Op::Communicate(1),
        Op::MoveWindowToDrawer { id: Some(1) },
    ]);

    assert_ordinary_drawer_column(&layout, 1);
    assert!(!layout.window_holder(&1).unwrap().is_floating(&1));
}

#[test]
fn windowed_fullscreen_drawer_window_moved_out_stays_in_windowed_fullscreen() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FullscreenWindow(1),
        Op::Communicate(1),
        Op::MoveWindowOutOfDrawer { id: Some(1) },
        Op::Communicate(1),
    ]);

    let win = workspace_window(&layout, 1);
    assert!(win.is_pending_windowed_fullscreen());
    assert!(win.is_windowed_fullscreen());
    assert!(!win.pending_sizing_mode().is_fullscreen());
}

#[test]
#[should_panic(expected = "a Drawer window must not be pending true fullscreen")]
fn invariant_check_rejects_truly_fullscreen_drawer_window() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: Some(1) },
    ]);

    // Make the Drawer's window truly fullscreen behind the layout's back.
    let mut window = drawer_window(&layout, 1).clone();
    window.request_size(Size::from((1280, 720)), SizingMode::Fullscreen, false, None);

    layout.verify_invariants();
}
