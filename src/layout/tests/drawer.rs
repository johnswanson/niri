use niri_config::DrawerEdge;

use super::*;

fn add_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn drawer_window_ids(layout: &Layout<TestWindow>) -> Vec<usize> {
    layout.drawer().windows().map(|win| *win.id()).collect()
}

fn workspace_window_ids(layout: &Layout<TestWindow>) -> Vec<usize> {
    layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.windows())
        .map(|win| *win.id())
        .collect()
}

fn output_window_ids(layout: &Layout<TestWindow>, output_id: usize) -> Vec<usize> {
    let name = format!("output{output_id}");
    let output = layout.outputs().find(|o| o.name() == name).unwrap().clone();
    layout
        .windows_for_output(&output)
        .map(|win| *win.id())
        .collect()
}

fn output(layout: &Layout<TestWindow>, output_id: usize) -> Output {
    let name = format!("output{output_id}");
    layout.outputs().find(|o| o.name() == name).unwrap().clone()
}

#[test]
fn move_focused_window_to_drawer_keeps_focus_on_workspace() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: None },
    ]);

    assert_eq!(drawer_window_ids(&layout), [2]);
    assert_eq!(workspace_window_ids(&layout), [1]);
    assert_eq!(layout.focus().map(|win| *win.id()), Some(1));
}

#[test]
fn move_window_to_drawer_by_id() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
    ]);

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(workspace_window_ids(&layout), [2]);
    assert_eq!(layout.focus().map(|win| *win.id()), Some(2));
}

#[test]
fn drawer_window_stays_in_the_layout() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
    ]);

    assert!(layout.has_window(&1));
    assert_eq!(layout.focus().map(|win| *win.id()), None);
}

#[test]
fn move_window_out_of_drawer_adds_new_column_on_current_workspace() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FocusWorkspaceDown,
        add_window(4),
        Op::MoveWindowOutOfDrawer { id: None },
    ]);

    assert_eq!(drawer_window_ids(&layout), [] as [usize; 0]);

    // Window 1 left the first workspace and came back on the second, which is the current one.
    let ws = layout.active_workspace().unwrap();
    let columns: Vec<Vec<usize>> = ws
        .scrolling()
        .columns()
        .map(|col| col.tiles().map(|(tile, _)| *tile.window().id()).collect())
        .collect();
    assert_eq!(columns, [vec![4], vec![1]]);
}

#[test]
fn move_window_out_of_drawer_by_id() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::MoveWindowToDrawer { id: Some(2) },
        Op::MoveWindowOutOfDrawer { id: Some(1) },
    ]);

    assert_eq!(drawer_window_ids(&layout), [2]);
    assert_eq!(workspace_window_ids(&layout), [3, 1]);
}

#[test]
fn move_out_of_empty_drawer_does_nothing() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowOutOfDrawer { id: None },
        Op::MoveWindowOutOfDrawer { id: Some(1) },
    ]);

    assert_eq!(workspace_window_ids(&layout), [1]);
}

#[test]
fn drawer_works_without_outputs() {
    let layout = check_ops([
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::ToggleDrawer,
        Op::MoveWindowToDrawer { id: Some(2) },
        Op::MoveWindowOutOfDrawer { id: Some(1) },
    ]);

    assert_eq!(drawer_window_ids(&layout), [2]);
    assert_eq!(workspace_window_ids(&layout), [1]);
    assert!(layout.drawer().is_open());
}

#[test]
fn drawer_survives_removing_and_adding_outputs() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::OpenDrawer,
        Op::RemoveOutput(1),
        Op::AddOutput(2),
    ]);

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert!(layout.drawer().is_open());
    assert_eq!(output_window_ids(&layout, 2), [2, 1]);
}

#[test]
fn toggle_open_and_close() {
    let mut layout = check_ops([Op::AddOutput(1)]);
    assert!(!layout.drawer().is_open());

    check_ops_on_layout(&mut layout, [Op::ToggleDrawer]);
    assert!(layout.drawer().is_open());

    check_ops_on_layout(&mut layout, [Op::OpenDrawer]);
    assert!(layout.drawer().is_open());

    check_ops_on_layout(&mut layout, [Op::CloseDrawer]);
    assert!(!layout.drawer().is_open());

    check_ops_on_layout(&mut layout, [Op::CloseDrawer]);
    assert!(!layout.drawer().is_open());

    check_ops_on_layout(&mut layout, [Op::ToggleDrawer, Op::ToggleDrawer]);
    assert!(!layout.drawer().is_open());
}

#[test]
fn drawer_slides_in_from_the_right_edge() {
    let mut layout = check_ops([Op::AddOutput(1)]);
    let output = output(&layout, 1);

    // Closed: nothing is under any point of the output.
    assert_eq!(layout.drawer().render_area(), None);
    assert!(layout
        .drawer_under(&output, Point::from((1270., 360.)))
        .is_none());

    check_ops_on_layout(&mut layout, [Op::ToggleDrawer]);

    // The slide starts fully outside the output.
    let start = layout.drawer().render_area().unwrap();
    assert_eq!(start.loc.x, 1280.);

    check_ops_on_layout(&mut layout, [Op::AdvanceAnimations { msec_delta: 50 }]);
    let middle = layout.drawer().render_area().unwrap();
    assert!(
        middle.loc.x < 1280. && middle.loc.x > 853.,
        "{}",
        middle.loc.x
    );
    assert!(layout.are_animations_ongoing(Some(&output)));

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);

    // One third of the 1280 px wide output, rounded to physical pixels.
    assert_eq!(
        layout.drawer().render_area(),
        Some(Rectangle::new(
            Point::from((853., 0.)),
            Size::from((427., 720.))
        ))
    );
    assert!(!layout.are_animations_ongoing(Some(&output)));

    // Closing slides back out, and the Drawer is gone when the slide ends.
    check_ops_on_layout(&mut layout, [Op::ToggleDrawer]);
    assert!(layout.drawer().render_area().is_some());
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(layout.drawer().render_area(), None);
}

#[test]
fn edge_and_width_come_from_config() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: true,
            width: 0.25,
            focus_on_open: false,
        },
        Op::OpenDrawer,
        Op::CompleteAnimations,
    ]);

    assert_eq!(layout.options.drawer.edge, DrawerEdge::Left);
    assert_eq!(
        layout.drawer().render_area(),
        Some(Rectangle::new(
            Point::from((0., 0.)),
            Size::from((320., 720.))
        ))
    );
}

#[test]
fn config_change_resizes_drawer_windows() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
        Op::Communicate(1),
    ]);
    // 427 wide, less a 16 px gap on each side.
    assert_eq!(layout.drawer().windows().next().unwrap().size().w, 395);

    check_ops_on_layout(
        &mut layout,
        [
            Op::UpdateDrawerConfig {
                left: false,
                width: 0.5,
                focus_on_open: false,
            },
            Op::Communicate(1),
        ],
    );
    assert_eq!(layout.drawer().windows().next().unwrap().size().w, 608);
}

#[test]
fn each_drawer_window_is_a_full_width_column() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::SetColumnWidth(SizeChange::SetFixed(200)),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::MoveWindowToDrawer { id: Some(2) },
        Op::Communicate(1),
        Op::Communicate(2),
    ]);

    let widths: Vec<i32> = layout.drawer().windows().map(|win| win.size().w).collect();
    assert_eq!(widths, [395, 395]);
}

#[test]
fn drawer_follows_output_scale_and_size() {
    let layout = check_ops([
        Op::AddScaledOutput {
            id: 1,
            scale: 2.,
            layout_config: None,
        },
        Op::OpenDrawer,
        Op::CompleteAnimations,
    ]);

    // The output is 1280x720 physical pixels at scale 2: 640x360 logical.
    assert_eq!(
        layout.drawer().render_area(),
        Some(Rectangle::new(
            Point::from((426.5, 0.)),
            Size::from((213.5, 360.))
        ))
    );
}

#[test]
fn drawer_stays_open_across_workspace_switch() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::OpenDrawer,
        Op::FocusWorkspaceDown,
        Op::CompleteAnimations,
    ]);

    assert!(layout.drawer().is_open());
    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(output_window_ids(&layout, 1), [2, 1]);
}

#[test]
fn drawer_stays_closed_across_workspace_switch() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FocusWorkspaceDown,
        Op::CompleteAnimations,
    ]);

    assert!(!layout.drawer().is_open());
}

#[test]
fn drawer_windows_are_on_the_active_output_only_while_drawer_is_visible() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        Op::AddOutput(2),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
    ]);

    // Closed: on no output.
    assert_eq!(output_window_ids(&layout, 1), [2]);
    assert_eq!(output_window_ids(&layout, 2), [] as [usize; 0]);
    let mut outputs = vec![];
    layout.with_windows(|win, output, _, _| outputs.push((*win.id(), output.map(|o| o.name()))));
    assert_eq!(outputs, [(2, Some("output1".to_owned())), (1, None)]);

    // Open: on the active output.
    check_ops_on_layout(&mut layout, [Op::OpenDrawer]);
    assert_eq!(output_window_ids(&layout, 1), [2, 1]);
    assert_eq!(output_window_ids(&layout, 2), [] as [usize; 0]);
    let mut outputs = vec![];
    layout.with_windows(|win, output, _, _| outputs.push((*win.id(), output.map(|o| o.name()))));
    assert_eq!(
        outputs,
        [
            (2, Some("output1".to_owned())),
            (1, Some("output1".to_owned()))
        ]
    );

    // The Drawer moves with the active output.
    check_ops_on_layout(&mut layout, [Op::FocusOutput(2)]);
    assert_eq!(output_window_ids(&layout, 1), [2]);
    assert_eq!(output_window_ids(&layout, 2), [1]);

    // While the closing slide runs, the windows are still drawn.
    check_ops_on_layout(&mut layout, [Op::CloseDrawer]);
    assert_eq!(output_window_ids(&layout, 2), [1]);

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(output_window_ids(&layout, 2), [] as [usize; 0]);
}

#[test]
fn drawer_window_is_reported_in_no_workspace() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
        Op::OpenDrawer,
    ]);

    let mut workspace_ids = vec![];
    layout.with_windows(|win, _, ws_id, _| workspace_ids.push((*win.id(), ws_id)));
    assert_eq!(workspace_ids, [(1, None)]);
}

#[test]
fn open_drawer_covers_workspace_windows_for_the_pointer() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::SetColumnWidth(SizeChange::SetProportion(100.)),
        Op::Communicate(1),
        Op::CompleteAnimations,
    ]);
    let output = output(&layout, 1);
    let over_drawer = Point::from((1000., 360.));
    let beside_drawer = Point::from((400., 360.));

    let hit = |layout: &Layout<TestWindow>, pos| {
        layout
            .window_under(&output, pos)
            .map(|(win, _hit)| *win.id())
    };

    assert_eq!(hit(&layout, over_drawer), Some(1));

    // The empty panel takes the hit and gives it to no window.
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    assert_eq!(hit(&layout, over_drawer), None);
    assert!(matches!(
        layout.drawer_under(&output, over_drawer),
        Some(DrawerHit::Panel)
    ));
    assert_eq!(hit(&layout, beside_drawer), Some(1));
    assert!(layout.drawer_under(&output, beside_drawer).is_none());

    check_ops_on_layout(
        &mut layout,
        [
            add_window(2),
            Op::MoveWindowToDrawer { id: Some(2) },
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(hit(&layout, over_drawer), Some(2));
    assert_eq!(hit(&layout, beside_drawer), Some(1));

    // The Drawer starts at x = 853, and its window one 16 px gap inside it.
    assert_eq!(hit(&layout, Point::from((868., 15.))), None);
    assert_eq!(hit(&layout, Point::from((870., 17.))), Some(2));
    assert_eq!(hit(&layout, Point::from((852., 17.))), Some(1));

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert_eq!(hit(&layout, over_drawer), Some(1));
}

#[test]
fn closing_a_drawer_window_removes_it() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::CloseWindow(1),
    ]);

    assert!(!layout.has_window(&1));
    assert_eq!(drawer_window_ids(&layout), [] as [usize; 0]);
}

#[test]
fn window_cannot_float_inside_the_drawer() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::ToggleWindowFloating { id: Some(1) },
    ]);

    let holder = layout.window_holder(&1).unwrap();
    assert!(matches!(holder, HolderRef::Drawer { .. }));
    assert!(!holder.is_floating(&1));
}

#[test]
fn floating_window_moved_to_drawer_becomes_a_column() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams {
                is_floating: true,
                ..TestWindowParams::new(1)
            },
        },
        Op::MoveWindowToDrawer { id: None },
        Op::Communicate(1),
    ]);

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert!(!layout.window_holder(&1).unwrap().is_floating(&1));
    assert_eq!(layout.drawer().windows().next().unwrap().size().w, 395);
}

#[test]
fn interactively_moved_window_does_not_enter_the_drawer() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::InteractiveMoveBegin {
            window: 1,
            output_idx: 1,
            px: 0.,
            py: 0.,
        },
        Op::InteractiveMoveUpdate {
            window: 1,
            dx: 1000.,
            dy: 0.,
            output_idx: 1,
            px: 0.,
            py: 0.,
        },
    ]);
    assert!(layout.interactive_move_is_moving());

    check_ops_on_layout(
        &mut layout,
        [
            Op::MoveWindowToDrawer { id: None },
            Op::MoveWindowToDrawer { id: Some(1) },
        ],
    );

    assert_eq!(drawer_window_ids(&layout), [] as [usize; 0]);
    assert!(layout.interactive_move_is_moving());
}

#[test]
#[should_panic(expected = "a Drawer window must be on no workspace")]
fn invariant_check_rejects_drawer_window_on_a_workspace() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
    ]);

    // Put a second handle to the Drawer's window on the workspace, behind the layout's back.
    let window = layout.drawer().windows().next().unwrap().clone();
    layout.add_window(
        window,
        AddWindowTarget::Auto,
        None,
        None,
        false,
        false,
        ActivateWindow::default(),
    );

    layout.verify_invariants();
}

#[test]
fn dnd_hold_over_the_drawer_does_not_activate_the_window_below() {
    // Holding a drag over window 2 for a second activates it, unless the Drawer covers it.
    let hold_over_window_2 = |open_drawer: bool| {
        let mut layout = check_ops([
            Op::AddOutput(1),
            add_window(1),
            Op::SetColumnWidth(SizeChange::SetProportion(50.)),
            Op::Communicate(1),
            add_window(2),
            Op::SetColumnWidth(SizeChange::SetProportion(50.)),
            Op::Communicate(2),
            Op::FocusColumnLeft,
            Op::CompleteAnimations,
        ]);
        if open_drawer {
            check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
        }
        assert_eq!(layout.focus().map(|win| *win.id()), Some(1));

        check_ops_on_layout(
            &mut layout,
            [
                Op::DndUpdate {
                    output_idx: 1,
                    px: 1000.,
                    py: 360.,
                },
                Op::AdvanceAnimations { msec_delta: 100 },
                Op::AdvanceAnimations { msec_delta: 1000 },
                Op::AdvanceAnimations { msec_delta: 1000 },
                Op::DndEnd,
                Op::CompleteAnimations,
            ],
        );
        layout.focus().map(|win| *win.id())
    };

    assert_eq!(hold_over_window_2(false), Some(2));
    assert_eq!(hold_over_window_2(true), Some(1));
}

#[test]
fn drawer_has_no_workspace_background_image() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::SetBackgroundImages { count: 2 },
        Op::OpenDrawer,
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
    ]);

    assert!(layout.drawer.space().background_image().is_none());
}

#[test]
#[should_panic(expected = "the Drawer's spaces must have no workspace background image")]
fn invariant_check_rejects_background_image_in_the_drawer() {
    let mut layout = check_ops([Op::AddOutput(1)]);

    let image = test_background_images(1).remove(0);
    layout.drawer.space_mut().set_background_image(Some(image));

    layout.verify_invariants();
}

fn focused_id(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| *win.id())
}

// One output, windows 1 and 2 in the Drawer (2 is its active window), windows 3 and 4 on the
// workspace (4 has focus), and the Drawer closed.
fn two_in_drawer_two_on_workspace() -> Layout<TestWindow> {
    check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        add_window(4),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::MoveWindowToDrawer { id: Some(2) },
    ])
}

#[test]
fn focus_drawer_toggle_moves_focus_into_the_open_drawer_and_back() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::FocusColumnLeft]);
    assert_eq!(focused_id(&layout), Some(3));
    assert!(!layout.drawer_has_focus());

    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));

    // Focus returns to the workspace window that had it, and the Drawer stays open.
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));
    assert!(layout.drawer().is_open());
}

#[test]
fn focus_drawer_toggle_opens_and_focuses_a_closed_drawer() {
    let mut layout = two_in_drawer_two_on_workspace();
    assert!(!layout.drawer().is_open());

    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert!(layout.drawer().is_open());
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
}

#[test]
fn focus_drawer_toggle_does_nothing_on_a_drawer_with_no_windows() {
    for open in [false, true] {
        let mut layout = check_ops([Op::AddOutput(1), add_window(1)]);
        if open {
            check_ops_on_layout(&mut layout, [Op::OpenDrawer]);
        }

        check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
        assert_eq!(layout.drawer().is_open(), open);
        assert!(!layout.drawer_has_focus());
        assert_eq!(focused_id(&layout), Some(1));
    }
}

#[test]
fn drawer_and_workspace_each_keep_their_focused_window() {
    let mut layout = two_in_drawer_two_on_workspace();

    // Move the Drawer's focus from window 2 to window 1, then leave the Drawer.
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::FocusColumnLeft,
            Op::FocusDrawerToggle,
        ],
    );
    assert_eq!(focused_id(&layout), Some(4));

    // Move the workspace's focus from window 4 to window 3, then go back to the Drawer.
    check_ops_on_layout(&mut layout, [Op::FocusColumnLeft, Op::FocusDrawerToggle]);
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert_eq!(focused_id(&layout), Some(3));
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

fn window(layout: &Layout<TestWindow>, id: usize) -> TestWindow {
    let (_, win) = layout.windows().find(|(_, win)| *win.id() == id).unwrap();
    win.clone()
}

#[test]
fn focus_and_move_binds_act_on_drawer_columns_while_the_drawer_has_focus() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert_eq!(drawer_columns(&layout), [[1], [2]]);

    check_ops_on_layout(&mut layout, [Op::FocusColumnLeft]);
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [Op::FocusColumnRight]);
    assert_eq!(focused_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::MoveColumnLeft { focus: true }]);
    assert_eq!(drawer_columns(&layout), [[2], [1]]);
    assert_eq!(focused_id(&layout), Some(2));

    // The workspace's columns and its own focused window are as they were.
    let workspace = layout.active_workspace().unwrap();
    assert_eq!(columns_of(workspace), [[3], [4]]);
    assert_eq!(workspace.active_window().map(|win| *win.id()), Some(4));
}

#[test]
fn consume_expel_and_tabbed_display_binds_act_on_drawer_columns() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::FocusColumnLeft,
            Op::ConsumeWindowIntoColumn,
        ],
    );
    assert_eq!(drawer_columns(&layout), [[1, 2]]);
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [Op::FocusWindowDown]);
    assert_eq!(focused_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::FocusWindowOrWorkspaceUp]);
    assert_eq!(focused_id(&layout), Some(1));

    // The two windows share the column's height until the column shows them as tabs.
    check_ops_on_layout(&mut layout, [Op::Communicate(1), Op::Communicate(2)]);
    let stacked_height = window(&layout, 1).size().h;
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleColumnTabbedDisplay,
            Op::Communicate(1),
            Op::Communicate(2),
        ],
    );
    let tabbed_height = window(&layout, 1).size().h;
    assert!(
        tabbed_height > stacked_height,
        "{tabbed_height} > {stacked_height}"
    );

    // The bottom window of the column leaves it.
    check_ops_on_layout(&mut layout, [Op::ExpelWindowFromColumn]);
    assert_eq!(drawer_columns(&layout), [[1], [2]]);

    let workspace = layout.active_workspace().unwrap();
    assert_eq!(columns_of(workspace), [[3], [4]]);
}

#[test]
fn resize_binds_act_on_drawer_columns_while_the_drawer_has_focus() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::Communicate(2),
            Op::Communicate(4),
        ],
    );
    let drawer_width = window(&layout, 2).size().w;
    let workspace_width = window(&layout, 4).size().w;

    check_ops_on_layout(
        &mut layout,
        [
            Op::SetColumnWidth(SizeChange::SetProportion(50.)),
            Op::Communicate(2),
            Op::Communicate(4),
        ],
    );
    assert!(window(&layout, 2).size().w < drawer_width);
    assert_eq!(window(&layout, 4).size().w, workspace_width);
}

#[test]
fn activating_a_window_focuses_its_focus_target() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::OpenDrawer]);
    assert_eq!(focused_id(&layout), Some(4));

    // A click on a window activates it.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(1)]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [Op::FocusWindow(3)]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));

    // The Drawer keeps the window that the click focused in it.
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn activating_a_window_in_the_closed_drawer_does_nothing() {
    let mut layout = two_in_drawer_two_on_workspace();

    check_ops_on_layout(&mut layout, [Op::FocusWindow(1)]);
    assert!(!layout.drawer().is_open());
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(4));
    assert_eq!(
        layout.drawer().active_window().map(|win| *win.id()),
        Some(2)
    );
}

#[test]
fn open_and_toggle_leave_focus_on_the_workspace_by_default() {
    for op in [Op::OpenDrawer, Op::ToggleDrawer] {
        let mut layout = two_in_drawer_two_on_workspace();
        check_ops_on_layout(&mut layout, [op]);

        assert!(layout.drawer().is_open());
        assert!(!layout.drawer_has_focus());
        assert_eq!(focused_id(&layout), Some(4));
    }
}

#[test]
fn open_and_toggle_focus_the_drawer_with_focus_on_open() {
    let focus_on_open = Op::UpdateDrawerConfig {
        left: false,
        width: 0.25,
        focus_on_open: true,
    };

    for op in [Op::OpenDrawer, Op::ToggleDrawer] {
        let mut layout = two_in_drawer_two_on_workspace();
        check_ops_on_layout(&mut layout, [focus_on_open.clone(), op]);

        assert!(layout.drawer().is_open());
        assert!(layout.drawer_has_focus());
        assert_eq!(focused_id(&layout), Some(2));
    }

    // A Drawer with no windows opens and takes no focus.
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        focus_on_open,
        Op::OpenDrawer,
    ]);
    assert!(layout.drawer().is_open());
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn closing_the_drawer_returns_focus_to_the_workspace() {
    for op in [Op::CloseDrawer, Op::ToggleDrawer] {
        let mut layout = two_in_drawer_two_on_workspace();
        check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle, op]);

        assert!(!layout.drawer().is_open());
        assert!(!layout.drawer_has_focus());
        assert_eq!(focused_id(&layout), Some(4));
    }
}

#[test]
fn closing_the_last_drawer_window_returns_focus_to_the_workspace() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle, Op::CloseWindow(2)]);

    // A window is left in the Drawer, so focus stays there.
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(4));
    assert!(layout.drawer().is_open());
}

#[test]
fn moving_the_last_drawer_window_out_returns_focus_to_the_workspace() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::MoveWindowOutOfDrawer { id: Some(1) },
            Op::MoveWindowOutOfDrawer { id: None },
        ],
    );

    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
}

#[test]
fn moving_the_focused_drawer_window_out_takes_focus_to_the_workspace() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::MoveWindowOutOfDrawer { id: None },
        ],
    );

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
}

#[test]
fn moving_another_drawer_window_out_by_id_leaves_focus_in_the_drawer() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::MoveWindowOutOfDrawer { id: Some(1) },
        ],
    );

    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
}

#[test]
fn only_the_window_of_the_focus_target_is_activated() {
    let mut layout = two_in_drawer_two_on_workspace();
    let activated = |layout: &Layout<TestWindow>| -> Vec<usize> {
        let mut ids: Vec<usize> = layout
            .windows()
            .filter(|(_, win)| win.0.pending_activated.get())
            .map(|(_, win)| *win.id())
            .collect();
        ids.sort();
        ids
    };

    check_ops_on_layout(
        &mut layout,
        [Op::OpenDrawer, Op::Refresh { is_active: true }],
    );
    assert_eq!(activated(&layout), [4]);

    check_ops_on_layout(
        &mut layout,
        [Op::FocusDrawerToggle, Op::Refresh { is_active: true }],
    );
    assert_eq!(activated(&layout), [2]);

    check_ops_on_layout(
        &mut layout,
        [Op::FocusDrawerToggle, Op::Refresh { is_active: true }],
    );
    assert_eq!(activated(&layout), [4]);
}

#[test]
fn visual_rectangle_of_the_focused_window_follows_the_focus_target() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [Op::OpenDrawer, Op::CompleteAnimations, Op::FocusColumnLeft],
    );
    let area = layout.drawer().area();

    // Window 3 is the first column of the workspace, at the left edge of the output.
    let rect = layout.focused_window_visual_rectangle().unwrap();
    assert!(rect.loc.x < area.loc.x, "{rect:?} is left of {area:?}");

    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    let rect = layout.focused_window_visual_rectangle().unwrap();
    assert!(area.contains_rect(rect), "{area:?} contains {rect:?}");

    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    let rect = layout.focused_window_visual_rectangle().unwrap();
    assert!(rect.loc.x < area.loc.x, "{rect:?} is left of {area:?}");
}

#[test]
fn dropping_a_dragged_workspace_window_focuses_the_workspace() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::InteractiveMoveBegin {
                window: 3,
                output_idx: 1,
                px: 0.,
                py: 0.,
            },
            Op::InteractiveMoveUpdate {
                window: 3,
                dx: 1000.,
                dy: 0.,
                output_idx: 1,
                px: 0.,
                py: 0.,
            },
        ],
    );
    assert!(layout.interactive_move_is_moving());

    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 3 }]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));
}

#[test]
fn drawer_keeps_focus_without_outputs() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FocusDrawerToggle,
        Op::RemoveOutput(1),
        Op::FocusDrawerToggle,
        Op::FocusDrawerToggle,
        Op::AddOutput(1),
    ]);

    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
#[should_panic(expected = "the Drawer can have focus only while it is open")]
fn invariant_check_rejects_focus_in_a_closed_drawer() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);

    // Close the Drawer behind the layout's back.
    layout.drawer.toggle();

    layout.verify_invariants();
}

#[test]
#[should_panic(expected = "the Drawer can have focus only while it holds a window")]
fn invariant_check_rejects_focus_in_a_drawer_with_no_windows() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
        Op::FocusDrawerToggle,
    ]);

    // Take the window out behind the layout's back.
    layout.drawer.remove_tile(&1, Transaction::new());

    layout.verify_invariants();
}
