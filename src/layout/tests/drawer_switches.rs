use super::*;

fn add_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn output(layout: &Layout<TestWindow>, output_id: usize) -> Output {
    let name = format!("output{output_id}");
    layout.outputs().find(|o| o.name() == name).unwrap().clone()
}

fn active_output_name(layout: &Layout<TestWindow>) -> Option<String> {
    layout.active_output().map(|output| output.name())
}

fn drawer_output_name(layout: &Layout<TestWindow>) -> Option<String> {
    layout.drawer().output().map(|output| output.name())
}

fn focused_id(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| *win.id())
}

fn output_window_ids(layout: &Layout<TestWindow>, output_id: usize) -> Vec<usize> {
    let output = output(layout, output_id);
    layout
        .windows_for_output(&output)
        .map(|win| *win.id())
        .collect()
}

fn active_workspace_idx(layout: &Layout<TestWindow>, output_id: usize) -> usize {
    let output = output(layout, output_id);
    layout
        .monitor_for_output(&output)
        .unwrap()
        .active_workspace_idx()
}

/// Returns the width that the open Drawer takes from the view of the output's workspaces.
fn view_inset_width(layout: &Layout<TestWindow>, output_id: usize) -> f64 {
    let output = output(layout, output_id);
    let inset = layout.monitor_for_output(&output).unwrap().view_inset();
    inset.left + inset.right
}

/// Ops that set up two 1280 px wide outputs, with output 1 active and the Drawer open.
///
/// Output 1 has window 1 on its first workspace and window 3 on its second, which is the one
/// shown and the one that was shown last before it was the first. Output 2 has window 2 on its
/// first workspace. Window 9 is the only window in the Drawer. The workspace has focus, on
/// window 3.
fn two_outputs_with_open_drawer() -> Vec<Op> {
    vec![
        Op::AddOutput(1),
        Op::AddOutput(2),
        add_window(1),
        add_window(9),
        Op::MoveWindowToDrawer { id: None },
        Op::FocusWorkspaceDown,
        add_window(3),
        Op::FocusOutput(2),
        add_window(2),
        Op::FocusOutput(1),
        Op::OpenDrawer,
        Op::CompleteAnimations,
    ]
}

/// The layout of `two_outputs_with_open_drawer()`, with focus in the Drawer.
fn drawer_focused_on_first_of_two_outputs() -> Layout<TestWindow> {
    let mut layout = check_ops(two_outputs_with_open_drawer());
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);

    assert_eq!(active_output_name(&layout).as_deref(), Some("output1"));
    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output1"));
    assert_eq!(active_workspace_idx(&layout, 1), 1);
    assert_eq!(active_workspace_idx(&layout, 2), 0);
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(9));

    layout
}

/// The layout of `two_outputs_with_open_drawer()`, with focus on the workspace.
fn workspace_focused_on_first_of_two_outputs() -> Layout<TestWindow> {
    let layout = check_ops(two_outputs_with_open_drawer());

    assert_eq!(active_output_name(&layout).as_deref(), Some("output1"));
    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output1"));
    assert!(layout.drawer().is_open());
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(3));

    layout
}

#[test]
fn workspace_switch_behind_the_focused_drawer_leaves_focus_in_it() {
    // Each switch starts on the second workspace of output 1, reached from the first.
    let cases = [
        (Op::FocusWorkspaceUp, 0),
        (Op::FocusWorkspaceDown, 2),
        (Op::FocusWorkspace(0), 0),
        (Op::FocusWorkspace(2), 2),
        // Asking for the workspace that is shown goes back to the one shown before it.
        (Op::FocusWorkspaceAutoBackAndForth(1), 0),
        (Op::FocusWorkspaceAutoBackAndForth(2), 2),
        (Op::FocusWorkspacePrevious, 0),
        // Window 9 is alone in its column, so these two have no window to go to.
        (Op::FocusWindowOrWorkspaceUp, 0),
        (Op::FocusWindowOrWorkspaceDown, 2),
    ];

    for (op, expected_idx) in cases {
        let mut layout = drawer_focused_on_first_of_two_outputs();
        let case = format!("{op:?}");

        check_ops_on_layout(&mut layout, [op, Op::CompleteAnimations]);

        assert_eq!(active_workspace_idx(&layout, 1), expected_idx, "{case}");
        assert_eq!(active_workspace_idx(&layout, 2), 0, "{case}");
        assert!(layout.drawer_has_focus(), "{case}");
        assert_eq!(focused_id(&layout), Some(9), "{case}");
        assert!(layout.drawer().is_open(), "{case}");
        assert_eq!(
            active_output_name(&layout).as_deref(),
            Some("output1"),
            "{case}"
        );
        assert_eq!(
            drawer_output_name(&layout).as_deref(),
            Some("output1"),
            "{case}"
        );
    }
}

#[test]
fn workspace_switch_behind_the_focused_drawer_shows_the_windows_of_the_new_workspace() {
    let mut layout = drawer_focused_on_first_of_two_outputs();
    assert_eq!(
        layout
            .active_workspace()
            .unwrap()
            .active_window()
            .map(|w| *w.id()),
        Some(3)
    );

    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceUp, Op::CompleteAnimations]);

    // Window 1 is what the workspace would focus, and the Drawer's window keeps the focus.
    assert_eq!(
        layout
            .active_workspace()
            .unwrap()
            .active_window()
            .map(|w| *w.id()),
        Some(1)
    );
    assert_eq!(focused_id(&layout), Some(9));

    // Leaving the Drawer lands on the workspace that the switch went to.
    check_ops_on_layout(&mut layout, [Op::FocusDrawerToggle]);
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn output_switch_with_the_drawer_in_focus_moves_the_drawer_and_leaves_focus_in_it() {
    let cases = [
        Op::FocusOutput(2),
        // Window 9 is alone in the Drawer, so these four have no window or column to go to.
        Op::FocusWindowOrMonitorUp(2),
        Op::FocusWindowOrMonitorDown(2),
        Op::FocusColumnOrMonitorLeft(2),
        Op::FocusColumnOrMonitorRight(2),
    ];

    for op in cases {
        let mut layout = drawer_focused_on_first_of_two_outputs();
        let case = format!("{op:?}");
        assert_eq!(output_window_ids(&layout, 1), [1, 3, 9], "{case}");
        assert_eq!(output_window_ids(&layout, 2), [2], "{case}");

        check_ops_on_layout(&mut layout, [op, Op::CompleteAnimations]);

        assert_eq!(
            active_output_name(&layout).as_deref(),
            Some("output2"),
            "{case}"
        );
        assert_eq!(
            drawer_output_name(&layout).as_deref(),
            Some("output2"),
            "{case}"
        );
        assert!(layout.drawer().is_open(), "{case}");
        assert!(layout.drawer_has_focus(), "{case}");
        assert_eq!(focused_id(&layout), Some(9), "{case}");

        // The Drawer's window is drawn on the new output and no longer on the old one.
        assert_eq!(output_window_ids(&layout, 1), [1, 3], "{case}");
        assert_eq!(output_window_ids(&layout, 2), [2, 9], "{case}");

        // Neither output changed the workspace that it shows.
        assert_eq!(active_workspace_idx(&layout, 1), 1, "{case}");
        assert_eq!(active_workspace_idx(&layout, 2), 0, "{case}");
    }
}

#[test]
fn focus_column_or_output_moves_inside_the_drawer_before_it_switches_output() {
    let mut layout = drawer_focused_on_first_of_two_outputs();
    // A second Drawer column, to the right of window 9.
    check_ops_on_layout(
        &mut layout,
        [Op::AddWindowToDrawer {
            params: TestWindowParams::new(8),
        }],
    );
    check_ops_on_layout(&mut layout, [Op::FocusColumnLast]);
    assert_eq!(focused_id(&layout), Some(8));

    check_ops_on_layout(&mut layout, [Op::FocusColumnOrMonitorLeft(2)]);
    assert_eq!(focused_id(&layout), Some(9));
    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output1"));

    check_ops_on_layout(&mut layout, [Op::FocusColumnOrMonitorLeft(2)]);
    assert_eq!(focused_id(&layout), Some(9));
    assert!(layout.drawer_has_focus());
    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output2"));
}

#[test]
fn output_switch_moves_the_view_inset_to_the_workspaces_of_the_new_output() {
    for focus_drawer in [false, true] {
        let mut layout = if focus_drawer {
            drawer_focused_on_first_of_two_outputs()
        } else {
            workspace_focused_on_first_of_two_outputs()
        };

        // The Drawer is a third of the 1280 px wide output.
        assert_eq!(view_inset_width(&layout, 1), 427.);
        assert_eq!(view_inset_width(&layout, 2), 0.);

        check_ops_on_layout(&mut layout, [Op::FocusOutput(2)]);
        assert_eq!(view_inset_width(&layout, 1), 0.);
        assert_eq!(view_inset_width(&layout, 2), 427.);

        // Every workspace of an output has the inset of that output.
        for (mon, _, ws) in layout.workspaces() {
            let expected = if mon.unwrap().output_name() == "output2" {
                427.
            } else {
                0.
            };
            let inset = ws.scrolling().view_inset();
            assert_eq!(inset.left + inset.right, expected);
        }

        check_ops_on_layout(&mut layout, [Op::FocusOutput(1)]);
        assert_eq!(view_inset_width(&layout, 1), 427.);
        assert_eq!(view_inset_width(&layout, 2), 0.);
    }
}

#[test]
fn open_drawer_follows_the_active_output_while_the_workspace_has_focus() {
    // Every op here makes output 2 the active output.
    let cases = [
        (Op::FocusOutput(2), 2),
        // Activating a window on the other output.
        (Op::FocusWindow(2), 2),
        (Op::FocusColumnOrMonitorLeft(2), 2),
        (Op::FocusWindowOrMonitorUp(2), 2),
        // Moving the focused window, the focused column or the shown workspace there.
        (
            Op::MoveWindowToOutput {
                window_id: None,
                output_id: 2,
                target_ws_idx: None,
            },
            3,
        ),
        (
            Op::MoveColumnToOutput {
                output_id: 2,
                target_ws_idx: None,
                activate: true,
            },
            3,
        ),
        (Op::MoveWorkspaceToOutput(2), 3),
    ];

    for (op, expected_focus) in cases {
        let mut layout = workspace_focused_on_first_of_two_outputs();
        let case = format!("{op:?}");

        check_ops_on_layout(&mut layout, [op, Op::CompleteAnimations]);

        assert_eq!(
            active_output_name(&layout).as_deref(),
            Some("output2"),
            "{case}"
        );
        assert_eq!(
            drawer_output_name(&layout).as_deref(),
            Some("output2"),
            "{case}"
        );
        assert!(layout.drawer().is_open(), "{case}");
        assert!(!layout.drawer_has_focus(), "{case}");
        assert_eq!(focused_id(&layout), Some(expected_focus), "{case}");
        assert!(output_window_ids(&layout, 2).contains(&9), "{case}");
        assert!(!output_window_ids(&layout, 1).contains(&9), "{case}");
        assert_eq!(view_inset_width(&layout, 1), 0., "{case}");
        assert_eq!(view_inset_width(&layout, 2), 427., "{case}");
    }
}

#[test]
fn closed_drawer_opens_on_the_output_that_is_active_then() {
    let mut ops = two_outputs_with_open_drawer();
    ops.extend([
        Op::CloseDrawer,
        Op::CompleteAnimations,
        Op::FocusOutput(2),
        Op::FocusDrawerToggle,
        Op::CompleteAnimations,
    ]);
    let layout = check_ops(ops);

    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output2"));
    assert!(layout.drawer_has_focus());
    assert_eq!(output_window_ids(&layout, 1), [1, 3]);
    assert_eq!(output_window_ids(&layout, 2), [2, 9]);
}

/// Ops that set up output 1 of 1280 × 720 logical pixels and output 2 of 640 × 360, with
/// window 9 alone in the open Drawer, in focus, on output 1.
fn drawer_focused_on_the_larger_of_two_outputs() -> Vec<Op> {
    vec![
        Op::AddOutput(1),
        Op::AddScaledOutput {
            id: 2,
            scale: 2.,
            layout_config: None,
        },
        add_window(9),
        Op::MoveWindowToDrawer { id: None },
        Op::FocusDrawerToggle,
        Op::CompleteAnimations,
        Op::Communicate(9),
    ]
}

fn drawer_window_requested_size(layout: &Layout<TestWindow>) -> Option<Size<i32, Logical>> {
    let win = layout.drawer().windows().next().unwrap();
    win.requested_size()
}

#[test]
fn drawer_takes_its_width_from_the_output_it_is_on() {
    let mut layout = check_ops(drawer_focused_on_the_larger_of_two_outputs());

    // One third of 1280 px, in whole physical pixels at scale 1.
    assert_eq!(
        layout.drawer().area(),
        Rectangle::new(Point::from((853., 0.)), Size::from((427., 720.)))
    );
    assert_eq!(view_inset_width(&layout, 1), 427.);
    // The window fills the Drawer, less a 16 px gap on each side.
    assert_eq!(
        drawer_window_requested_size(&layout),
        Some(Size::from((395, 688)))
    );

    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusOutput(2),
            Op::CompleteAnimations,
            Op::Communicate(9),
        ],
    );

    // One third of 640 px, in whole physical pixels at scale 2.
    assert_eq!(
        layout.drawer().area(),
        Rectangle::new(Point::from((426.5, 0.)), Size::from((213.5, 360.)))
    );
    assert_eq!(view_inset_width(&layout, 1), 0.);
    assert_eq!(view_inset_width(&layout, 2), 213.5);
    assert_eq!(
        drawer_window_requested_size(&layout),
        Some(Size::from((181, 328)))
    );
    assert!(layout.drawer_has_focus());

    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusOutput(1),
            Op::CompleteAnimations,
            Op::Communicate(9),
        ],
    );

    assert_eq!(
        layout.drawer().area(),
        Rectangle::new(Point::from((853., 0.)), Size::from((427., 720.)))
    );
    assert_eq!(view_inset_width(&layout, 1), 427.);
    assert_eq!(view_inset_width(&layout, 2), 0.);
    assert_eq!(
        drawer_window_requested_size(&layout),
        Some(Size::from((395, 688)))
    );
}

#[test]
fn drawer_takes_its_width_from_the_output_left_after_its_output_is_removed() {
    let mut layout = check_ops(drawer_focused_on_the_larger_of_two_outputs());

    check_ops_on_layout(
        &mut layout,
        [
            Op::RemoveOutput(1),
            Op::CompleteAnimations,
            Op::Communicate(9),
        ],
    );

    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output2"));
    assert_eq!(
        layout.drawer().area(),
        Rectangle::new(Point::from((426.5, 0.)), Size::from((213.5, 360.)))
    );
    assert_eq!(view_inset_width(&layout, 2), 213.5);
    assert_eq!(
        drawer_window_requested_size(&layout),
        Some(Size::from((181, 328)))
    );
}

#[test]
fn removing_the_output_of_the_drawer_moves_the_drawer_to_the_new_active_output() {
    for focus_drawer in [false, true] {
        let mut layout = if focus_drawer {
            drawer_focused_on_first_of_two_outputs()
        } else {
            workspace_focused_on_first_of_two_outputs()
        };

        check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), Op::CompleteAnimations]);

        assert_eq!(active_output_name(&layout).as_deref(), Some("output2"));
        assert_eq!(drawer_output_name(&layout).as_deref(), Some("output2"));
        assert!(layout.drawer().is_open());
        assert_eq!(layout.drawer_has_focus(), focus_drawer);
        assert_eq!(view_inset_width(&layout, 2), 427.);

        // The Drawer's window is drawn on the output that is left, above the windows of the
        // workspace that this output shows.
        let ids = output_window_ids(&layout, 2);
        assert_eq!(ids.last(), Some(&9));
        if focus_drawer {
            assert_eq!(focused_id(&layout), Some(9));
        } else {
            assert_ne!(focused_id(&layout), Some(9));
        }
    }
}

#[test]
fn removing_another_output_leaves_the_drawer_where_it_is() {
    let mut layout = drawer_focused_on_first_of_two_outputs();

    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2), Op::CompleteAnimations]);

    assert_eq!(active_output_name(&layout).as_deref(), Some("output1"));
    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output1"));
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(9));
    assert_eq!(view_inset_width(&layout, 1), 427.);
    assert_eq!(active_workspace_idx(&layout, 1), 1);
}

#[test]
fn removing_the_last_output_and_adding_one_keeps_the_drawer_open_and_in_focus() {
    let mut layout = drawer_focused_on_first_of_two_outputs();

    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), Op::RemoveOutput(2)]);
    assert_eq!(drawer_output_name(&layout), None);
    assert!(layout.drawer_has_focus());

    check_ops_on_layout(&mut layout, [Op::AddOutput(3), Op::CompleteAnimations]);
    assert_eq!(drawer_output_name(&layout).as_deref(), Some("output3"));
    assert!(layout.drawer().is_open());
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(9));
    assert_eq!(view_inset_width(&layout, 3), 427.);
}
