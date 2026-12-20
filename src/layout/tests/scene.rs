use approx::assert_abs_diff_eq;
use niri_config::animations::{Curve, EasingParams, Kind, SpringParams};

use super::*;

const LINEAR: Kind = Kind::Easing(EasingParams {
    duration_ms: 1000,
    curve: Curve::Linear,
});

/// Options with `count` Viewpoints, and a workspace switch that takes one second at a constant
/// speed.
fn options_with_viewpoints(count: usize) -> Options {
    let mut options = Options {
        scene_viewpoints: test_scene_viewpoints(count),
        ..Default::default()
    };
    options.animations.workspace_switch.0.kind = LINEAR;
    options
}

/// Returns the Viewpoint of each workspace that is on an output, in the order of
/// `Layout::workspaces()`.
fn viewpoints(layout: &Layout<TestWindow>) -> Vec<Option<&str>> {
    layout
        .workspaces()
        .filter_map(|(mon, idx, _)| Some(mon?.viewpoint_at(idx as i64)))
        .collect()
}

fn viewpoint_of(layout: &Layout<TestWindow>, ws_name: usize) -> Option<&str> {
    let name = format!("ws{ws_name}");
    let (mon, idx, _) = layout
        .workspaces()
        .find(|(_, _, ws)| ws.name() == Some(&name))
        .unwrap();
    mon.unwrap().viewpoint_at(idx as i64)
}

/// The place of the camera of the output that `Op::AddOutput(output_id)` added.
fn camera_place(layout: &Layout<TestWindow>, output_id: usize) -> f64 {
    let output = output(layout, output_id);
    layout.monitor_for_output(&output).unwrap().camera_place()
}

fn add_named_workspace(ws_name: usize) -> Op {
    Op::AddNamedWorkspace {
        ws_name,
        output_names: vec![],
        layout_config: None,
    }
}

/// One output with four named workspaces and the empty workspace after them, with the first
/// workspace active.
fn set_up_five_positions(options: Options) -> Layout<TestWindow> {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
        add_named_workspace(3),
        add_named_workspace(4),
        Op::FocusWorkspace(0),
        Op::CompleteAnimations,
    ];
    let layout = check_ops_with_options(options, ops);
    assert_eq!(camera_place(&layout, 1), 0.);
    layout
}

fn advance(layout: &mut Layout<TestWindow>, msec_delta: i32) {
    check_ops_on_layout(layout, [Op::AdvanceAnimations { msec_delta }]);
}

#[test]
fn positions_past_the_end_of_the_list_start_again() {
    let layout = set_up_five_positions(options_with_viewpoints(3));

    assert_eq!(
        viewpoints(&layout),
        [
            Some("viewpoint0"),
            Some("viewpoint1"),
            Some("viewpoint2"),
            Some("viewpoint0"),
            Some("viewpoint1"),
        ],
    );
}

#[test]
fn no_list_means_no_viewpoint_name() {
    let layout = set_up_five_positions(options_with_viewpoints(0));

    assert_eq!(viewpoints(&layout), [None; 5]);
}

#[test]
fn positions_outside_the_workspaces_have_viewpoints_too() {
    let layout = set_up_five_positions(options_with_viewpoints(3));
    let mon = layout.active_monitor_ref().unwrap();

    assert_eq!(mon.viewpoint_at(-1), Some("viewpoint2"));
    assert_eq!(mon.viewpoint_at(5), Some("viewpoint2"));
}

#[test]
fn workspace_that_moves_takes_the_viewpoint_of_its_new_position() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
    ];
    let mut layout = check_ops_with_options(options_with_viewpoints(3), ops);
    // Positions: ws2, ws1, the empty workspace.
    assert_eq!(viewpoint_of(&layout, 2), Some("viewpoint0"));
    assert_eq!(viewpoint_of(&layout, 1), Some("viewpoint1"));

    check_ops_on_layout(&mut layout, [Op::FocusWorkspace(0), Op::MoveWorkspaceDown]);

    assert_eq!(viewpoint_of(&layout, 1), Some("viewpoint0"));
    assert_eq!(viewpoint_of(&layout, 2), Some("viewpoint1"));
}

#[test]
fn each_output_counts_its_positions_from_the_first_viewpoint() {
    let ops = [
        Op::AddOutput(1),
        Op::AddOutput(2),
        Op::AddNamedWorkspace {
            ws_name: 1,
            output_names: vec![2],
            layout_config: None,
        },
    ];
    let layout = check_ops_with_options(options_with_viewpoints(3), ops);

    // The empty workspace of the first output; ws1 and the empty workspace of the second.
    assert_eq!(
        viewpoints(&layout),
        [Some("viewpoint0"), Some("viewpoint0"), Some("viewpoint1"),],
    );
}

#[test]
fn a_changed_list_gives_every_workspace_its_new_viewpoint() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    check_ops_on_layout(&mut layout, [Op::SetSceneViewpoints { count: 1 }]);

    assert_eq!(viewpoints(&layout), [Some("viewpoint0"); 5]);
}

#[test]
fn the_camera_travels_in_step_with_a_workspace_switch() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceDown]);
    assert_eq!(camera_place(&layout, 1), 0.);

    advance(&mut layout, 250);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.25, epsilon = 1e-6);

    advance(&mut layout, 500);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.75, epsilon = 1e-6);

    advance(&mut layout, 250);
    assert_eq!(camera_place(&layout, 1), 1.);
}

#[test]
fn a_switch_across_several_workspaces_passes_through_each_position_in_between() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    check_ops_on_layout(&mut layout, [Op::FocusWorkspace(3)]);

    // A third of the way in time is a third of the way from position 0 to position 3.
    let mut places = Vec::new();
    for _ in 0..6 {
        advance(&mut layout, 1000 / 6);
        places.push(camera_place(&layout, 1));
    }
    assert_abs_diff_eq!(places[1], 1., epsilon = 0.01);
    assert_abs_diff_eq!(places[3], 2., epsilon = 0.01);
    assert!(places.is_sorted(), "{places:?}");

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(camera_place(&layout, 1), 3.);
}

#[test]
fn a_touchpad_gesture_moves_the_camera_finger_for_finger() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    // A finger travel of 300 switches one workspace.
    let ops = [
        Op::WorkspaceSwitchGestureBegin {
            output_idx: 1,
            is_touchpad: true,
        },
        Op::WorkspaceSwitchGestureUpdate {
            delta: 75.,
            timestamp: Duration::from_millis(10),
            is_touchpad: true,
        },
    ];
    check_ops_on_layout(&mut layout, ops);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.25, epsilon = 1e-6);

    // The finger turns back.
    let ops = [Op::WorkspaceSwitchGestureUpdate {
        delta: -30.,
        timestamp: Duration::from_millis(20),
        is_touchpad: true,
    }];
    check_ops_on_layout(&mut layout, ops);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.15, epsilon = 1e-6);
}

#[test]
fn a_gesture_past_the_first_workspace_takes_the_camera_below_position_zero() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    let ops = [
        Op::WorkspaceSwitchGestureBegin {
            output_idx: 1,
            is_touchpad: true,
        },
        Op::WorkspaceSwitchGestureUpdate {
            delta: -60.,
            timestamp: Duration::from_millis(10),
            is_touchpad: true,
        },
    ];
    check_ops_on_layout(&mut layout, ops);

    let place = camera_place(&layout, 1);
    assert!(-0.2 < place && place < 0., "{place}");
}

#[test]
fn a_spring_that_overshoots_makes_the_camera_overshoot() {
    let mut options = options_with_viewpoints(3);
    options.animations.workspace_switch.0.kind = Kind::Spring(SpringParams {
        damping_ratio: 0.3,
        stiffness: 1000,
        epsilon: 0.0001,
    });
    let mut layout = set_up_five_positions(options);

    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceDown]);

    let mut furthest: f64 = 0.;
    for _ in 0..100 {
        advance(&mut layout, 10);
        furthest = furthest.max(camera_place(&layout, 1));
    }
    assert!(furthest > 1.05, "{furthest}");

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(camera_place(&layout, 1), 1.);
}

#[test]
fn each_output_has_its_own_camera() {
    let ops = [
        Op::AddOutput(1),
        Op::AddOutput(2),
        Op::FocusOutput(1),
        add_window(1),
        Op::FocusWorkspaceDown,
    ];
    let mut layout = check_ops_with_options(options_with_viewpoints(3), ops);

    advance(&mut layout, 500);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);
    assert_eq!(camera_place(&layout, 2), 0.);
}

#[test]
fn the_camera_does_not_move_when_scrolling_between_columns() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));
    let ops = [
        add_window(1),
        add_window(2),
        add_window(3),
        Op::CompleteAnimations,
        Op::FocusColumnFirst,
    ];
    check_ops_on_layout(&mut layout, ops);

    // The view scrolls back to the first column.
    for _ in 0..20 {
        advance(&mut layout, 20);
        assert_eq!(camera_place(&layout, 1), 0.);
    }
}
