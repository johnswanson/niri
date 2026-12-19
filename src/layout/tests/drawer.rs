use niri_config::{BackgroundEffect, Color, DrawerEdge};
use smithay::backend::renderer::Color32F;

use super::*;

fn add_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn add_window_to_drawer(id: usize) -> Op {
    Op::AddWindowToDrawer {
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
            default_column_width: Some(PresetSize::Proportion(1.)),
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
                default_column_width: Some(PresetSize::Proportion(1.)),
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
fn activating_a_window_in_the_closed_drawer_opens_the_drawer_and_focuses_the_window() {
    // `focus-on-open` is off by default: an action that names a window reaches it regardless.
    let mut layout = two_in_drawer_two_on_workspace();
    assert!(!layout.options.drawer.focus_on_open);

    check_ops_on_layout(&mut layout, [Op::FocusWindow(1)]);
    assert!(layout.drawer().is_open());
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));

    // The workspace keeps its own focused window.
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert_eq!(focused_id(&layout), Some(4));
}

// Returns the output name and the workspace index of the workspace that holds the window.
fn workspace_of(layout: &Layout<TestWindow>, id: usize) -> Option<(String, usize)> {
    layout.workspaces().find_map(|(mon, idx, ws)| {
        ws.windows()
            .any(|win| *win.id() == id)
            .then(|| (mon.unwrap().output().name(), idx))
    })
}

fn active_workspace_idx(layout: &Layout<TestWindow>) -> usize {
    layout.active_monitor_ref().unwrap().active_workspace_idx()
}

#[test]
fn move_column_to_workspace_takes_the_focused_drawer_column_out_with_focus() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert_eq!(focused_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::MoveColumnToWorkspace(1, true)]);

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(workspace_of(&layout, 2), Some(("output1".to_owned(), 1)));
    // Focus follows the column to its workspace, and the Drawer stays open.
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
    assert_eq!(active_workspace_idx(&layout), 1);
    assert!(layout.drawer().is_open());
}

#[test]
fn move_column_to_workspace_without_focus_leaves_focus_in_the_drawer() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [Op::FocusDrawerToggle, Op::MoveColumnToWorkspace(1, false)],
    );

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(workspace_of(&layout, 2), Some(("output1".to_owned(), 1)));
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
    assert_eq!(active_workspace_idx(&layout), 0);

    // With its last column gone, the Drawer cannot keep focus.
    check_ops_on_layout(&mut layout, [Op::MoveColumnToWorkspace(1, false)]);
    assert_eq!(drawer_window_ids(&layout), [0; 0]);
    assert_eq!(workspace_of(&layout, 1), Some(("output1".to_owned(), 1)));
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(4));
    assert_eq!(active_workspace_idx(&layout), 0);
}

#[test]
fn move_column_to_workspace_takes_out_the_whole_drawer_column() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::ConsumeOrExpelWindowLeft { id: None },
            Op::MoveColumnToWorkspace(1, true),
        ],
    );

    assert_eq!(drawer_window_ids(&layout), [0; 0]);
    assert_eq!(workspace_of(&layout, 1), Some(("output1".to_owned(), 1)));
    assert_eq!(workspace_of(&layout, 2), Some(("output1".to_owned(), 1)));
    assert_eq!(focused_id(&layout), Some(2));
}

#[test]
fn move_column_to_workspace_down_and_up_take_a_drawer_column_out() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [Op::FocusDrawerToggle, Op::MoveColumnToWorkspaceDown(true)],
    );
    assert_eq!(workspace_of(&layout, 2), Some(("output1".to_owned(), 1)));
    assert_eq!(active_workspace_idx(&layout), 1);
    assert_eq!(focused_id(&layout), Some(2));

    // Up from workspace 1, which is behind the Drawer now.
    check_ops_on_layout(
        &mut layout,
        [Op::FocusDrawerToggle, Op::MoveColumnToWorkspaceUp(true)],
    );
    assert_eq!(workspace_of(&layout, 1), Some(("output1".to_owned(), 0)));
    assert_eq!(active_workspace_idx(&layout), 0);
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn move_column_to_new_workspace_takes_a_drawer_column_out() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusDrawerToggle,
            Op::MoveColumnToNewWorkspace {
                ws_name: None,
                ws_idx: None,
                below: true,
                focus: true,
            },
        ],
    );

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(workspace_of(&layout, 2), Some(("output1".to_owned(), 1)));
    assert_eq!(focused_id(&layout), Some(2));
    assert_eq!(active_workspace_idx(&layout), 1);
}

#[test]
fn drawer_column_moved_to_a_workspace_gets_the_width_of_a_window_moved_out() {
    let mut moved_out = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut moved_out,
        [
            Op::FocusDrawerToggle,
            Op::MoveWindowOutOfDrawer { id: None },
            Op::Communicate(2),
        ],
    );

    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle, Op::Communicate(2)]);
    let width_in_drawer = window(&layout, 2).size().w;
    check_ops_on_layout(
        &mut layout,
        [Op::MoveColumnToWorkspace(1, true), Op::Communicate(2)],
    );

    let width = window(&layout, 2).size().w;
    assert_eq!(width, window(&moved_out, 2).size().w);
    assert_ne!(width, width_in_drawer);
}

// Two outputs, with output 1 active. Windows 1 and 2 are in the Drawer (2 is its active window),
// window 3 is on output 1, and window 4 is on the second workspace of output 2. Output 2 shows
// its first workspace. The Drawer is open and has focus.
fn focused_drawer_and_two_outputs() -> Layout<TestWindow> {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::AddOutput(2),
        add_window(1),
        add_window(2),
        add_window(3),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::MoveWindowToDrawer { id: Some(2) },
        Op::FocusOutput(2),
        add_window(4),
        Op::MoveWindowToWorkspaceDown(false),
        Op::FocusOutput(1),
        Op::FocusDrawerToggle,
    ]);
    assert_eq!(workspace_of(&layout, 3), Some(("output1".to_owned(), 0)));
    assert_eq!(workspace_of(&layout, 4), Some(("output2".to_owned(), 1)));
    assert_eq!(layout.active_output().unwrap().name(), "output1");
    assert_eq!(focused_id(&layout), Some(2));
    layout
}

#[test]
fn move_column_to_output_takes_the_focused_drawer_column_out_with_focus() {
    let mut layout = focused_drawer_and_two_outputs();

    check_ops_on_layout(
        &mut layout,
        [Op::MoveColumnToOutput {
            output_id: 2,
            target_ws_idx: None,
            activate: true,
        }],
    );

    assert_eq!(drawer_window_ids(&layout), [1]);
    // The active workspace of output 2 is its first.
    assert_eq!(workspace_of(&layout, 2), Some(("output2".to_owned(), 0)));
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
    assert_eq!(layout.active_output().unwrap().name(), "output2");
    // The open Drawer goes with the user.
    assert_eq!(layout.drawer().output().unwrap().name(), "output2");
}

#[test]
fn move_column_to_output_without_focus_leaves_focus_in_the_drawer() {
    let mut layout = focused_drawer_and_two_outputs();

    check_ops_on_layout(
        &mut layout,
        [Op::MoveColumnToOutput {
            output_id: 2,
            target_ws_idx: None,
            activate: false,
        }],
    );

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(workspace_of(&layout, 2), Some(("output2".to_owned(), 0)));
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
    assert_eq!(layout.active_output().unwrap().name(), "output1");
}

#[test]
fn move_column_to_output_puts_a_drawer_column_on_the_given_workspace() {
    let mut layout = focused_drawer_and_two_outputs();

    check_ops_on_layout(
        &mut layout,
        [Op::MoveColumnToOutput {
            output_id: 2,
            target_ws_idx: Some(1),
            activate: true,
        }],
    );

    assert_eq!(workspace_of(&layout, 2), Some(("output2".to_owned(), 1)));
    assert_eq!(focused_id(&layout), Some(2));
}

#[test]
fn move_column_to_the_drawer_output_puts_a_drawer_column_on_its_active_workspace() {
    let mut layout = focused_drawer_and_two_outputs();

    check_ops_on_layout(
        &mut layout,
        [Op::MoveColumnToOutput {
            output_id: 1,
            target_ws_idx: None,
            activate: true,
        }],
    );

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(workspace_of(&layout, 2), Some(("output1".to_owned(), 0)));
    assert_eq!(focused_id(&layout), Some(2));
}

#[test]
fn move_window_to_workspace_takes_the_focused_drawer_window_out_with_focus() {
    // Each move, and the workspace of output 1 that the window lands on.
    let moves = [
        (Op::MoveWindowToWorkspaceDown(true), 1),
        // The active workspace is the first: the window lands on it.
        (Op::MoveWindowToWorkspaceUp(true), 0),
        (
            Op::MoveWindowToWorkspace {
                window_id: None,
                workspace_idx: 1,
            },
            1,
        ),
        (
            Op::MoveWindowToNewWorkspace {
                ws_name: None,
                ws_idx: None,
                below: true,
                focus: true,
            },
            1,
        ),
        (
            Op::MoveWindowToNewWorkspace {
                ws_name: None,
                ws_idx: None,
                below: false,
                focus: true,
            },
            0,
        ),
    ];

    for (op, workspace_idx) in moves {
        let mut layout = focused_drawer_and_two_outputs();
        let name = format!("{op:?}");

        check_ops_on_layout(&mut layout, [op]);

        assert_eq!(drawer_window_ids(&layout), [1], "{name}");
        assert_eq!(
            workspace_of(&layout, 2),
            Some(("output1".to_owned(), workspace_idx)),
            "{name}"
        );
        assert!(!layout.drawer_has_focus(), "{name}");
        assert_eq!(focused_id(&layout), Some(2), "{name}");
        assert_eq!(active_workspace_idx(&layout), workspace_idx, "{name}");
    }
}

#[test]
fn move_window_to_workspace_without_focus_leaves_focus_in_the_drawer() {
    let moves = [
        Op::MoveWindowToWorkspaceDown(false),
        Op::MoveWindowToNewWorkspace {
            ws_name: None,
            ws_idx: None,
            below: true,
            focus: false,
        },
    ];

    for op in moves {
        let mut layout = focused_drawer_and_two_outputs();
        let name = format!("{op:?}");

        check_ops_on_layout(&mut layout, [op]);

        assert_eq!(drawer_window_ids(&layout), [1], "{name}");
        assert_eq!(
            workspace_of(&layout, 2),
            Some(("output1".to_owned(), 1)),
            "{name}"
        );
        assert!(layout.drawer_has_focus(), "{name}");
        assert_eq!(focused_id(&layout), Some(1), "{name}");
        assert_eq!(active_workspace_idx(&layout), 0, "{name}");
    }
}

#[test]
fn move_window_to_output_takes_the_focused_drawer_window_out_with_focus() {
    for (target_ws_idx, workspace_idx) in [(None, 0), (Some(1), 1)] {
        let mut layout = focused_drawer_and_two_outputs();

        check_ops_on_layout(
            &mut layout,
            [Op::MoveWindowToOutput {
                window_id: None,
                output_id: 2,
                target_ws_idx,
            }],
        );

        assert_eq!(drawer_window_ids(&layout), [1]);
        assert_eq!(
            workspace_of(&layout, 2),
            Some(("output2".to_owned(), workspace_idx))
        );
        assert!(!layout.drawer_has_focus());
        assert_eq!(focused_id(&layout), Some(2));
        assert_eq!(layout.active_output().unwrap().name(), "output2");
        // The open Drawer goes with the user.
        assert_eq!(layout.drawer().output().unwrap().name(), "output2");
    }
}

#[test]
fn drawer_window_moved_to_a_workspace_gets_the_width_of_a_window_moved_out() {
    let mut moved_out = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut moved_out,
        [
            Op::FocusDrawerToggle,
            Op::MoveWindowOutOfDrawer { id: None },
            Op::Communicate(2),
        ],
    );

    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle, Op::Communicate(2)]);
    let width_in_drawer = window(&layout, 2).size().w;
    check_ops_on_layout(
        &mut layout,
        [Op::MoveWindowToWorkspaceDown(true), Op::Communicate(2)],
    );

    let width = window(&layout, 2).size().w;
    assert_eq!(width, window(&moved_out, 2).size().w);
    assert_ne!(width, width_in_drawer);
}

#[test]
fn window_moves_out_of_the_drawer_need_the_drawer_to_have_focus() {
    // The Drawer is open, and focus is on the workspace: the binds act on the workspace window.
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [Op::OpenDrawer, Op::MoveWindowToWorkspaceDown(true)],
    );

    assert_eq!(drawer_window_ids(&layout), [1, 2]);
    assert_eq!(workspace_of(&layout, 4), Some(("output1".to_owned(), 1)));
}

#[test]
fn column_moves_out_of_the_drawer_need_the_drawer_to_have_focus() {
    // The Drawer is open, and focus is on the workspace: the binds act on the workspace column.
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [Op::OpenDrawer, Op::MoveColumnToWorkspace(1, true)],
    );

    assert_eq!(drawer_window_ids(&layout), [1, 2]);
    assert_eq!(workspace_of(&layout, 4), Some(("output1".to_owned(), 1)));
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
        default_column_width: Some(PresetSize::Proportion(1.)),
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

#[test]
fn window_added_to_closed_drawer_leaves_drawer_closed_and_focus_on_workspace() {
    let layout = check_ops([Op::AddOutput(1), add_window(1), add_window_to_drawer(2)]);

    assert_eq!(drawer_window_ids(&layout), [2]);
    assert_eq!(workspace_window_ids(&layout), [1]);
    assert!(!layout.drawer().is_open());
    assert_eq!(layout.focus().map(|win| *win.id()), Some(1));
}

#[test]
fn window_added_to_open_drawer_leaves_focus_on_workspace() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::ToggleDrawer,
        add_window_to_drawer(2),
    ]);

    assert_eq!(drawer_window_ids(&layout), [2]);
    assert_eq!(workspace_window_ids(&layout), [1]);
    assert!(layout.drawer().is_open());
    assert_eq!(layout.focus().map(|win| *win.id()), Some(1));
}

#[test]
fn window_added_to_drawer_with_empty_workspace_gets_no_focus() {
    let layout = check_ops([Op::AddOutput(1), add_window_to_drawer(1)]);

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert_eq!(layout.focus().map(|win| *win.id()), None);
}

#[test]
fn windows_added_to_drawer_are_separate_full_width_columns() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window_to_drawer(1),
        add_window_to_drawer(2),
    ]);

    let space = layout.drawer().space();
    let columns: Vec<Vec<usize>> = space
        .scrolling()
        .columns()
        .map(|col| col.tiles().map(|(tile, _)| *tile.window().id()).collect())
        .collect();
    assert_eq!(columns, [vec![1], vec![2]]);

    // The Drawer is 427 wide, and the gaps take 16 on each side.
    let widths: Vec<i32> = layout
        .drawer()
        .windows()
        .map(|win| win.requested_size().unwrap().w)
        .collect();
    assert_eq!(widths, [395, 395]);
}

#[test]
fn floating_window_added_to_drawer_is_tiled() {
    let mut params = TestWindowParams::new(1);
    params.is_floating = true;
    let layout = check_ops([Op::AddOutput(1), Op::AddWindowToDrawer { params }]);

    assert_eq!(drawer_window_ids(&layout), [1]);
    assert!(layout.drawer().space().floating().is_empty());
}

#[test]
fn window_added_to_drawer_can_be_moved_out() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window_to_drawer(2),
        Op::MoveWindowOutOfDrawer { id: None },
    ]);

    assert_eq!(drawer_window_ids(&layout), [] as [usize; 0]);
    assert_eq!(workspace_window_ids(&layout), [1, 2]);
    assert_eq!(layout.focus().map(|win| *win.id()), Some(2));
}

#[test]
fn window_added_to_drawer_without_outputs() {
    let layout = check_ops([add_window(1), add_window_to_drawer(2), Op::AddOutput(1)]);

    assert_eq!(drawer_window_ids(&layout), [2]);
    assert_eq!(workspace_window_ids(&layout), [1]);
}

fn set_urgent(id: usize, urgent: bool) -> Op {
    Op::SetWindowUrgent { id, urgent }
}

/// Returns the urgent lines that the output draws: the rectangle and the color of each.
fn urgent_lines(
    layout: &mut Layout<TestWindow>,
    output_id: usize,
) -> Vec<(Rectangle<f64, Logical>, Color32F)> {
    let output = output(layout, output_id);
    layout.update_render_elements(Some(&output));

    let mut lines = vec![];
    layout.render_drawer_urgent_line_for_output(&output, &mut |elem| {
        lines.push((elem.geo(), elem.color()));
    });
    lines
}

#[test]
fn urgent_window_in_closed_drawer_shows_line_at_the_right_edge() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window_to_drawer(2),
        set_urgent(2, true),
    ]);

    assert!(layout.is_drawer_urgent_line_shown(&output(&layout, 1)));

    let lines = urgent_lines(&mut layout, 1);
    assert_eq!(lines.len(), 1);
    // The right edge of the 1280×720 output, 3 px thick.
    assert_eq!(
        lines[0].0,
        Rectangle::new(Point::from((1277., 0.)), Size::from((3., 720.)))
    );
}

#[test]
fn urgent_line_is_at_the_left_edge_for_a_left_drawer() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: true,
            width: 0.25,
            focus_on_open: false,
            default_column_width: Some(PresetSize::Proportion(1.)),
        },
        add_window_to_drawer(2),
        set_urgent(2, true),
    ]);

    let lines = urgent_lines(&mut layout, 1);
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].0,
        Rectangle::new(Point::from((0., 0.)), Size::from((3., 720.)))
    );
}

#[test]
fn no_urgent_line_without_an_urgent_drawer_window() {
    let mut layout = check_ops([Op::AddOutput(1), add_window(1), add_window_to_drawer(2)]);

    assert!(!layout.is_drawer_urgent_line_shown(&output(&layout, 1)));
    assert!(urgent_lines(&mut layout, 1).is_empty());

    // An urgent workspace window is not the Drawer's business.
    check_ops_on_layout(&mut layout, [set_urgent(1, true)]);
    assert!(!layout.is_drawer_urgent_line_shown(&output(&layout, 1)));
    assert!(urgent_lines(&mut layout, 1).is_empty());
}

#[test]
fn urgent_line_goes_away_when_no_drawer_window_is_urgent_any_more() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window_to_drawer(2),
        add_window_to_drawer(3),
        set_urgent(2, true),
        set_urgent(3, true),
    ]);
    assert_eq!(urgent_lines(&mut layout, 1).len(), 1);

    // One of the two is still urgent.
    check_ops_on_layout(&mut layout, [set_urgent(2, false)]);
    assert_eq!(urgent_lines(&mut layout, 1).len(), 1);

    check_ops_on_layout(&mut layout, [set_urgent(3, false)]);
    assert!(!layout.is_drawer_urgent_line_shown(&output(&layout, 1)));
    assert!(urgent_lines(&mut layout, 1).is_empty());
}

#[test]
fn urgent_line_goes_away_when_the_urgent_window_leaves_the_drawer() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window_to_drawer(2),
        set_urgent(2, true),
    ]);
    assert_eq!(urgent_lines(&mut layout, 1).len(), 1);

    check_ops_on_layout(&mut layout, [Op::MoveWindowOutOfDrawer { id: Some(2) }]);
    assert!(urgent_lines(&mut layout, 1).is_empty());
}

#[test]
fn urgent_line_goes_away_when_the_drawer_opens_and_returns_when_it_closes() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window_to_drawer(2),
        set_urgent(2, true),
    ]);
    assert_eq!(urgent_lines(&mut layout, 1).len(), 1);

    // The line goes as soon as the Drawer starts to open.
    check_ops_on_layout(&mut layout, [Op::OpenDrawer]);
    assert!(!layout.is_drawer_urgent_line_shown(&output(&layout, 1)));
    assert!(urgent_lines(&mut layout, 1).is_empty());

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert!(urgent_lines(&mut layout, 1).is_empty());

    // The line returns as soon as the Drawer starts to close.
    check_ops_on_layout(&mut layout, [Op::CloseDrawer]);
    assert_eq!(urgent_lines(&mut layout, 1).len(), 1);

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(urgent_lines(&mut layout, 1).len(), 1);
}

#[test]
fn urgent_line_is_only_on_the_active_output() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        Op::AddOutput(2),
        add_window_to_drawer(2),
        set_urgent(2, true),
        Op::FocusOutput(1),
    ]);

    assert_eq!(urgent_lines(&mut layout, 1).len(), 1);
    assert!(!layout.is_drawer_urgent_line_shown(&output(&layout, 2)));
    assert!(urgent_lines(&mut layout, 2).is_empty());

    check_ops_on_layout(&mut layout, [Op::FocusOutput(2)]);
    assert!(urgent_lines(&mut layout, 1).is_empty());
    assert_eq!(urgent_lines(&mut layout, 2).len(), 1);
}

#[test]
fn urgent_line_uses_the_urgent_color_of_the_focus_ring() {
    let color = niri_config::Color::from_rgba8_unpremul(0, 255, 0, 255);
    let mut config = niri_config::Config::default();
    config.layout.focus_ring.urgent_color = color;
    // The border is off, so its urgent color is not the one in use.
    config.layout.border.urgent_color = niri_config::Color::from_rgba8_unpremul(0, 0, 255, 255);

    let mut layout = check_ops_with_options(
        Options::from_config(&config),
        [
            Op::AddOutput(1),
            add_window_to_drawer(2),
            set_urgent(2, true),
        ],
    );

    let lines = urgent_lines(&mut layout, 1);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].1, Color32F::from(color.to_array_premul()));
}

#[test]
fn urgent_line_uses_the_urgent_color_of_the_border_when_the_border_is_on() {
    let color = niri_config::Color::from_rgba8_unpremul(0, 0, 255, 255);
    let mut config = niri_config::Config::default();
    config.layout.border.off = false;
    config.layout.border.urgent_color = color;
    config.layout.focus_ring.urgent_color = niri_config::Color::from_rgba8_unpremul(0, 255, 0, 255);

    let mut layout = check_ops_with_options(
        Options::from_config(&config),
        [
            Op::AddOutput(1),
            add_window_to_drawer(2),
            set_urgent(2, true),
        ],
    );

    let lines = urgent_lines(&mut layout, 1);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].1, Color32F::from(color.to_array_premul()));
}

#[test]
fn urgent_line_follows_the_working_area_and_the_scale() {
    let mut layout = check_ops([
        Op::AddScaledOutput {
            id: 1,
            scale: 1.5,
            layout_config: None,
        },
        add_window_to_drawer(2),
        set_urgent(2, true),
    ]);

    let area = layout.drawer().area();
    let lines = urgent_lines(&mut layout, 1);
    assert_eq!(lines.len(), 1);
    let line = lines[0].0;

    // The line is a whole number of physical pixels, at the outer edge of the Drawer's area.
    let physical_width = line.size.w * 1.5;
    assert!((physical_width - physical_width.round()).abs() < 1e-9);
    assert!(line.size.w >= 3. && line.size.w < 4., "{}", line.size.w);
    assert_eq!(line.size.h, area.size.h);
    assert_eq!(line.loc.y, area.loc.y);
    assert_eq!(line.loc.x + line.size.w, area.loc.x + area.size.w);
}

fn view_pos(layout: &Layout<TestWindow>) -> f64 {
    layout.active_workspace().unwrap().scrolling().view_pos()
}

/// Returns the size of every window on a workspace, sorted by window id.
fn workspace_window_sizes(layout: &Layout<TestWindow>) -> Vec<(usize, Size<i32, Logical>)> {
    let mut sizes: Vec<_> = layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.windows())
        .map(|win| (*win.id(), win.size()))
        .collect();
    sizes.sort_by_key(|(id, _)| *id);
    sizes
}

/// Ops that give the windows the sizes that the layout asked for.
fn communicate(ids: impl IntoIterator<Item = usize>) -> Vec<Op> {
    ids.into_iter().map(Op::Communicate).collect()
}

/// One 1280 px wide output with two columns of 616 px, which fill it with 16 px gaps, and the
/// view at rest at -16. Window 1 is in the first column, window 2 in the second, and the second
/// column has focus.
fn two_columns() -> Vec<Op> {
    vec![
        Op::AddOutput(1),
        add_window(1),
        Op::Communicate(1),
        add_window(2),
        Op::Communicate(2),
        Op::FocusColumnFirst,
        Op::FocusColumnLast,
        Op::CompleteAnimations,
    ]
}

fn drawer_on_the_left() -> Op {
    Op::UpdateDrawerConfig {
        left: true,
        width: 1. / 3.,
        focus_on_open: false,
        default_column_width: Some(PresetSize::Proportion(1.)),
    }
}

#[test]
fn opening_drawer_scrolls_focused_column_into_visible_area() {
    let mut layout = check_ops(two_columns());
    assert_eq!(view_pos(&layout), -16.);

    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);

    // The Drawer covers x from 853. The focused second column ends at 1248 in the strip, and
    // moves left just far enough to end one gap before the Drawer.
    assert_eq!(view_pos(&layout), 1248. + 16. - 853.);
}

#[test]
fn opening_drawer_on_the_left_scrolls_focused_column_into_visible_area() {
    let mut layout = check_ops(two_columns());
    check_ops_on_layout(
        &mut layout,
        [
            drawer_on_the_left(),
            Op::FocusColumnFirst,
            Op::OpenDrawer,
            Op::CompleteAnimations,
        ],
    );

    // The Drawer covers x up to 427. The focused first column starts one gap after it.
    assert_eq!(view_pos(&layout), -427. - 16.);
}

#[test]
fn opening_drawer_does_not_scroll_when_focused_column_is_clear_of_it() {
    let mut layout = check_ops(two_columns());
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusColumnFirst,
            Op::CompleteAnimations,
            Op::OpenDrawer,
            Op::CompleteAnimations,
        ],
    );

    // The first column ends at 616 on screen plus its gap, left of the Drawer at 853.
    assert_eq!(view_pos(&layout), -16.);
}

#[test]
fn drawer_does_not_resize_workspace_windows() {
    let mut ops = two_columns();
    ops.extend([
        // A column of the full width of the working area, and a maximized one.
        add_window(3),
        Op::MaximizeColumn,
        add_window(4),
        Op::MaximizeWindowToEdges { id: None },
        Op::AddOutput(2),
    ]);
    ops.extend(communicate(1..=4));
    let mut layout = check_ops(ops);

    let sizes = workspace_window_sizes(&layout);
    assert_eq!(
        sizes,
        [
            (1, Size::from((616, 688))),
            (2, Size::from((616, 688))),
            (3, Size::from((1248, 688))),
            (4, Size::from((1280, 720))),
        ]
    );

    let steps = [
        vec![Op::OpenDrawer],
        vec![Op::CompleteAnimations],
        // The open Drawer moves to the other output and back.
        vec![Op::FocusOutput(2)],
        vec![Op::FocusOutput(1)],
        vec![drawer_on_the_left()],
        vec![Op::CloseDrawer],
        vec![Op::CompleteAnimations],
    ];
    for step in steps {
        let name = format!("{step:?}");
        check_ops_on_layout(&mut layout, step);
        check_ops_on_layout(&mut layout, communicate(1..=4));
        assert_eq!(workspace_window_sizes(&layout), sizes, "after {name}");
    }
}

#[test]
fn window_opened_with_drawer_open_is_sized_against_full_working_area() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::OpenDrawer,
        add_window(1),
        Op::Communicate(1),
    ]);

    // Half of the 1280 px wide working area less the gaps, as without the Drawer.
    assert_eq!(
        workspace_window_sizes(&layout),
        [(1, Size::from((616, 688)))]
    );
}

#[test]
fn windows_opened_with_drawer_open_are_sized_by_where_they_open() {
    let mut layout = check_ops(two_columns());
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    let view_pos_before = view_pos(&layout);

    check_ops_on_layout(
        &mut layout,
        [add_window_to_drawer(3), Op::CompleteAnimations],
    );

    // A window that opens in the Drawer takes the Drawer's width less the gaps, and leaves the
    // workspace view where it was.
    let drawer_widths: Vec<i32> = layout
        .drawer()
        .windows()
        .map(|win| win.requested_size().unwrap().w)
        .collect();
    assert_eq!(drawer_widths, [395]);
    assert!(layout.drawer().is_open());
    assert_eq!(view_pos(&layout), view_pos_before);

    check_ops_on_layout(&mut layout, [add_window(4), Op::Communicate(4)]);

    // A window that opens on the workspace still gets half of the full working area.
    assert_eq!(
        workspace_window_sizes(&layout),
        [
            (1, Size::from((616, 688))),
            (2, Size::from((616, 688))),
            (4, Size::from((616, 688))),
        ]
    );
}

#[test]
fn preset_widths_with_drawer_open_resolve_against_full_working_area() {
    let widths = |open_drawer: bool| {
        let mut layout = check_ops([Op::AddOutput(1), add_window(1), Op::Communicate(1)]);
        if open_drawer {
            check_ops_on_layout(&mut layout, [Op::OpenDrawer]);
        }

        let mut widths = Vec::new();
        for _ in 0..3 {
            check_ops_on_layout(
                &mut layout,
                [Op::SwitchPresetColumnWidth, Op::Communicate(1)],
            );
            widths.push(workspace_window_sizes(&layout)[0].1.w);
        }
        widths
    };

    let without_drawer = widths(false);
    // The presets differ, so the comparison below is not between three equal widths.
    assert_ne!(without_drawer[0], without_drawer[1]);
    assert_eq!(widths(true), without_drawer);
}

#[test]
fn closing_drawer_restores_view_position() {
    let mut layout = check_ops(two_columns());
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), 411.);

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), -16.);
}

#[test]
fn closing_drawer_restores_a_view_position_that_fitting_would_not_choose() {
    // Three columns. The view rests with the second and third in view, and focus on the third.
    let mut ops = two_columns();
    ops.extend([
        add_window(3),
        Op::Communicate(3),
        Op::CompleteAnimations,
        Op::FocusColumnLeft,
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);
    // The second column is in view already, so focusing it did not scroll.
    assert_eq!(view_pos(&layout), 616.);

    // The second column is clear of the Drawer too. Focus the third, which is not.
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusColumnRight,
            Op::CompleteAnimations,
            Op::OpenDrawer,
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(view_pos(&layout), 1880. + 16. - 853.);

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), 616.);
}

#[test]
fn closing_drawer_does_not_restore_view_after_focus_change() {
    let mut layout = check_ops(two_columns());
    check_ops_on_layout(
        &mut layout,
        [
            Op::OpenDrawer,
            Op::CompleteAnimations,
            // Away and back: the same column has focus again, at the same place in the view.
            Op::FocusColumnFirst,
            Op::FocusColumnLast,
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(view_pos(&layout), 411.);

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);

    // The focused column is in view, so nothing scrolls the view back.
    assert_eq!(view_pos(&layout), 411.);
}

#[test]
fn closing_drawer_does_not_restore_view_after_scroll() {
    let mut layout = check_ops(two_columns());
    check_ops_on_layout(
        &mut layout,
        [
            Op::OpenDrawer,
            Op::CompleteAnimations,
            Op::CenterColumn,
            Op::CompleteAnimations,
        ],
    );
    let centered = view_pos(&layout);
    assert_ne!(centered, 411.);

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), centered);
}

#[test]
fn closing_drawer_does_not_restore_view_after_scroll_gesture() {
    let mut layout = check_ops(two_columns());
    check_ops_on_layout(
        &mut layout,
        [
            Op::OpenDrawer,
            Op::CompleteAnimations,
            // A gesture that does not move: the view comes to rest where it was.
            Op::ViewOffsetGestureBegin {
                output_idx: 1,
                workspace_idx: None,
                is_touchpad: true,
            },
            Op::ViewOffsetGestureEnd {
                is_touchpad: Some(true),
            },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(view_pos(&layout), 411.);

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), 411.);
}

#[test]
fn column_wider_than_visible_area_keeps_width_and_aligns_left() {
    for left in [false, true] {
        let mut layout = check_ops(two_columns());
        check_ops_on_layout(
            &mut layout,
            [
                Op::UpdateDrawerConfig {
                    left,
                    width: 1. / 3.,
                    focus_on_open: false,
                    default_column_width: Some(PresetSize::Proportion(1.)),
                },
                Op::SetColumnWidth(SizeChange::SetFixed(1000)),
                Op::Communicate(2),
                Op::OpenDrawer,
                Op::CompleteAnimations,
                Op::Communicate(2),
            ],
        );

        assert_eq!(workspace_window_sizes(&layout)[1].1.w, 1000);

        // The second column starts at 632 in the strip. The visible area starts at the left
        // edge of the output, or at the inner edge of a Drawer on the left.
        let visible_left = if left { 427. } else { 0. };
        assert_eq!(view_pos(&layout), 632. - visible_left, "left: {left}");
    }
}

#[test]
fn center_column_centers_within_visible_area() {
    for left in [false, true] {
        let mut layout = check_ops(two_columns());
        check_ops_on_layout(
            &mut layout,
            [
                Op::UpdateDrawerConfig {
                    left,
                    width: 1. / 3.,
                    focus_on_open: false,
                    default_column_width: Some(PresetSize::Proportion(1.)),
                },
                Op::OpenDrawer,
                Op::CenterColumn,
                Op::CompleteAnimations,
            ],
        );

        // The visible area is 853 px wide. The second column starts at 632 and is 616 wide.
        let visible_left = if left { 427. } else { 0. };
        assert_eq!(
            view_pos(&layout),
            632. - (853. - 616.) / 2. - visible_left,
            "left: {left}"
        );
    }
}

#[test]
fn always_centered_column_is_centered_within_visible_area() {
    let options = Options {
        layout: niri_config::Layout {
            center_focused_column: CenterFocusedColumn::Always,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut layout = check_ops_with_options(options, two_columns());
    assert_eq!(view_pos(&layout), 632. - (1280. - 616.) / 2.);

    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), 632. - (853. - 616.) / 2.);

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), 632. - (1280. - 616.) / 2.);
}

#[test]
fn drawer_does_not_move_floating_windows() {
    let floating_positions = |layout: &Layout<TestWindow>| -> Vec<_> {
        let ws = layout.active_workspace().unwrap();
        ws.floating()
            .tiles_with_offsets()
            .map(|(tile, pos)| (*tile.window().id(), pos, tile.window().size()))
            .collect()
    };

    let mut ops = two_columns();
    ops.extend([
        Op::AddWindow {
            params: TestWindowParams {
                is_floating: true,
                ..TestWindowParams::new(3)
            },
        },
        // Under the Drawer.
        Op::MoveFloatingWindow {
            id: None,
            x: PositionChange::SetFixed(1100.),
            y: PositionChange::SetFixed(100.),
            animate: false,
        },
        Op::Communicate(3),
    ]);
    let mut layout = check_ops(ops);
    let before = floating_positions(&layout);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].1.x, 1100.);

    for op in [Op::OpenDrawer, Op::CompleteAnimations, Op::CloseDrawer] {
        check_ops_on_layout(&mut layout, [op, Op::Communicate(3)]);
        assert_eq!(floating_positions(&layout), before);
        assert_eq!(
            layout.active_workspace().unwrap().floating().working_area(),
            Rectangle::from_size(Size::from((1280., 720.)))
        );
    }
}

#[test]
fn drawer_narrows_every_workspace_of_its_output_only() {
    let mut ops = two_columns();
    ops.extend([
        // A second workspace with two columns of its own.
        Op::FocusWorkspaceDown,
        add_window(3),
        Op::Communicate(3),
        add_window(4),
        Op::Communicate(4),
        Op::FocusColumnFirst,
        Op::FocusColumnLast,
        Op::CompleteAnimations,
        Op::OpenDrawer,
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);
    assert_eq!(view_pos(&layout), 411.);

    // The first workspace was not shown when the Drawer opened, and has scrolled all the same.
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceUp, Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), 411.);

    // The Drawer follows focus to another output, and the first output gets its view back.
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddOutput(2),
            Op::FocusOutput(2),
            add_window(5),
            Op::Communicate(5),
            add_window(6),
            Op::Communicate(6),
            Op::CompleteAnimations,
        ],
    );
    assert!(layout.drawer().is_open());
    // The sixth window opened as the second column, and came to rest clear of the Drawer.
    assert_eq!(view_pos(&layout), 411.);

    check_ops_on_layout(&mut layout, [Op::FocusOutput(1), Op::CompleteAnimations]);
    assert_eq!(view_pos(&layout), 411.);
    check_ops_on_layout(&mut layout, [Op::FocusOutput(2), Op::CompleteAnimations]);
    let first_output = output(&layout, 1);
    let mon = layout.monitor_for_output(&first_output).unwrap();
    for ws in &mon.workspaces[..2] {
        assert_eq!(ws.scrolling().view_pos(), -16.);
    }
}

#[test]
fn view_scroll_animates_with_the_drawer_slide() {
    let slide = niri_config::Animation {
        off: false,
        kind: niri_config::animations::Kind::Easing(niri_config::animations::EasingParams {
            duration_ms: 1000,
            curve: niri_config::animations::Curve::Linear,
        }),
    };
    let mut options = Options::default();
    options.animations.drawer_open.0 = slide;
    options.animations.drawer_close.0 = slide;
    // Not the animation that the view must use here.
    options.animations.horizontal_view_movement.0.off = true;

    let mut layout = check_ops_with_options(options, two_columns());
    assert_eq!(view_pos(&layout), -16.);

    check_ops_on_layout(
        &mut layout,
        [Op::OpenDrawer, Op::AdvanceAnimations { msec_delta: 500 }],
    );
    // Halfway through the slide the Drawer is half in (213.5 px, rounded to a pixel), and the view
    // is halfway from -16 to 411.
    assert_eq!(layout.drawer().render_area().unwrap().loc.x, 853. + 214.);
    assert_eq!(view_pos(&layout), 197.5);

    check_ops_on_layout(&mut layout, [Op::AdvanceAnimations { msec_delta: 500 }]);
    assert_eq!(view_pos(&layout), 411.);

    check_ops_on_layout(
        &mut layout,
        [Op::CloseDrawer, Op::AdvanceAnimations { msec_delta: 500 }],
    );
    assert_eq!(view_pos(&layout), 197.5);
}

#[test]
fn drawer_is_inside_the_working_area() {
    let mut layout = Layout::<TestWindow>::default();
    // A bar of 32 px on top and a panel of 80 px on the right, as layer-shell exclusive zones
    // leave it.
    layout.drawer.set_output_working_area(Rectangle::new(
        Point::from((0., 32.)),
        Size::from((1200., 688.)),
    ));
    layout.toggle_drawer();

    // One third of the 1280 px wide output, against the right edge of the working area.
    assert_eq!(
        layout.drawer().area(),
        Rectangle::new(Point::from((773., 32.)), Size::from((427., 688.)))
    );

    let mut options = Options::clone(&layout.options);
    options.drawer.edge = DrawerEdge::Left;
    layout.update_options(options);
    assert_eq!(
        layout.drawer().area(),
        Rectangle::new(Point::from((0., 32.)), Size::from((427., 688.)))
    );
}

#[test]
fn move_to_new_workspace_from_the_drawer_adds_the_workspace_that_takes_the_window() {
    for column_form in [false, true] {
        let mut layout = check_ops([
            Op::AddOutput(1),
            add_window(1),
            Op::FocusWorkspaceDown,
            add_window(2),
            add_window_to_drawer(3),
            Op::ToggleDrawer,
            Op::FocusDrawerToggle,
        ]);
        assert_eq!(layout.workspaces().count(), 3);

        // The reference is the first workspace: the new workspace goes above it.
        let op = if column_form {
            Op::MoveColumnToNewWorkspace {
                ws_name: None,
                ws_idx: Some(0),
                below: false,
                focus: false,
            }
        } else {
            Op::MoveWindowToNewWorkspace {
                ws_name: None,
                ws_idx: Some(0),
                below: false,
                focus: false,
            }
        };
        check_ops_on_layout(&mut layout, [op]);

        assert_eq!(layout.workspaces().count(), 4);
        assert!(drawer_window_ids(&layout).is_empty());
        assert_eq!(workspace_of(&layout, 3), Some(("output1".to_owned(), 0)));
    }
}

fn drawer_window_widths(layout: &Layout<TestWindow>) -> Vec<i32> {
    layout.drawer().windows().map(|win| win.size().w).collect()
}

fn update_drawer_config(layout: &mut Layout<TestWindow>, f: impl FnOnce(&mut niri_config::Drawer)) {
    let mut options = Options::clone(&layout.options);
    f(&mut options.drawer);
    layout.update_options(options);
    layout.verify_invariants();
}

#[test]
fn default_column_width_is_a_proportion_of_the_drawer_width() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: false,
            width: 0.5,
            focus_on_open: false,
            default_column_width: Some(PresetSize::Proportion(0.5)),
        },
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
        Op::Communicate(1),
    ]);

    // The Drawer is 640 wide, and two half-width columns fit in it with 16 px gaps around them:
    // (640 - 3 * 16) / 2. Half of the 1280 px output would be 600.
    assert_eq!(drawer_window_widths(&layout), [296]);
}

#[test]
fn fixed_default_column_width() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: false,
            width: 0.5,
            focus_on_open: false,
            default_column_width: Some(PresetSize::Fixed(300)),
        },
        add_window(1),
        Op::MoveWindowToDrawer { id: None },
        Op::Communicate(1),
    ]);

    assert_eq!(drawer_window_widths(&layout), [300]);
}

#[test]
fn window_keeps_its_width_without_a_default_column_width() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: false,
            width: 0.5,
            focus_on_open: false,
            default_column_width: None,
        },
        add_window(1),
        Op::SetColumnWidth(SizeChange::SetFixed(200)),
        Op::Communicate(1),
        Op::MoveWindowToDrawer { id: None },
        Op::Communicate(1),
    ]);

    assert_eq!(drawer_window_widths(&layout), [200]);
}

#[test]
fn config_change_applies_default_column_width_to_new_drawer_windows() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::Communicate(1),
    ]);
    assert_eq!(drawer_window_widths(&layout), [395]);

    check_ops_on_layout(
        &mut layout,
        [
            Op::UpdateDrawerConfig {
                left: false,
                width: 1. / 3.,
                focus_on_open: false,
                default_column_width: Some(PresetSize::Fixed(100)),
            },
            Op::MoveWindowToDrawer { id: Some(2) },
            Op::Communicate(1),
            Op::Communicate(2),
        ],
    );

    // The window that was in the Drawer keeps its width.
    assert_eq!(drawer_window_widths(&layout), [395, 100]);
}

#[test]
fn window_that_opens_in_the_drawer_gets_the_default_column_width() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: false,
            width: 0.5,
            focus_on_open: false,
            default_column_width: Some(PresetSize::Proportion(0.5)),
        },
        add_window_to_drawer(1),
    ]);

    // (640 - 3 * 16) / 2, as for a window that is moved in.
    let widths: Vec<i32> = layout
        .drawer()
        .windows()
        .map(|win| win.requested_size().unwrap().w)
        .collect();
    assert_eq!(widths, [296]);
}

#[test]
fn panel_is_opaque_with_no_effect_by_default() {
    let layout = check_ops([Op::AddOutput(1), Op::OpenDrawer]);

    let panel = layout.drawer().panel();
    assert_eq!(panel.color, Color::from_array_unpremul([0.2, 0.2, 0.2, 1.]));
    assert_eq!(panel.alpha, 1.);
    assert_eq!(panel.background_effect, None);
}

#[test]
fn panel_color_and_opacity_come_from_config() {
    let mut layout = check_ops([Op::AddOutput(1), Op::OpenDrawer]);

    update_drawer_config(&mut layout, |drawer| {
        drawer.background_color = Color::from_array_unpremul([0.1, 0.3, 0.5, 1.]);
        drawer.opacity = 0.75;
    });

    let panel = layout.drawer().panel();
    assert_eq!(panel.color, Color::from_array_unpremul([0.1, 0.3, 0.5, 1.]));
    assert_eq!(panel.alpha, 0.75);
}

#[test]
fn panel_opacity_is_limited_to_the_range_from_0_to_1() {
    let mut layout = check_ops([Op::AddOutput(1), Op::OpenDrawer]);

    update_drawer_config(&mut layout, |drawer| drawer.opacity = 3.);
    assert_eq!(layout.drawer().panel().alpha, 1.);

    update_drawer_config(&mut layout, |drawer| drawer.opacity = -1.);
    assert_eq!(layout.drawer().panel().alpha, 0.);
}

#[test]
fn translucent_panel_draws_the_configured_background_effect() {
    let mut layout = check_ops([Op::AddOutput(1), Op::OpenDrawer]);
    let effect = BackgroundEffect {
        xray: Some(false),
        blur: Some(true),
        ..Default::default()
    };

    update_drawer_config(&mut layout, |drawer| {
        drawer.opacity = 0.5;
        drawer.background_effect = effect;
    });
    assert_eq!(layout.drawer().panel().background_effect, Some(effect));

    // A translucent color lets the effect show as well as a lowered opacity does.
    update_drawer_config(&mut layout, |drawer| {
        drawer.opacity = 1.;
        drawer.background_color = Color::from_array_unpremul([0.2, 0.2, 0.2, 0.5]);
    });
    assert_eq!(layout.drawer().panel().background_effect, Some(effect));
}

#[test]
fn opaque_panel_draws_no_background_effect() {
    let mut layout = check_ops([Op::AddOutput(1), Op::OpenDrawer]);

    update_drawer_config(&mut layout, |drawer| {
        drawer.background_effect = BackgroundEffect {
            blur: Some(true),
            ..Default::default()
        };
    });

    assert_eq!(layout.drawer().panel().background_effect, None);
}

#[test]
fn translucent_panel_without_effects_draws_no_background_effect() {
    let mut layout = check_ops([Op::AddOutput(1), Op::OpenDrawer]);

    update_drawer_config(&mut layout, |drawer| drawer.opacity = 0.5);

    assert_eq!(layout.drawer().panel().background_effect, None);
}

#[test]
fn set_column_width_proportion_is_of_the_drawer_width() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::UpdateDrawerConfig {
            left: false,
            width: 0.5,
            focus_on_open: false,
            default_column_width: Some(PresetSize::Proportion(1.)),
        },
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FocusDrawerToggle,
        Op::SetColumnWidth(SizeChange::SetProportion(50.)),
        Op::Communicate(1),
    ]);

    assert!(layout.drawer_has_focus());
    // (640 - 3 * 16) / 2. Half of the 1280 px output would be 600.
    assert_eq!(drawer_window_widths(&layout), [296]);
}

fn add_dialog(id: usize, parent_id: usize) -> Op {
    Op::AddWindowNextTo {
        params: TestWindowParams {
            parent_id: Some(parent_id),
            is_floating: true,
            ..TestWindowParams::new(id)
        },
        next_to_id: parent_id,
    }
}

fn drawer_floating_ids(layout: &Layout<TestWindow>) -> Vec<usize> {
    let floating = layout.drawer().space().floating();
    floating.tiles().map(|tile| *tile.window().id()).collect()
}

#[test]
fn dialog_of_drawer_window_floats_in_the_drawer_centered_on_its_parent() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window_to_drawer(1),
        Op::Communicate(1),
        Op::CompleteAnimations,
        add_dialog(2, 1),
        Op::Communicate(2),
        Op::CompleteAnimations,
    ]);

    assert_eq!(drawer_window_ids(&layout), [1, 2]);
    assert_eq!(workspace_window_ids(&layout), [] as [usize; 0]);
    assert_eq!(drawer_columns(&layout), [[1]]);
    assert_eq!(drawer_floating_ids(&layout), [2]);

    // The Drawer is 427 wide and 720 tall. Its window is 395 by 688, one 16 px gap inside it, so
    // the center of the window is at (213.5, 360) in the Drawer. The dialog is 100 by 200, and
    // its position is rounded to physical pixels.
    let (_, pos) = layout
        .drawer()
        .space()
        .floating()
        .tiles_with_render_positions()
        .next()
        .unwrap();
    assert_eq!(pos, Point::from((164., 260.)));
}

#[test]
fn dialog_of_focused_drawer_window_takes_focus() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert_eq!(focused_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [add_dialog(5, 2)]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(5));
}

#[test]
fn dialog_of_unfocused_drawer_window_takes_no_focus() {
    // The Drawer has focus, and the parent is not its active window.
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle, add_dialog(5, 1)]);
    assert_eq!(drawer_floating_ids(&layout), [5]);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));

    // The workspace has focus: the dialog becomes the Drawer's active window, and focus stays on
    // the workspace.
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(&mut layout, [Op::OpenDrawer, add_dialog(5, 2)]);
    assert_eq!(drawer_floating_ids(&layout), [5]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(4));
    assert_eq!(
        layout.drawer().active_window().map(|win| *win.id()),
        Some(5)
    );
}

#[test]
fn closing_a_drawer_dialog_returns_focus_to_its_parent() {
    let mut layout = two_in_drawer_two_on_workspace();
    check_ops_on_layout(
        &mut layout,
        [Op::FocusDrawerToggle, add_dialog(5, 2), Op::CloseWindow(5)],
    );

    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
    assert_eq!(drawer_floating_ids(&layout), [] as [usize; 0]);
}

#[test]
fn drawer_dialog_is_shown_and_hidden_with_the_drawer() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::SetColumnWidth(SizeChange::SetProportion(100.)),
        add_window_to_drawer(2),
        Op::OpenDrawer,
        Op::Communicate(1),
        Op::Communicate(2),
        Op::CompleteAnimations,
        add_dialog(3, 2),
        Op::Communicate(3),
        Op::CompleteAnimations,
    ]);
    let output = output(&layout, 1);
    let hit = |layout: &Layout<TestWindow>, pos| {
        layout
            .window_under(&output, pos)
            .map(|(win, _hit)| *win.id())
    };

    // The Drawer starts at x = 853, and the dialog covers (164, 260) to (264, 460) in it.
    let over_dialog = Point::from((1066., 360.));
    let beside_dialog = Point::from((1000., 360.));

    assert_eq!(output_window_ids(&layout, 1), [1, 2, 3]);
    assert_eq!(hit(&layout, over_dialog), Some(3));
    assert_eq!(hit(&layout, beside_dialog), Some(2));

    check_ops_on_layout(&mut layout, [Op::CloseDrawer, Op::CompleteAnimations]);
    assert_eq!(output_window_ids(&layout, 1), [1]);
    assert_eq!(hit(&layout, over_dialog), Some(1));

    check_ops_on_layout(&mut layout, [Op::OpenDrawer, Op::CompleteAnimations]);
    assert_eq!(output_window_ids(&layout, 1), [1, 2, 3]);
    assert_eq!(hit(&layout, over_dialog), Some(3));
}

#[test]
fn tiled_child_of_drawer_window_opens_as_the_next_drawer_column() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(9),
        add_window_to_drawer(1),
        add_window_to_drawer(2),
        Op::FocusDrawerToggle,
        Op::FocusColumnLeft,
        Op::AddWindowNextTo {
            params: TestWindowParams {
                parent_id: Some(1),
                ..TestWindowParams::new(3)
            },
            next_to_id: 1,
        },
    ]);

    assert_eq!(drawer_columns(&layout), [[1], [3], [2]]);
    assert_eq!(workspace_window_ids(&layout), [9]);
    assert_eq!(drawer_floating_ids(&layout), [] as [usize; 0]);
}

#[test]
fn drawer_dialog_works_without_outputs() {
    let layout = check_ops([add_window_to_drawer(1), add_dialog(2, 1), Op::AddOutput(1)]);

    assert_eq!(drawer_columns(&layout), [[1]]);
    assert_eq!(drawer_floating_ids(&layout), [2]);
}

#[test]
fn window_moves_by_id_take_a_drawer_window_out_without_focus() {
    let moves = [
        (
            Op::MoveWindowToWorkspace {
                window_id: Some(1),
                workspace_idx: 1,
            },
            ("output1", 1),
        ),
        (
            Op::MoveWindowToOutput {
                window_id: Some(1),
                output_id: 2,
                target_ws_idx: None,
            },
            ("output2", 0),
        ),
    ];

    for (op, (output, workspace_idx)) in moves {
        let mut layout = focused_drawer_and_two_outputs();

        check_ops_on_layout(&mut layout, [op]);

        // Window 1 was not the focused one, so focus stays where it was.
        assert_eq!(drawer_window_ids(&layout), [2]);
        assert_eq!(
            workspace_of(&layout, 1),
            Some((output.to_owned(), workspace_idx))
        );
        assert!(layout.drawer_has_focus());
        assert_eq!(focused_id(&layout), Some(2));
        assert_eq!(layout.active_output().unwrap().name(), "output1");
    }
}
