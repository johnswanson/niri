use super::*;

/// What the layout has under a point.
#[derive(Debug, PartialEq)]
enum Under {
    WorkspaceWindow(usize, Kind),
    DrawerWindow(usize, Kind),
    DrawerPanel,
    Nothing,
}

#[derive(Debug, PartialEq)]
enum Kind {
    Input,
    Activate,
}

use Kind::*;
use Under::*;

fn kind(hit: HitType) -> Kind {
    match hit {
        HitType::Input { .. } => Input,
        HitType::Activate { .. } => Activate,
    }
}

fn under(layout: &Layout<TestWindow>, x: f64, y: f64) -> Under {
    let output = layout.outputs().next().unwrap().clone();
    let pos = Point::from((x, y));

    let rv = match layout.hit_under(&output, pos) {
        Some(LayoutHit::Window(win, hit)) => WorkspaceWindow(*win.id(), kind(hit)),
        Some(LayoutHit::Drawer(DrawerHit::Window(win, hit))) => DrawerWindow(*win.id(), kind(hit)),
        Some(LayoutHit::Drawer(DrawerHit::Panel)) => DrawerPanel,
        None => Nothing,
    };

    // The other lookups agree with hit_under().
    let window = layout.window_under(&output, pos).map(|(win, _)| *win.id());
    let (expected_window, over_drawer) = match rv {
        WorkspaceWindow(id, _) => (Some(id), false),
        DrawerWindow(id, _) => (Some(id), true),
        DrawerPanel => (None, true),
        Nothing => (None, false),
    };
    assert_eq!(window, expected_window);
    assert_eq!(layout.drawer_under(&output, pos).is_some(), over_drawer);
    if over_drawer {
        assert!(layout.workspace_under(true, &output, pos).is_none());
    }
    // A window that takes real input at the point can be resized from there.
    let takes_input = matches!(rv, WorkspaceWindow(_, Input) | DrawerWindow(_, Input));
    assert_eq!(
        layout.resize_edges_under(&output, pos).is_some(),
        takes_input
    );

    rv
}

fn is_drawer_shown(layout: &Layout<TestWindow>) -> bool {
    let output = layout.outputs().next().unwrap().clone();
    layout.is_drawer_shown(&output)
}

fn floating_window(id: usize, x: f64, y: f64) -> Vec<Op> {
    vec![
        Op::AddWindow {
            params: TestWindowParams {
                is_floating: true,
                ..TestWindowParams::new(id)
            },
        },
        Op::MoveFloatingWindow {
            id: Some(id),
            x: PositionChange::SetFixed(x),
            y: PositionChange::SetFixed(y),
            animate: false,
        },
        Op::Communicate(id),
    ]
}

fn tiled_window(id: usize) -> Vec<Op> {
    vec![
        Op::AddWindow {
            params: TestWindowParams::new(id),
        },
        Op::SetColumnWidth(SizeChange::SetProportion(100.)),
        Op::Communicate(id),
    ]
}

fn drawer_window(id: usize) -> Vec<Op> {
    vec![
        Op::AddWindowToDrawer {
            params: TestWindowParams::new(id),
        },
        Op::Communicate(id),
    ]
}

/// One 1280x720 output. Tiled window 1 spans x 16..1264. Drawer window 2 fills the Drawer, which
/// spans x 853..1280, from x 869. Floating window 3 is 100x200 at (1100, 100), over the Drawer.
/// The Drawer is closed.
fn tiled_drawer_and_floating() -> Layout<TestWindow> {
    let mut ops = vec![Op::AddOutput(1)];
    ops.extend(tiled_window(1));
    ops.extend(drawer_window(2));
    ops.extend(floating_window(3, 1100., 100.));
    ops.push(Op::CompleteAnimations);
    check_ops(ops)
}

#[test]
fn floating_workspace_window_is_above_the_drawer_and_tiled_is_below() {
    let mut layout = tiled_drawer_and_floating();

    assert_eq!(under(&layout, 1150., 200.), WorkspaceWindow(3, Input));
    assert_eq!(under(&layout, 900., 200.), WorkspaceWindow(1, Input));

    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);

    // The floating window is hit where it overlaps the Drawer, and has not moved.
    assert_eq!(under(&layout, 1150., 200.), WorkspaceWindow(3, Input));
    assert_eq!(under(&layout, 1101., 101.), WorkspaceWindow(3, Input));
    let output = layout.outputs().next().unwrap().clone();
    assert!(layout
        .resize_edges_under(&output, Point::from((1150., 200.)))
        .is_some());
    assert!(layout
        .workspace_under(true, &output, Point::from((1150., 200.)))
        .is_some());

    // Beside the floating window the Drawer covers the tiled window.
    assert_eq!(under(&layout, 1099., 200.), DrawerWindow(2, Input));
    assert_eq!(under(&layout, 900., 200.), DrawerWindow(2, Input));
    assert_eq!(under(&layout, 860., 200.), DrawerPanel);
    assert_eq!(under(&layout, 400., 200.), WorkspaceWindow(1, Input));
}

#[test]
fn floating_windows_of_both_workspaces_pass_above_the_drawer_during_a_switch() {
    let mut ops = vec![Op::AddOutput(1)];
    ops.extend(tiled_window(1));
    ops.extend(drawer_window(2));
    ops.extend(floating_window(3, 1100., 450.));
    ops.push(Op::FocusWorkspaceDown);
    ops.extend(tiled_window(4));
    ops.extend(floating_window(5, 1100., 100.));
    ops.extend([Op::OpenDrawer, Op::CompleteAnimations]);
    // Start the switch back to the first workspace and stop midway.
    ops.extend([
        Op::FocusWorkspaceUp,
        Op::AdvanceAnimations { msec_delta: 60 },
    ]);
    let layout = check_ops(ops);

    let output = layout.outputs().next().unwrap().clone();
    let mon = layout.monitor_for_output(&output).unwrap();
    let geos: Vec<_> = mon
        .workspaces_with_render_geo()
        .map(|(ws, geo)| (ws.windows().map(|win| *win.id()).collect::<Vec<_>>(), geo))
        .collect();
    assert_eq!(geos.len(), 2, "both workspaces must be on screen: {geos:?}");
    assert_eq!(geos[0].0, [1, 3]);
    assert_eq!(geos[1].0, [4, 5]);
    assert!(is_drawer_shown(&layout));

    for (floating, tiled, top, (_, geo)) in [(3, 1, 450., &geos[0]), (5, 4, 100., &geos[1])] {
        // The middle of the floating window, which moves with its workspace.
        let y = geo.loc.y + top + 100.;
        assert!((0. ..720.).contains(&y), "window {floating} is off screen");

        assert_eq!(under(&layout, 1150., y), WorkspaceWindow(floating, Input));
        // The Drawer does not move, and covers the tiled window of either workspace.
        assert_eq!(under(&layout, 900., y), DrawerWindow(2, Input));
        assert_eq!(under(&layout, 400., y), WorkspaceWindow(tiled, Input));
    }
}

fn focus_on_open() -> Op {
    Op::UpdateDrawerConfig {
        left: false,
        width: 1. / 3.,
        default_column_width: Some(PresetSize::Proportion(1.)),
        focus_on_open: true,
    }
}

/// One 1280x720 output. Workspace window 1 is fullscreen and has focus. Drawer window 2 is in
/// the closed Drawer.
fn fullscreen_and_drawer() -> Layout<TestWindow> {
    let mut ops = vec![Op::AddOutput(1)];
    ops.extend(tiled_window(1));
    ops.extend(drawer_window(2));
    ops.extend([
        Op::FullscreenWindow(1),
        Op::Communicate(1),
        Op::CompleteAnimations,
    ]);
    let layout = check_ops(ops);
    assert!(is_fullscreen_above_top_layer(&layout));
    layout
}

fn is_fullscreen_above_top_layer(layout: &Layout<TestWindow>) -> bool {
    let output = layout.outputs().next().unwrap().clone();
    let mon = layout.monitor_for_output(&output).unwrap();
    mon.render_above_top_layer()
}

#[test]
fn drawer_opened_over_a_focused_fullscreen_window_is_open_and_hidden() {
    let mut layout = fullscreen_and_drawer();

    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);

    assert!(layout.drawer().is_open());
    assert!(!layout.drawer_has_focus());
    assert!(!is_drawer_shown(&layout));
    assert!(is_fullscreen_above_top_layer(&layout));
    // The fullscreen window takes the pointer where the Drawer would be.
    assert_eq!(under(&layout, 900., 200.), WorkspaceWindow(1, Input));
    assert_eq!(under(&layout, 1279., 1.), WorkspaceWindow(1, Input));
}

#[test]
fn hidden_drawer_shows_again_when_the_window_leaves_fullscreen() {
    let mut layout = fullscreen_and_drawer();
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    assert!(!is_drawer_shown(&layout));

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(1),
            Op::Communicate(1),
            Op::CompleteAnimations,
        ],
    );

    assert!(layout.drawer().is_open());
    assert!(is_drawer_shown(&layout));
    assert_eq!(under(&layout, 900., 200.), DrawerWindow(2, Input));
}

#[test]
fn hidden_drawer_shows_again_when_the_fullscreen_window_loses_focus() {
    let mut layout = fullscreen_and_drawer();
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    assert!(!is_drawer_shown(&layout));

    // Focus goes to a new column beside the fullscreen one.
    let mut ops = tiled_window(3);
    ops.extend([Op::FocusColumnRight, Op::CompleteAnimations]);
    check_ops_on_layout(&mut layout, ops);
    assert_eq!(layout.focus().map(|win| *win.id()), Some(3));

    assert!(layout.drawer().is_open());
    assert!(is_drawer_shown(&layout));
    assert_eq!(under(&layout, 900., 200.), DrawerWindow(2, Input));

    // And is hidden again when focus returns to the fullscreen window.
    check_ops_on_layout(&mut layout, [Op::FocusColumnLeft, Op::CompleteAnimations]);
    assert!(layout.drawer().is_open());
    assert!(!is_drawer_shown(&layout));
    assert_eq!(under(&layout, 900., 200.), WorkspaceWindow(1, Input));
}

#[test]
fn focused_drawer_is_shown_over_a_fullscreen_window() {
    let mut layout = tiled_drawer_and_floating();
    check_ops_on_layout(
        &mut layout,
        [Op::CloseWindow(3), Op::OpenDrawer, Op::CompleteAnimations],
    );
    let normal_area = layout.drawer().area();
    let normal_size = layout.drawer().windows().next().unwrap().size();
    assert_eq!(normal_area.loc.x, 853.);

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(1),
            Op::Communicate(1),
            Op::CompleteAnimations,
        ],
    );
    assert!(!is_drawer_shown(&layout));

    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::Communicate(1),
            Op::Communicate(2),
        ],
    );

    assert!(layout.drawer_has_focus());
    assert!(is_drawer_shown(&layout));
    assert_eq!(under(&layout, 900., 200.), DrawerWindow(2, Input));
    assert_eq!(under(&layout, 860., 200.), DrawerPanel);
    // The Drawer has the geometry of the normal view.
    assert_eq!(layout.drawer().area(), normal_area);
    assert_eq!(
        layout.drawer().windows().next().unwrap().size(),
        normal_size
    );

    // The workspace window stays fullscreen, above the bar's layer.
    assert!(is_fullscreen_above_top_layer(&layout));
    assert_eq!(under(&layout, 400., 200.), WorkspaceWindow(1, Input));
    assert_eq!(under(&layout, 1., 1.), WorkspaceWindow(1, Input));

    // Focus back on the fullscreen window hides the Drawer again.
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert!(layout.drawer().is_open());
    assert!(!is_drawer_shown(&layout));
    assert_eq!(under(&layout, 900., 200.), WorkspaceWindow(1, Input));
}

#[test]
fn open_bind_with_focus_on_open_shows_the_drawer_over_a_fullscreen_window() {
    let mut layout = fullscreen_and_drawer();

    check_ops_on_layout(
        &mut layout,
        [focus_on_open(), Op::OpenDrawer, Op::CompleteAnimations],
    );

    assert!(layout.drawer_has_focus());
    assert!(is_drawer_shown(&layout));
    assert!(is_fullscreen_above_top_layer(&layout));
    assert_eq!(under(&layout, 900., 200.), DrawerWindow(2, Input));
}

#[test]
fn drawer_in_the_overview_is_above_the_miniatures_and_takes_real_input() {
    let mut layout = tiled_drawer_and_floating();
    check_ops_on_layout(&mut layout, [Op::ToggleOverview, Op::CompleteAnimations]);

    // At zoom 0.5 the miniature spans (320, 180) to (960, 540), and floating window 3 in it
    // spans (870, 230) to (920, 330). Clicks on the miniature only activate.
    assert_eq!(under(&layout, 900., 250.), WorkspaceWindow(3, Activate));
    assert_eq!(under(&layout, 400., 250.), WorkspaceWindow(1, Activate));

    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);

    assert!(is_drawer_shown(&layout));
    // The Drawer is at full size on its edge, above the floating window, and its window takes
    // input.
    assert_eq!(layout.drawer().area().loc.x, 853.);
    assert_eq!(under(&layout, 900., 250.), DrawerWindow(2, Input));
    assert_eq!(under(&layout, 1200., 700.), DrawerWindow(2, Input));
    assert_eq!(under(&layout, 860., 250.), DrawerPanel);
    // Beside the Drawer the miniature still only activates.
    assert_eq!(under(&layout, 400., 250.), WorkspaceWindow(1, Activate));
}

#[test]
fn drawer_in_the_overview_is_shown_over_a_fullscreen_workspace() {
    let mut layout = fullscreen_and_drawer();
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    assert!(!is_drawer_shown(&layout));

    check_ops_on_layout(&mut layout, [Op::ToggleOverview, Op::CompleteAnimations]);

    // As the bar is: the fullscreen window is a miniature now and covers nothing.
    assert!(is_drawer_shown(&layout));
    assert_eq!(under(&layout, 1200., 700.), DrawerWindow(2, Input));
}

#[test]
fn urgent_line_of_the_closed_drawer_is_hidden_over_a_focused_fullscreen_window() {
    let mut layout = fullscreen_and_drawer();
    let output = layout.outputs().next().unwrap().clone();

    check_ops_on_layout(
        &mut layout,
        [Op::SetWindowUrgent {
            id: 2,
            urgent: true,
        }],
    );
    assert!(!layout.drawer().is_open());
    assert!(layout.drawer().is_urgent_line_shown());
    assert!(!layout.is_drawer_urgent_line_shown(&output));
    let mut lines = 0;
    layout.render_drawer_urgent_line_for_output(&output, &mut |_| lines += 1);
    assert_eq!(lines, 0);

    // The line shows when the window leaves fullscreen.
    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(1),
            Op::Communicate(1),
            Op::CompleteAnimations,
        ],
    );
    assert!(layout.is_drawer_urgent_line_shown(&output));

    // And in the overview over a fullscreen window, as the Drawer does.
    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(1),
            Op::Communicate(1),
            Op::CompleteAnimations,
        ],
    );
    assert!(!layout.is_drawer_urgent_line_shown(&output));
    check_ops_on_layout(&mut layout, [Op::ToggleOverview, Op::CompleteAnimations]);
    assert!(layout.is_drawer_urgent_line_shown(&output));
}

#[test]
fn dialog_of_a_drawer_window_is_above_its_columns_and_below_floating_workspace_windows() {
    let mut layout = tiled_drawer_and_floating();
    check_ops_on_layout(
        &mut layout,
        [
            Op::OpenDrawer,
            Op::AddWindowNextTo {
                params: TestWindowParams {
                    is_floating: true,
                    parent_id: Some(2),
                    ..TestWindowParams::new(4)
                },
                next_to_id: 2,
            },
            Op::Communicate(4),
            Op::CompleteAnimations,
        ],
    );

    // The dialog is 100x200, centered in the Drawer: it spans (1016, 260) to (1116, 460).
    // Floating workspace window 3 spans (1100, 100) to (1200, 300).
    assert_eq!(under(&layout, 1050., 400.), DrawerWindow(4, Input));
    assert_eq!(under(&layout, 1108., 280.), WorkspaceWindow(3, Input));
    assert_eq!(under(&layout, 1108., 400.), DrawerWindow(4, Input));
    assert_eq!(under(&layout, 900., 400.), DrawerWindow(2, Input));
}

#[test]
fn dialog_wider_than_the_drawer_extends_over_the_workspace_inside_the_working_area() {
    let mut layout = tiled_drawer_and_floating();
    check_ops_on_layout(
        &mut layout,
        [
            Op::OpenDrawer,
            Op::AddWindowNextTo {
                params: TestWindowParams {
                    is_floating: true,
                    parent_id: Some(2),
                    bbox: Rectangle::from_size(Size::from((600, 200))),
                    ..TestWindowParams::new(4)
                },
                next_to_id: 2,
            },
            Op::Communicate(4),
            Op::CompleteAnimations,
        ],
    );

    // The Drawer spans x 853..1280. Centered on window 2, the dialog would span x 766..1366: it
    // is moved left to end at the edge of the working area, so it spans (680, 260) to
    // (1280, 460).
    assert_eq!(
        layout.drawer().tile_render_location(&4),
        Some(Point::from((680., 260.)))
    );

    // Left of the Drawer, the dialog is above tiled workspace window 1.
    assert_eq!(under(&layout, 700., 400.), DrawerWindow(4, Input));
    assert_eq!(under(&layout, 700., 200.), WorkspaceWindow(1, Input));
    // In the Drawer, it is above the Drawer's column.
    assert_eq!(under(&layout, 900., 400.), DrawerWindow(4, Input));
    assert_eq!(under(&layout, 900., 200.), DrawerWindow(2, Input));
    // Floating workspace window 3 spans (1100, 100) to (1200, 300), and is above the dialog.
    assert_eq!(under(&layout, 1108., 280.), WorkspaceWindow(3, Input));
}

#[test]
fn dialog_wider_than_the_drawer_leaves_the_screen_with_the_drawer() {
    let mut layout = tiled_drawer_and_floating();
    check_ops_on_layout(
        &mut layout,
        [
            Op::OpenDrawer,
            Op::AddWindowNextTo {
                params: TestWindowParams {
                    is_floating: true,
                    parent_id: Some(2),
                    bbox: Rectangle::from_size(Size::from((600, 200))),
                    ..TestWindowParams::new(4)
                },
                next_to_id: 2,
            },
            Op::Communicate(4),
            Op::CompleteAnimations,
            Op::CloseDrawer,
            Op::CompleteAnimations,
        ],
    );

    assert_eq!(under(&layout, 700., 400.), WorkspaceWindow(1, Input));
}

#[test]
fn drawer_window_is_resized_with_the_pointer_from_the_edge_under_it() {
    // Two half-width columns in the Drawer, so that the first one has room to grow.
    let mut ops = vec![
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: false,
            width: 0.5,
            focus_on_open: false,
            default_column_width: Some(PresetSize::Proportion(0.5)),
        },
    ];
    ops.extend(drawer_window(1));
    ops.extend(drawer_window(2));
    ops.extend([
        Op::OpenDrawer,
        Op::FocusDrawerToggle,
        Op::FocusColumnFirst,
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);
    let output = layout.outputs().next().unwrap().clone();

    // The Drawer spans x 640..1280. Window 1 spans (656, 16) to (952, 704).
    assert_eq!(under(&layout, 660., 360.), DrawerWindow(1, Input));
    assert_eq!(under(&layout, 950., 360.), DrawerWindow(1, Input));
    let edges = |x, y| layout.resize_edges_under(&output, Point::from((x, y)));
    assert_eq!(edges(660., 360.), Some(ResizeEdge::LEFT));
    assert_eq!(edges(950., 700.), Some(ResizeEdge::BOTTOM_RIGHT));
    // The panel beside the windows has no edge to resize.
    assert_eq!(edges(960., 360.), None);

    let width = |layout: &Layout<TestWindow>| {
        let (_, win) = layout.windows().find(|(_, win)| *win.id() == 1).unwrap();
        win.requested_size().unwrap().w
    };
    let before = width(&layout);

    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveResizeBegin {
                window: 1,
                edges: ResizeEdge::RIGHT,
            },
            Op::InteractiveResizeUpdate {
                window: 1,
                dx: 100.,
                dy: 0.,
            },
            Op::InteractiveResizeEnd { window: 1 },
        ],
    );

    assert_eq!(width(&layout), before + 100);
}
