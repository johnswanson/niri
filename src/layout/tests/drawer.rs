use niri_config::DrawerEdge;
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
fn activating_a_drawer_window_leaves_focus_on_the_workspace() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::OpenDrawer,
        Op::FocusWindow(1),
    ]);

    assert_eq!(layout.focus().map(|win| *win.id()), Some(2));
}

#[test]
fn navigation_binds_do_not_reach_the_drawer() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::MoveWindowToDrawer { id: Some(2) },
        Op::OpenDrawer,
        Op::FocusColumnLeft,
        Op::FocusColumnRight,
        Op::MoveColumnLeft { focus: true },
    ]);

    // Window 2 went in last, so it is the Drawer's active window, and it stays so.
    assert_eq!(drawer_window_ids(&layout), [1, 2]);
    assert_eq!(
        layout.drawer().active_window().map(|win| *win.id()),
        Some(2)
    );
    assert_eq!(layout.focus().map(|win| *win.id()), Some(3));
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
