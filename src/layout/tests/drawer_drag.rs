use super::*;

fn add_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn columns_of(space: &Workspace<TestWindow>) -> Vec<Vec<usize>> {
    space
        .scrolling()
        .columns()
        .map(|col| col.tiles().map(|(tile, _)| *tile.window().id()).collect())
        .collect()
}

fn drawer_columns(layout: &Layout<TestWindow>) -> Vec<Vec<usize>> {
    columns_of(layout.drawer().space())
}

/// Columns of the first workspace of the layout.
fn workspace_columns(layout: &Layout<TestWindow>) -> Vec<Vec<usize>> {
    let (_, _, ws) = layout.workspaces().next().unwrap();
    columns_of(ws)
}

fn focused_id(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| *win.id())
}

/// Starts dragging the window at `from` and moves the pointer to `to`, both in output
/// coordinates. The window is left in the air.
fn drag(window: usize, from: (f64, f64), to: (f64, f64)) -> [Op; 2] {
    [
        Op::InteractiveMoveBegin {
            window,
            output_idx: 1,
            px: from.0,
            py: from.1,
        },
        Op::InteractiveMoveUpdate {
            window,
            // Far enough to pull a tiled window out of the layout, wherever the pointer ends.
            dx: 1000.,
            dy: 0.,
            output_idx: 1,
            px: to.0,
            py: to.1,
        },
    ]
}

fn drag_and_drop(window: usize, from: (f64, f64), to: (f64, f64)) -> [Op; 3] {
    let [begin, update] = drag(window, from, to);
    [begin, update, Op::InteractiveMoveEnd { window }]
}

// One 1280 x 720 output. The Drawer covers its right half, from x = 640, and is open. Windows 1
// and 2 are the Drawer's two columns, each 296 wide: window 1 from x = 656, window 2 from
// x = 968. Window 1 is the Drawer's active window. Window 3 is the only column of the workspace,
// and has focus.
fn two_in_open_drawer_one_on_workspace() -> Layout<TestWindow> {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: false,
            width: 0.5,
            focus_on_open: false,
            default_column_width: Some(PresetSize::Proportion(0.5)),
        },
        add_window(1),
        add_window(2),
        add_window(3),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::MoveWindowToDrawer { id: Some(2) },
        Op::OpenDrawer,
        Op::Communicate(1),
        Op::Communicate(2),
        Op::Communicate(3),
        // Bring the Drawer's first column into view. Both columns fit in the Drawer.
        Op::FocusDrawerToggle,
        Op::FocusColumnLeft,
        Op::FocusDrawerToggle,
        Op::CompleteAnimations,
    ]);

    assert_eq!(drawer_columns(&layout), [[1], [2]]);
    assert_eq!(workspace_columns(&layout), [[3]]);
    assert_eq!(focused_id(&layout), Some(3));

    let output = layout.outputs().next().unwrap().clone();
    let hit = |x, y| {
        layout
            .window_under(&output, Point::from((x, y)))
            .map(|(win, _)| *win.id())
    };
    assert_eq!(hit(657., 360.), Some(1));
    assert_eq!(hit(951., 360.), Some(1));
    assert_eq!(hit(969., 360.), Some(2));
    assert_eq!(hit(1263., 360.), Some(2));
    assert_eq!(hit(100., 360.), Some(3));

    layout
}

#[test]
fn workspace_window_dropped_on_the_open_drawer_becomes_a_column_at_the_pointer() {
    // Left of the first column, in the gap between the two columns, right of the last column.
    for (x, columns) in [
        (645., [[3], [1], [2]]),
        (960., [[1], [3], [2]]),
        (1275., [[1], [2], [3]]),
    ] {
        let mut layout = two_in_open_drawer_one_on_workspace();
        check_ops_on_layout(&mut layout, drag_and_drop(3, (100., 360.), (x, 360.)));

        assert_eq!(drawer_columns(&layout), columns, "dropped at x = {x}");
        assert_eq!(workspace_columns(&layout), [] as [Vec<usize>; 0]);
    }
}

#[test]
fn workspace_window_dropped_on_a_drawer_column_joins_that_column() {
    let mut layout = two_in_open_drawer_one_on_workspace();

    // The bottom edge of window 2.
    check_ops_on_layout(&mut layout, drag_and_drop(3, (100., 360.), (1116., 700.)));

    assert_eq!(drawer_columns(&layout), [vec![1], vec![2, 3]]);
}

#[test]
fn window_dropped_on_the_drawer_has_focus_in_the_drawer() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, [add_window(4)]);
    assert_eq!(focused_id(&layout), Some(4));

    check_ops_on_layout(&mut layout, drag_and_drop(3, (100., 360.), (960., 360.)));

    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));
}

#[test]
fn drawer_window_can_be_dragged() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    let output = layout.outputs().next().unwrap().clone();

    assert!(layout.interactive_move_begin(1, &output, Point::from((800., 360.))));
    layout.verify_invariants();

    // Releasing before the drag leaves the window in its place.
    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 1 }]);
    assert_eq!(drawer_columns(&layout), [[1], [2]]);
}

#[test]
fn drawer_window_dropped_on_the_workspace_becomes_a_column_at_the_pointer() {
    // Left of window 3, right of it.
    for (x, columns) in [(2., [[1], [3]]), (630., [[3], [1]])] {
        let mut layout = two_in_open_drawer_one_on_workspace();
        check_ops_on_layout(&mut layout, drag_and_drop(1, (800., 360.), (x, 360.)));

        assert_eq!(workspace_columns(&layout), columns, "dropped at x = {x}");
        assert_eq!(drawer_columns(&layout), [[2]]);
    }
}

#[test]
fn drawer_window_dropped_on_a_workspace_column_joins_that_column() {
    let mut layout = two_in_open_drawer_one_on_workspace();

    // The bottom edge of window 3.
    check_ops_on_layout(&mut layout, drag_and_drop(1, (800., 360.), (100., 700.)));

    assert_eq!(workspace_columns(&layout), [[3, 1]]);
    assert_eq!(drawer_columns(&layout), [[2]]);
}

#[test]
fn drawer_window_dropped_on_the_workspace_has_focus_on_the_workspace() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, drag_and_drop(1, (800., 360.), (2., 360.)));

    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
    assert!(layout.drawer().is_open());
}

#[test]
fn drawer_window_dropped_on_the_drawer_moves_to_the_pointer() {
    let mut layout = two_in_open_drawer_one_on_workspace();

    check_ops_on_layout(&mut layout, drag_and_drop(1, (800., 360.), (1275., 360.)));

    assert_eq!(drawer_columns(&layout), [[2], [1]]);
    assert_eq!(workspace_columns(&layout), [[3]]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn window_dropped_where_the_closed_drawer_would_be_lands_on_the_workspace() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);

    check_ops_on_layout(&mut layout, drag_and_drop(3, (100., 360.), (1275., 360.)));

    assert_eq!(drawer_columns(&layout), [[1], [2]]);
    assert_eq!(workspace_columns(&layout), [[3]]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));
}

#[test]
fn dragged_floating_window_stays_floating_on_its_workspace() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddWindow {
                params: TestWindowParams {
                    is_floating: true,
                    ..TestWindowParams::new(4)
                },
            },
            Op::Communicate(4),
        ],
    );
    assert!(layout.window_holder(&4).unwrap().is_floating(&4));

    check_ops_on_layout(&mut layout, drag_and_drop(4, (640., 360.), (960., 360.)));

    assert_eq!(drawer_columns(&layout), [[1], [2]]);
    let holder = layout.window_holder(&4).unwrap();
    assert!(matches!(holder, HolderRef::Workspace { .. }));
    assert!(holder.is_floating(&4));
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(4));
}

fn width_of(layout: &Layout<TestWindow>, id: usize) -> i32 {
    let (_, win) = layout.windows().find(|(_, win)| *win.id() == id).unwrap();
    win.size().w
}

#[test]
fn window_dropped_on_the_drawer_gets_the_drawer_default_column_width() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::SetColumnWidth(SizeChange::SetFixed(500)),
            Op::Communicate(3),
        ],
    );
    assert_eq!(width_of(&layout, 3), 500);

    check_ops_on_layout(&mut layout, drag_and_drop(3, (100., 360.), (960., 360.)));
    check_ops_on_layout(&mut layout, [Op::Communicate(3)]);

    // Half of the Drawer, as the Drawer's other columns.
    assert_eq!(width_of(&layout, 3), 296);
}

#[test]
fn drawer_window_dropped_on_the_workspace_gets_the_workspace_default_column_width() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::SetColumnWidth(SizeChange::SetFixed(200)),
            Op::FocusDrawerToggle,
            Op::Communicate(1),
        ],
    );
    assert_eq!(width_of(&layout, 1), 200);
    // Half of the output.
    assert_eq!(width_of(&layout, 3), 616);

    check_ops_on_layout(&mut layout, drag_and_drop(1, (800., 360.), (2., 360.)));
    check_ops_on_layout(&mut layout, [Op::Communicate(1)]);

    assert_eq!(width_of(&layout, 1), 616);
}

#[test]
fn drawer_window_dropped_on_the_drawer_keeps_its_width() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::SetColumnWidth(SizeChange::SetFixed(200)),
            Op::FocusDrawerToggle,
            Op::Communicate(1),
        ],
    );

    check_ops_on_layout(&mut layout, drag_and_drop(1, (800., 360.), (1275., 360.)));
    check_ops_on_layout(&mut layout, [Op::Communicate(1)]);

    assert_eq!(drawer_columns(&layout), [[2], [1]]);
    assert_eq!(width_of(&layout, 1), 200);
}

// In the overview the workspace is drawn at half size, from (320, 180) to (960, 540), and the
// Drawer stays where it is, over the right half of the output.
fn overview() -> [Op; 2] {
    [Op::ToggleOverview, Op::CompleteAnimations]
}

#[test]
fn workspace_window_dropped_on_the_drawer_in_the_overview_enters_the_drawer() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, overview());

    // This point is over the Drawer, and over the zoomed-out workspace below it.
    check_ops_on_layout(&mut layout, drag_and_drop(3, (330., 360.), (960., 360.)));

    assert_eq!(drawer_columns(&layout), [[1], [3], [2]]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));
    assert!(layout.is_overview_open());
}

#[test]
fn drawer_window_dropped_on_the_workspace_in_the_overview_leaves_the_drawer() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, overview());

    check_ops_on_layout(&mut layout, drag_and_drop(1, (800., 360.), (322., 360.)));

    assert_eq!(drawer_columns(&layout), [[2]]);
    assert_eq!(workspace_columns(&layout), [[1], [3]]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
    assert!(layout.is_overview_open());
}

fn drawer_hint(layout: &mut Layout<TestWindow>) -> Option<InsertPosition> {
    layout.update_render_elements(None);
    layout
        .drawer()
        .insert_hint
        .as_ref()
        .map(|hint| hint.position)
}

fn workspace_hint(layout: &mut Layout<TestWindow>) -> Option<InsertPosition> {
    layout.update_render_elements(None);
    let mon = layout.monitors().next().unwrap();
    mon.insert_hint.as_ref().map(|hint| hint.position)
}

#[test]
fn window_dragged_over_the_open_drawer_shows_the_insert_hint_between_drawer_columns() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, drag(3, (100., 360.), (960., 360.)));

    assert_eq!(drawer_hint(&mut layout), Some(InsertPosition::NewColumn(1)));
    assert_eq!(workspace_hint(&mut layout), None);

    // The hint is 300 wide and centered on the gap between the two columns, which is from
    // x = 952 to x = 968. It leaves one 16 px gap above and below.
    assert_eq!(
        layout.drawer().insert_hint_area(),
        Some(Rectangle::new(
            Point::from((810., 16.)),
            Size::from((300., 688.))
        ))
    );
}

#[test]
fn window_dragged_beside_the_open_drawer_shows_the_insert_hint_on_the_workspace() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, drag(1, (800., 360.), (2., 360.)));

    assert_eq!(drawer_hint(&mut layout), None);
    assert_eq!(
        workspace_hint(&mut layout),
        Some(InsertPosition::NewColumn(0))
    );
    assert_eq!(layout.drawer().insert_hint_area(), None);
}

#[test]
fn insert_hint_leaves_the_drawer_when_the_drag_ends() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, drag(3, (100., 360.), (960., 360.)));
    assert!(drawer_hint(&mut layout).is_some());

    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 3 }]);
    assert_eq!(drawer_hint(&mut layout), None);
    assert_eq!(layout.drawer().insert_hint_area(), None);
}

#[test]
fn dragged_floating_window_shows_no_insert_hint_in_the_drawer() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [Op::AddWindow {
            params: TestWindowParams {
                is_floating: true,
                ..TestWindowParams::new(4)
            },
        }],
    );
    check_ops_on_layout(&mut layout, drag(4, (640., 360.), (960., 360.)));

    assert_eq!(drawer_hint(&mut layout), None);
    assert_eq!(workspace_hint(&mut layout), Some(InsertPosition::Floating));
}

/// Where the window is among the columns of the space, as the insert position that puts it
/// there.
fn position_in(space: &Workspace<TestWindow>, id: usize) -> Option<InsertPosition> {
    let columns = columns_of(space);
    let (col_idx, column) = columns
        .iter()
        .enumerate()
        .find(|(_, column)| column.contains(&id))?;
    let position = if column.len() == 1 {
        InsertPosition::NewColumn(col_idx)
    } else {
        let tile_idx = column.iter().position(|win| *win == id).unwrap();
        InsertPosition::InColumn(col_idx, tile_idx)
    };
    Some(position)
}

// The hint and the drop are decided at different times. This checks, for pointer positions all
// over the output, that the window lands where the hint was shown.
fn check_that_drop_lands_at_the_hint(window: usize, from: (f64, f64), overview_open: bool) {
    let mut in_drawer = 0;
    let mut on_workspace = 0;

    for x in (0..1280).step_by(40) {
        for y in (0..720).step_by(40) {
            let to = (f64::from(x) + 0.5, f64::from(y) + 0.5);

            let mut layout = two_in_open_drawer_one_on_workspace();
            if overview_open {
                check_ops_on_layout(&mut layout, overview());
            }
            check_ops_on_layout(&mut layout, drag(window, from, to));

            let drawer_hint = drawer_hint(&mut layout);
            let workspace_hint = layout.monitors().next().unwrap().insert_hint.as_ref();
            let workspace_hint = workspace_hint.map(|hint| (hint.workspace, hint.position));
            assert!(
                drawer_hint.is_some() != workspace_hint.is_some(),
                "exactly one hint must show at {to:?}: {drawer_hint:?}, {workspace_hint:?}"
            );

            check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window }]);

            if let Some(position) = drawer_hint {
                in_drawer += 1;
                assert_eq!(
                    position_in(layout.drawer().space(), window),
                    Some(position),
                    "dropped at {to:?}"
                );
            } else {
                on_workspace += 1;
                assert!(!layout.drawer().has_window(&window), "dropped at {to:?}");

                // A drop between workspaces makes a new workspace for the window.
                let (workspace, position) = workspace_hint.unwrap();
                if let InsertWorkspace::Existing(id) = workspace {
                    let (_, _, ws) = layout
                        .workspaces()
                        .find(|(_, _, ws)| ws.id() == id)
                        .unwrap();
                    assert_eq!(position_in(ws, window), Some(position), "dropped at {to:?}");
                }
            }
        }
    }

    // The positions cover both targets.
    assert!(in_drawer > 100, "{in_drawer}");
    assert!(on_workspace > 100, "{on_workspace}");
}

#[test]
fn dropped_workspace_window_lands_where_the_insert_hint_was() {
    check_that_drop_lands_at_the_hint(3, (100., 360.), false);
}

#[test]
fn dropped_drawer_window_lands_where_the_insert_hint_was() {
    check_that_drop_lands_at_the_hint(1, (800., 360.), false);
}

#[test]
fn dropped_workspace_window_lands_where_the_insert_hint_was_in_the_overview() {
    check_that_drop_lands_at_the_hint(3, (330., 360.), true);
}

#[test]
fn dropped_drawer_window_lands_where_the_insert_hint_was_in_the_overview() {
    check_that_drop_lands_at_the_hint(1, (800., 360.), true);
}

#[test]
fn window_held_at_the_edge_of_the_drawer_scrolls_the_drawer_columns() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    // A third column, which does not fit in the Drawer beside the first two.
    check_ops_on_layout(
        &mut layout,
        [
            add_window(4),
            Op::MoveWindowToDrawer { id: Some(4) },
            Op::Communicate(4),
            Op::FocusDrawerToggle,
            Op::FocusColumnFirst,
            Op::FocusDrawerToggle,
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(drawer_columns(&layout), [[1], [4], [2]]);

    let drawer_view_pos =
        |layout: &Layout<TestWindow>| layout.drawer().space().scrolling().view_pos();
    let workspace_view_pos = |layout: &Layout<TestWindow>| {
        let (_, _, ws) = layout.workspaces().next().unwrap();
        ws.scrolling().view_pos()
    };
    let drawer_before = drawer_view_pos(&layout);
    let workspace_before = workspace_view_pos(&layout);

    // Hold window 3 at the right edge of the Drawer.
    check_ops_on_layout(&mut layout, drag(3, (100., 360.), (1275., 360.)));
    check_ops_on_layout(
        &mut layout,
        [
            Op::AdvanceAnimations { msec_delta: 100 },
            Op::AdvanceAnimations { msec_delta: 500 },
            Op::AdvanceAnimations { msec_delta: 500 },
        ],
    );

    assert!(
        drawer_view_pos(&layout) > drawer_before,
        "{} > {drawer_before}",
        drawer_view_pos(&layout)
    );
    assert_eq!(workspace_view_pos(&layout), workspace_before);
}

#[test]
fn dialog_of_a_drawer_window_cannot_be_dragged_out_of_the_drawer() {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddWindowNextTo {
                params: TestWindowParams {
                    parent_id: Some(1),
                    is_floating: true,
                    ..TestWindowParams::new(4)
                },
                next_to_id: 1,
            },
            Op::Communicate(4),
        ],
    );
    assert!(layout.drawer().has_window(&4));
    assert!(layout.window_holder(&4).unwrap().is_floating(&4));

    // The dialog is centered on window 1, which is centered on (804, 360).
    check_ops_on_layout(&mut layout, drag_and_drop(4, (804., 360.), (100., 360.)));

    assert!(layout.drawer().has_window(&4));
    assert!(layout.window_holder(&4).unwrap().is_floating(&4));
    assert_eq!(workspace_columns(&layout), [[3]]);
}

// As `two_in_open_drawer_one_on_workspace()`, with the Drawer closed.
fn two_in_closed_drawer_one_on_workspace() -> Layout<TestWindow> {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert!(!layout.drawer().is_open());
    layout
}

/// Keeps the dragged window where it is for the given time.
fn hold(msec: i32) -> [Op; 2] {
    [
        Op::AdvanceAnimations { msec_delta: 0 },
        Op::AdvanceAnimations { msec_delta: msec },
    ]
}

// The Drawer is at the right edge of the output, which is at x = 1280. The pointer is held 5
// px from that edge.
const AT_DRAWER_EDGE: (f64, f64) = (1275., 360.);

#[test]
fn window_held_at_the_edge_of_the_closed_drawer_opens_the_drawer() {
    let mut layout = two_in_closed_drawer_one_on_workspace();

    check_ops_on_layout(&mut layout, drag(3, (100., 360.), AT_DRAWER_EDGE));
    assert!(!layout.drawer().is_open());

    check_ops_on_layout(&mut layout, hold(100));

    assert!(layout.drawer().is_open());
    assert!(layout.interactive_move_is_moving());
    assert!(!layout.drawer_has_focus());
}

// Window 3 is in the air at the edge of the Drawer, which was closed and which the hold opened.
fn drawer_opened_by_drag() -> Layout<TestWindow> {
    let mut layout = two_in_closed_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, drag(3, (100., 360.), AT_DRAWER_EDGE));
    check_ops_on_layout(&mut layout, hold(100));
    assert!(layout.drawer().is_open());
    layout
}

fn move_to(window: usize, to: (f64, f64)) -> Op {
    Op::InteractiveMoveUpdate {
        window,
        dx: 0.,
        dy: 0.,
        output_idx: 1,
        px: to.0,
        py: to.1,
    }
}

#[test]
fn drawer_opened_by_drag_closes_when_the_window_is_dropped_elsewhere() {
    let mut layout = drawer_opened_by_drag();

    check_ops_on_layout(
        &mut layout,
        [
            Op::CompleteAnimations,
            move_to(3, (100., 360.)),
            Op::InteractiveMoveEnd { window: 3 },
        ],
    );

    assert!(!layout.drawer().is_open());
    assert_eq!(drawer_columns(&layout), [[1], [2]]);
    assert_eq!(workspace_columns(&layout), [[3]]);
    assert_eq!(focused_id(&layout), Some(3));
}

#[test]
fn drawer_opened_by_drag_closes_when_the_dragged_window_closes() {
    let mut layout = drawer_opened_by_drag();

    check_ops_on_layout(&mut layout, [Op::CloseWindow(3)]);

    assert!(!layout.interactive_move_is_moving());
    assert!(!layout.drawer().is_open());
}

#[test]
fn drawer_opened_by_drag_stays_open_when_the_window_is_dropped_in_it() {
    let mut layout = drawer_opened_by_drag();

    check_ops_on_layout(
        &mut layout,
        [Op::CompleteAnimations, Op::InteractiveMoveEnd { window: 3 }],
    );

    assert!(layout.drawer().is_open());
    assert_eq!(drawer_columns(&layout), [[1], [2], [3]]);
    assert_eq!(workspace_columns(&layout), [] as [Vec<usize>; 0]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));
}

#[test]
fn drawer_open_before_the_drag_stays_open_when_the_window_is_dropped_elsewhere() {
    let mut layout = two_in_open_drawer_one_on_workspace();

    check_ops_on_layout(&mut layout, drag(3, (100., 360.), AT_DRAWER_EDGE));
    check_ops_on_layout(&mut layout, hold(100));
    check_ops_on_layout(
        &mut layout,
        [
            move_to(3, (100., 360.)),
            Op::InteractiveMoveEnd { window: 3 },
        ],
    );

    assert!(layout.drawer().is_open());
    assert_eq!(workspace_columns(&layout), [[3]]);
}

#[test]
fn drawer_open_before_the_drag_stays_open_when_the_dragged_window_closes() {
    let mut layout = two_in_open_drawer_one_on_workspace();

    check_ops_on_layout(&mut layout, drag(3, (100., 360.), AT_DRAWER_EDGE));
    check_ops_on_layout(&mut layout, hold(100));
    check_ops_on_layout(&mut layout, [Op::CloseWindow(3)]);

    assert!(layout.drawer().is_open());
}

#[test]
fn drawer_open_before_the_drag_stays_open_when_the_window_is_dropped_in_it() {
    let mut layout = two_in_open_drawer_one_on_workspace();

    check_ops_on_layout(&mut layout, drag(3, (100., 360.), AT_DRAWER_EDGE));
    check_ops_on_layout(&mut layout, hold(100));
    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 3 }]);

    assert!(layout.drawer().is_open());
    assert_eq!(drawer_columns(&layout), [[1], [2], [3]]);
}

#[test]
fn window_that_passes_the_edge_of_the_closed_drawer_does_not_open_the_drawer() {
    let mut layout = two_in_closed_drawer_one_on_workspace();

    // Twice at the edge for 60 ms, which is 120 ms in all, with a time away from it between.
    check_ops_on_layout(&mut layout, drag(3, (100., 360.), AT_DRAWER_EDGE));
    check_ops_on_layout(&mut layout, hold(60));
    check_ops_on_layout(&mut layout, [move_to(3, (1000., 360.))]);
    check_ops_on_layout(&mut layout, hold(500));
    check_ops_on_layout(&mut layout, [move_to(3, AT_DRAWER_EDGE)]);
    check_ops_on_layout(&mut layout, hold(60));

    assert!(!layout.drawer().is_open());

    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 3 }]);

    assert!(!layout.drawer().is_open());
    assert_eq!(workspace_columns(&layout), [[3]]);
}

#[test]
fn window_held_away_from_the_edge_of_the_closed_drawer_does_not_open_the_drawer() {
    let mut layout = two_in_closed_drawer_one_on_workspace();

    // Where the open Drawer would be, and 40 px from the edge.
    check_ops_on_layout(&mut layout, drag(3, (100., 360.), (1240., 360.)));
    check_ops_on_layout(&mut layout, hold(1000));

    assert!(!layout.drawer().is_open());
}

#[test]
fn window_held_at_the_edge_of_the_closed_drawer_does_not_scroll_the_workspace() {
    let mut layout = two_in_closed_drawer_one_on_workspace();
    // More columns than fit on the output.
    check_ops_on_layout(
        &mut layout,
        [
            add_window(4),
            add_window(5),
            add_window(6),
            Op::FocusColumnFirst,
            Op::CompleteAnimations,
        ],
    );
    let view_pos = |layout: &Layout<TestWindow>| {
        let (_, _, ws) = layout.workspaces().next().unwrap();
        ws.scrolling().view_pos()
    };

    check_ops_on_layout(&mut layout, drag(3, (100., 360.), AT_DRAWER_EDGE));
    let before = view_pos(&layout);
    check_ops_on_layout(
        &mut layout,
        [
            Op::AdvanceAnimations { msec_delta: 0 },
            Op::AdvanceAnimations { msec_delta: 99 },
            Op::AdvanceAnimations { msec_delta: 1 },
        ],
    );

    assert!(layout.drawer().is_open());
    assert_eq!(view_pos(&layout), before);
}

#[test]
fn dragged_floating_window_does_not_open_the_closed_drawer() {
    let mut layout = two_in_closed_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddWindow {
                params: TestWindowParams {
                    is_floating: true,
                    ..TestWindowParams::new(4)
                },
            },
            Op::Communicate(4),
        ],
    );

    check_ops_on_layout(&mut layout, drag(4, (640., 360.), AT_DRAWER_EDGE));
    assert!(layout.interactive_move_is_moving());
    check_ops_on_layout(&mut layout, hold(1000));

    assert!(!layout.drawer().is_open());
}

#[test]
fn window_held_at_the_edge_of_the_closed_drawer_opens_the_drawer_in_the_overview() {
    let mut layout = two_in_closed_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, overview());

    check_ops_on_layout(&mut layout, drag(3, (330., 360.), AT_DRAWER_EDGE));
    check_ops_on_layout(&mut layout, hold(100));
    assert!(layout.drawer().is_open());

    check_ops_on_layout(
        &mut layout,
        [Op::CompleteAnimations, Op::InteractiveMoveEnd { window: 3 }],
    );

    assert!(layout.drawer().is_open());
    assert_eq!(drawer_columns(&layout), [[1], [2], [3]]);
    assert!(layout.is_overview_open());
}

#[test]
fn drawer_opened_by_drag_closes_when_the_window_is_dropped_elsewhere_in_the_overview() {
    let mut layout = two_in_closed_drawer_one_on_workspace();
    check_ops_on_layout(&mut layout, overview());

    check_ops_on_layout(&mut layout, drag(3, (330., 360.), AT_DRAWER_EDGE));
    check_ops_on_layout(&mut layout, hold(100));
    assert!(layout.drawer().is_open());

    check_ops_on_layout(
        &mut layout,
        [
            Op::CompleteAnimations,
            move_to(3, (330., 360.)),
            Op::InteractiveMoveEnd { window: 3 },
        ],
    );

    assert!(!layout.drawer().is_open());
    assert_eq!(workspace_columns(&layout), [[3]]);
    assert!(layout.is_overview_open());
}

#[test]
fn drawer_closed_by_bind_during_the_drag_that_opened_it_stays_as_the_bind_left_it() {
    let mut layout = drawer_opened_by_drag();

    // Closed and opened again by the user, away from the edge: the drag no longer owns it.
    check_ops_on_layout(
        &mut layout,
        [
            move_to(3, (100., 360.)),
            Op::CloseDrawer,
            Op::OpenDrawer,
            Op::InteractiveMoveEnd { window: 3 },
        ],
    );

    assert!(layout.drawer().is_open());
}

// One 1280 x 720 output. Workspace window 3 is fullscreen and has focus, and window 4 is the
// column after it. The Drawer covers the right half of the output and holds windows 1 and 2. It
// is open, and the fullscreen window hides it.
fn open_drawer_hidden_by_a_fullscreen_window() -> Layout<TestWindow> {
    let mut layout = two_in_open_drawer_one_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            add_window(4),
            Op::Communicate(4),
            Op::FocusColumnLeft,
            Op::FullscreenWindow(3),
            Op::Communicate(3),
            Op::CompleteAnimations,
        ],
    );

    assert_eq!(focused_id(&layout), Some(3));
    assert!(layout.drawer().is_open());
    let output = layout.outputs().next().unwrap().clone();
    assert!(!layout.is_drawer_shown(&output));

    layout
}

#[test]
fn tiled_drag_shows_the_drawer_that_a_fullscreen_window_hid() {
    let mut layout = open_drawer_hidden_by_a_fullscreen_window();
    let output = layout.outputs().next().unwrap().clone();

    // The drag locks the view of the workspace, and a fullscreen window covers the top layer
    // only while its view is stationary. So the Drawer is back for as long as the window is in
    // the air, and the drop lands in a Drawer that the user sees.
    let [begin, update] = drag(4, (100., 360.), (960., 360.));
    check_ops_on_layout(
        &mut layout,
        [begin, update, Op::Refresh { is_active: true }],
    );
    assert!(layout.is_drawer_shown(&output));
    assert_eq!(drawer_hint(&mut layout), Some(InsertPosition::NewColumn(1)));

    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 4 }]);
    assert_eq!(drawer_columns(&layout), [[1], [4], [2]]);
}

#[test]
fn hold_at_drawer_edge_op_opens_the_closed_drawer() {
    for left in [false, true] {
        let mut layout = check_ops([
            Op::AddOutput(1),
            Op::UpdateDrawerConfig {
                left,
                width: 0.5,
                focus_on_open: false,
                default_column_width: None,
            },
            add_window(1),
            Op::InteractiveMoveHoldAtDrawerEdge { msec: 1000 },
        ]);
        assert!(layout.drawer().is_open(), "left: {left}");

        // The window is still in the air beyond the Drawer, so the drop returns it to the
        // workspace, and the Drawer that the drag opened closes.
        check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 1 }]);
        assert_eq!(workspace_columns(&layout), [[1]]);
        assert!(!layout.drawer().is_open(), "left: {left}");
    }
}
