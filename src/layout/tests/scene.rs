use approx::assert_abs_diff_eq;
use glam::Vec3;
use niri_config::animations::{Curve, EasingParams, Kind, SpringParams};

use super::*;
use crate::scene::path::{Camera, CameraError};
use crate::scene::reader::Viewpoint;

const LINEAR: Kind = Kind::Easing(EasingParams {
    duration_ms: 1000,
    curve: Curve::Linear,
});

/// Options with `count` Viewpoints, and a workspace switch that takes one second at a constant
/// speed.
fn options_with_viewpoints(count: usize) -> Options {
    let mut options = Options {
        scene_viewpoints: Some(ViewpointNames {
            list: test_scene_viewpoints(count),
            own: Vec::new(),
        }),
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

/// Options with `count` Viewpoints in the list, and an own Viewpoint `own1` for the workspace
/// `ws1`, and so on for each of `ws_names`.
fn options_with_own_viewpoints(count: usize, ws_names: &[usize]) -> Options {
    let mut options = options_with_viewpoints(count);
    options.scene_viewpoints.as_mut().unwrap().own = test_workspace_viewpoints(ws_names);
    options
}

/// A Scene's Viewpoints with the given names in a row along the X axis: the first at x = 0, the
/// second at x = 10, and so on.
fn viewpoints_in_a_row(names: &[&str]) -> Vec<Viewpoint> {
    let viewpoint = |(idx, name): (usize, &&str)| Viewpoint {
        name: name.to_string(),
        position: glam::Vec3::new(idx as f32 * 10., 0., 0.),
        direction: glam::Vec3::NEG_Z,
        fov_y: 1.,
    };
    names.iter().enumerate().map(viewpoint).collect()
}

/// The X coordinate of the camera of the active output at `place`.
fn camera_x(layout: &mut Layout<TestWindow>, viewpoints: &[Viewpoint], place: f64) -> f32 {
    // A gesture from the workspace before the place puts the camera at the place.
    let ops = [
        Op::FocusWorkspace(place as usize),
        Op::CompleteAnimations,
        Op::WorkspaceSwitchGestureBegin {
            output_idx: 1,
            is_touchpad: true,
        },
        Op::WorkspaceSwitchGestureUpdate {
            delta: place.fract() * 300.,
            timestamp: Duration::from_millis(10),
            is_touchpad: true,
        },
    ];
    check_ops_on_layout(layout, ops);
    let mon = layout.active_monitor_ref().unwrap();
    assert_abs_diff_eq!(mon.camera_place(), place, epsilon = 1e-6);
    mon.scene_camera(viewpoints).unwrap().position.x
}

#[test]
fn named_workspace_looks_from_its_own_viewpoint() {
    // Positions: ws4, ws3, ws2, ws1, the empty workspace.
    let layout = set_up_five_positions(options_with_own_viewpoints(3, &[2, 4]));

    assert_eq!(
        viewpoints(&layout),
        [
            Some("own4"),
            Some("viewpoint1"),
            Some("own2"),
            Some("viewpoint0"),
            Some("viewpoint1"),
        ],
    );
}

#[test]
fn own_viewpoint_follows_its_workspace_to_another_position() {
    let mut layout = set_up_five_positions(options_with_own_viewpoints(3, &[2]));

    // Positions: ws4, ws2, ws3, ws1, the empty workspace.
    check_ops_on_layout(&mut layout, [Op::FocusWorkspace(2), Op::MoveWorkspaceUp]);

    assert_eq!(
        viewpoints(&layout),
        [
            Some("viewpoint0"),
            Some("own2"),
            Some("viewpoint2"),
            Some("viewpoint0"),
            Some("viewpoint1"),
        ],
    );
}

#[test]
fn own_viewpoint_follows_its_workspace_to_another_output() {
    let ops = [
        Op::AddOutput(1),
        Op::AddOutput(2),
        Op::FocusOutput(1),
        add_named_workspace(1),
        Op::FocusWorkspace(0),
        Op::MoveWorkspaceToOutput(2),
    ];
    let layout = check_ops_with_options(options_with_own_viewpoints(3, &[1]), ops);

    assert_eq!(viewpoint_of(&layout, 1), Some("own1"));
    let (mon, _, _) = layout
        .workspaces()
        .find(|(_, _, ws)| ws.name().is_some())
        .unwrap();
    assert_eq!(mon.unwrap().output_name(), "output2");
}

#[test]
fn own_viewpoint_belongs_to_the_name() {
    // Positions: ws4, ws3, ws2, ws1, the empty workspace.
    let mut layout = set_up_five_positions(options_with_own_viewpoints(3, &[5]));
    assert_eq!(viewpoint_of(&layout, 2), Some("viewpoint2"));

    // The workspace `ws2` takes the name `ws5`, in other letter case than the config has.
    let ws2 = Some(WorkspaceReference::Name("ws2".to_owned()));
    layout.set_workspace_name("WS5".to_owned(), ws2);
    layout.verify_invariants();
    let mon = layout.active_monitor_ref().unwrap();
    assert_eq!(mon.viewpoint_at(2), Some("own5"));

    layout.unset_workspace_name(Some(WorkspaceReference::Name("ws5".to_owned())));
    layout.verify_invariants();
    assert!(!viewpoints(&layout).contains(&Some("own5")));
}

#[test]
fn positions_outside_the_workspaces_keep_the_viewpoints_of_the_list() {
    // The first and the last named workspace, ws4 and ws1, have their own Viewpoints.
    let layout = set_up_five_positions(options_with_own_viewpoints(3, &[1, 4]));
    let mon = layout.active_monitor_ref().unwrap();

    assert_eq!(mon.viewpoint_at(0), Some("own4"));
    assert_eq!(mon.viewpoint_at(3), Some("own1"));
    assert_eq!(mon.viewpoint_at(-1), Some("viewpoint2"));
    assert_eq!(mon.viewpoint_at(-3), Some("viewpoint0"));
    assert_eq!(mon.viewpoint_at(5), Some("viewpoint2"));
    assert_eq!(mon.viewpoint_at(6), Some("viewpoint0"));
}

#[test]
fn own_viewpoint_without_a_list_leaves_the_other_positions_without_a_name() {
    let layout = set_up_five_positions(options_with_own_viewpoints(0, &[2]));

    assert_eq!(viewpoints(&layout), [None, None, Some("own2"), None, None]);
}

#[test]
fn a_changed_own_viewpoint_reaches_its_workspace() {
    let mut layout = set_up_five_positions(options_with_own_viewpoints(3, &[2]));

    let ops = [Op::SetWorkspaceViewpoints { ws_names: vec![3] }];
    check_ops_on_layout(&mut layout, ops);

    assert_eq!(viewpoint_of(&layout, 2), Some("viewpoint2"));
    assert_eq!(viewpoint_of(&layout, 3), Some("own3"));
}

#[test]
fn the_camera_path_passes_through_an_own_viewpoint_at_its_workspaces_position() {
    // Positions: ws4, ws3, ws2, ws1, the empty workspace. The Viewpoints of the list stand at
    // x = 0, 10 and 20, and that of ws2 at x = 40.
    let mut layout = set_up_five_positions(options_with_own_viewpoints(3, &[2]));
    let names = ["viewpoint0", "viewpoint1", "viewpoint2", "spare", "own2"];
    let scene = viewpoints_in_a_row(&names);

    assert_eq!(camera_x(&mut layout, &scene, 1.), 10.);
    assert_eq!(camera_x(&mut layout, &scene, 2.), 40.);
    assert_eq!(camera_x(&mut layout, &scene, 3.), 0.);

    // Half-way to ws2 and half-way from it, the camera is between the own Viewpoint and the
    // neighbor's. With the list's Viewpoint at the third position it would be near x = 17 and
    // near x = 10.
    let x = camera_x(&mut layout, &scene, 1.5);
    assert!(22. < x && x < 38., "{x}");
    let x = camera_x(&mut layout, &scene, 2.5);
    assert!(15. < x && x < 30., "{x}");
}

#[test]
fn the_camera_path_past_the_last_named_workspace_runs_on_through_the_list() {
    // ws1 at position 3 has the Viewpoint at x = 30. Position 4, the empty workspace, takes
    // `viewpoint1` at x = 10.
    let mut layout = set_up_five_positions(options_with_own_viewpoints(3, &[1]));
    let scene = viewpoints_in_a_row(&["viewpoint0", "viewpoint1", "viewpoint2", "own1"]);

    assert_eq!(camera_x(&mut layout, &scene, 3.), 30.);
    assert_eq!(camera_x(&mut layout, &scene, 4.), 10.);
}

#[test]
fn own_viewpoint_name_that_the_scene_does_not_contain_gives_no_camera() {
    // The workspace `ws5` does not exist, and still its own name counts.
    let layout = set_up_five_positions(options_with_own_viewpoints(3, &[5]));
    let mon = layout.active_monitor_ref().unwrap();

    let scene = viewpoints_in_a_row(&["viewpoint0", "viewpoint1", "viewpoint2"]);
    assert_eq!(
        mon.scene_camera(&scene),
        Err(CameraError::UnknownViewpoint("own5".to_owned())),
    );

    let scene = viewpoints_in_a_row(&["viewpoint0", "viewpoint1", "viewpoint2", "own5"]);
    assert!(mon.scene_camera(&scene).is_ok());
}

/// One output with a window on each of its first two workspaces, the second one active, and the
/// empty workspace after them.
fn set_up_on_second_workspace(options: Options) -> Layout<TestWindow> {
    let ops = [
        Op::AddOutput(1),
        add_window(1),
        Op::FocusWorkspaceDown,
        add_window(2),
        Op::CompleteAnimations,
    ];
    let layout = check_ops_with_options(options, ops);
    assert_eq!(camera_place(&layout, 1), 1.);
    layout
}

#[test]
fn the_camera_travels_when_a_workspace_above_is_removed() {
    let mut layout = set_up_on_second_workspace(options_with_viewpoints(3));

    // The first workspace becomes empty, and niri removes it: the active workspace is now at
    // position 0.
    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        0
    );

    // The camera is still at the place where it was.
    assert_eq!(camera_place(&layout, 1), 1.);

    advance(&mut layout, 250);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.75, epsilon = 1e-6);

    advance(&mut layout, 750);
    assert_eq!(camera_place(&layout, 1), 0.);
}

/// Asserts that the camera of output 1 is at `from` now, half way after half the time of a
/// workspace switch, and at `to` when the time is over.
#[track_caller]
fn assert_travels(layout: &mut Layout<TestWindow>, output_id: usize, from: f64, to: f64) {
    assert_abs_diff_eq!(camera_place(layout, output_id), from, epsilon = 1e-6);

    advance(layout, 500);
    let half_way = (from + to) / 2.;
    assert_abs_diff_eq!(camera_place(layout, output_id), half_way, epsilon = 1e-6);

    advance(layout, 500);
    assert_eq!(camera_place(layout, output_id), to);
}

/// Asserts that the camera of the output goes from `from` to `to` within the time of a
/// workspace switch, never backwards, and never faster than two positions in that time.
#[track_caller]
fn assert_goes_without_a_cut(
    layout: &mut Layout<TestWindow>,
    output_id: usize,
    from: f64,
    to: f64,
) {
    let mut places = vec![camera_place(layout, output_id)];
    assert_abs_diff_eq!(places[0], from, epsilon = 1e-6);

    for _ in 0..20 {
        advance(layout, 50);
        places.push(camera_place(layout, output_id));
    }
    let steps = places.windows(2).map(|pair| pair[1] - pair[0]);
    let direction = (to - from).signum();
    assert!(
        steps.clone().all(|step| -1e-9 < step * direction),
        "{places:?}"
    );
    assert!(
        steps.clone().all(|step| step.abs() < 0.1 + 1e-9),
        "{places:?}"
    );
    assert_eq!(camera_place(layout, output_id), to);
}

#[test]
fn the_camera_travels_back_when_the_empty_workspace_that_the_user_left_is_removed() {
    let ops = [
        Op::AddOutput(1),
        add_window(1),
        Op::FocusWorkspaceDown,
        add_window(2),
        Op::FocusWorkspaceDown,
        add_window(3),
        Op::FocusWorkspaceUp,
        Op::CompleteAnimations,
        // The second workspace is active, and now it is empty.
        Op::CloseWindow(2),
        Op::FocusWorkspaceDown,
    ];
    let mut layout = check_ops_with_options(options_with_viewpoints(3), ops);

    // The switch ends, and niri removes the empty workspace: the active one is at position 1.
    advance(&mut layout, 1000);
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        1
    );

    assert_travels(&mut layout, 1, 2., 1.);
}

#[test]
fn the_camera_travels_when_a_workspace_is_inserted_above() {
    let mut layout = set_up_on_second_workspace(options_with_viewpoints(3));

    // A new named workspace goes to position 0.
    check_ops_on_layout(&mut layout, [add_named_workspace(1)]);
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        2
    );

    assert_travels(&mut layout, 1, 1., 2.);
}

#[test]
fn the_camera_travels_when_the_active_workspace_moves_down_and_up() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    check_ops_on_layout(&mut layout, [Op::MoveWorkspaceDown]);
    assert_travels(&mut layout, 1, 0., 1.);

    check_ops_on_layout(&mut layout, [Op::MoveWorkspaceUp]);
    assert_travels(&mut layout, 1, 1., 0.);
}

#[test]
fn the_camera_travels_when_the_active_workspace_moves_to_another_position() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    let ops = [Op::MoveWorkspaceToIndex {
        ws_name: None,
        target_idx: 2,
    }];
    check_ops_on_layout(&mut layout, ops);

    assert_travels(&mut layout, 1, 0., 2.);
}

#[test]
fn the_camera_stays_when_the_new_position_has_the_same_viewpoint() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));

    // With three Viewpoints, position 3 has the Viewpoint of position 0.
    let ops = [Op::MoveWorkspaceToIndex {
        ws_name: None,
        target_idx: 3,
    }];
    check_ops_on_layout(&mut layout, ops);

    assert_eq!(camera_place(&layout, 1), 3.);
    assert!(!layout.active_monitor_ref().unwrap().is_camera_travelling());
}

#[test]
fn the_camera_travels_to_a_position_three_away_when_the_scene_file_orders_the_viewpoints() {
    // Without a list, niri does not know how many Viewpoints the file has, so it cannot tell
    // that two positions have the same one.
    let mut layout = set_up_five_positions(options_with_viewpoints(0));

    let ops = [Op::MoveWorkspaceToIndex {
        ws_name: None,
        target_idx: 3,
    }];
    check_ops_on_layout(&mut layout, ops);

    assert_travels(&mut layout, 1, 0., 3.);
}

#[test]
fn the_camera_cuts_when_the_workspace_switch_animation_is_off() {
    let mut options = options_with_viewpoints(3);
    options.animations.workspace_switch.0.off = true;
    let mut layout = set_up_on_second_workspace(options);

    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);

    assert_eq!(camera_place(&layout, 1), 0.);
}

#[test]
fn the_camera_is_travelling_until_it_arrives() {
    let mut layout = set_up_on_second_workspace(options_with_viewpoints(3));
    check_ops_on_layout(&mut layout, [add_named_workspace(1)]);
    let output = output(&layout, 1);

    advance(&mut layout, 500);
    assert!(layout
        .monitor_for_output(&output)
        .unwrap()
        .is_camera_travelling());
    // Without a Scene the travel shows nothing, so the layout does not ask for frames.
    assert!(!layout.are_animations_ongoing(Some(&output)));

    advance(&mut layout, 500);
    assert!(!layout
        .monitor_for_output(&output)
        .unwrap()
        .is_camera_travelling());
}

#[test]
fn the_travel_of_the_camera_is_not_a_transition_of_the_windows() {
    let mut layout = set_up_on_second_workspace(options_with_viewpoints(3));
    check_ops_on_layout(&mut layout, [add_named_workspace(1)]);

    // niri holds the pointer focus back during a transition, and no window moves here.
    advance(&mut layout, 500);
    let mon = layout.active_monitor_ref().unwrap();
    assert!(!mon.are_transitions_ongoing());
}

#[test]
fn a_position_change_during_a_switch_does_not_cut_the_camera() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceDown]);
    advance(&mut layout, 500);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);

    // A new workspace at position 0 ends the switch at once: the active workspace is at
    // position 2.
    check_ops_on_layout(&mut layout, [add_named_workspace(5)]);
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        2
    );

    assert_travels(&mut layout, 1, 0.5, 2.);
}

#[test]
fn a_workspace_added_above_during_a_switch_does_not_cut_the_camera() {
    let mut options = options_with_viewpoints(3);
    options.layout.empty_workspace_above_first = true;
    let ops = [
        Op::AddOutput(1),
        add_window(1),
        Op::CompleteAnimations,
        // To the empty workspace above the first.
        Op::FocusWorkspaceUp,
    ];
    let mut layout = check_ops_with_options(options, ops);
    advance(&mut layout, 500);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);

    // The window opens on the workspace at position 0, and niri adds an empty workspace above
    // it. The switch goes on, now to position 1.
    check_ops_on_layout(&mut layout, [add_window(2)]);
    let mon = layout.active_monitor_ref().unwrap();
    assert_eq!(mon.active_workspace_idx(), 1);
    assert!(mon.workspace_switch.is_some());

    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);
    assert_goes_without_a_cut(&mut layout, 1, 0.5, 1.);
}

#[test]
fn a_second_position_change_during_the_travel_does_not_cut_the_camera() {
    let mut layout = set_up_on_second_workspace(options_with_viewpoints(3));
    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);
    advance(&mut layout, 500);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);

    check_ops_on_layout(&mut layout, [add_named_workspace(1)]);
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        1
    );

    assert_travels(&mut layout, 1, 0.5, 1.);
}

#[test]
fn a_switch_during_the_travel_continues_from_where_the_camera_is() {
    let mut layout = set_up_on_second_workspace(options_with_viewpoints(3));
    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);
    advance(&mut layout, 500);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);

    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceDown]);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);

    assert_goes_without_a_cut(&mut layout, 1, 0.5, 1.);
}

#[test]
fn a_gesture_during_the_travel_starts_from_where_the_camera_is() {
    let mut layout = set_up_on_second_workspace(options_with_viewpoints(3));
    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);
    advance(&mut layout, 500);

    let ops = [Op::WorkspaceSwitchGestureBegin {
        output_idx: 1,
        is_touchpad: true,
    }];
    check_ops_on_layout(&mut layout, ops);

    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);
}

#[test]
fn the_camera_travels_when_a_workspace_above_the_active_one_moves_below_it() {
    let mut layout = set_up_five_positions(options_with_viewpoints(3));
    check_ops_on_layout(&mut layout, [Op::FocusWorkspace(2), Op::CompleteAnimations]);
    assert_eq!(camera_place(&layout, 1), 2.);

    // The first workspace moves to the fourth position, so the active one moves up.
    let ops = [Op::MoveWorkspaceToIndex {
        ws_name: Some(4),
        target_idx: 3,
    }];
    check_ops_on_layout(&mut layout, ops);
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        1
    );

    assert_travels(&mut layout, 1, 2., 1.);
}

#[test]
fn the_cameras_of_both_outputs_travel_when_a_workspace_moves_between_them() {
    let ops = [
        Op::AddOutput(1),
        Op::AddOutput(2),
        Op::FocusOutput(2),
        add_window(3),
        Op::FocusOutput(1),
        add_window(1),
        Op::FocusWorkspaceDown,
        add_window(2),
        Op::CompleteAnimations,
    ];
    let mut layout = check_ops_with_options(options_with_viewpoints(3), ops);
    assert_eq!(camera_place(&layout, 1), 1.);
    assert_eq!(camera_place(&layout, 2), 0.);

    // The active workspace of output 1 leaves it, and the workspace above becomes active
    // there. On output 2 it goes below the active workspace and becomes active.
    check_ops_on_layout(&mut layout, [Op::MoveWorkspaceToOutput(2)]);

    assert_abs_diff_eq!(camera_place(&layout, 1), 1., epsilon = 1e-6);
    assert_abs_diff_eq!(camera_place(&layout, 2), 0., epsilon = 1e-6);

    advance(&mut layout, 500);
    assert_abs_diff_eq!(camera_place(&layout, 1), 0.5, epsilon = 1e-6);
    assert_abs_diff_eq!(camera_place(&layout, 2), 0.5, epsilon = 1e-6);

    advance(&mut layout, 500);
    assert_eq!(camera_place(&layout, 1), 0.);
    assert_eq!(camera_place(&layout, 2), 1.);
}

/// Eight Viewpoints, each a unit apart and turned a little further: the three of
/// `test_scene_viewpoints(3)`, and the own ones of the workspaces `ws1` to `ws5`.
fn list_and_all_own_viewpoints() -> Vec<Viewpoint> {
    let names = test_scene_viewpoints(3)
        .into_iter()
        .chain((1..=5).map(|ws_name| format!("own{ws_name}")));
    names
        .enumerate()
        .map(|(idx, name)| {
            let angle = idx as f32 * 0.3;
            Viewpoint {
                name,
                position: Vec3::new(idx as f32, 0., 0.),
                direction: Vec3::new(-angle.sin(), 0., -angle.cos()),
                fov_y: 1.,
            }
        })
        .collect()
}

/// The camera of each output, by the name of the output.
fn cameras(layout: &Layout<TestWindow>, viewpoints: &[Viewpoint]) -> Vec<(String, Camera)> {
    layout
        .monitors()
        .map(|mon| {
            (
                mon.output_name().clone(),
                mon.scene_camera(viewpoints).unwrap(),
            )
        })
        .collect()
}

/// Whether the operation may move the camera at once: time passes, a finger moves, or the
/// operation is none of the kind that this test is about.
fn may_move_the_camera(op: &Op) -> bool {
    matches!(
        op,
        Op::AdvanceAnimations { .. }
            | Op::CompleteAnimations
            | Op::InteractiveMoveHoldAtDrawerEdge { .. }
            | Op::WorkspaceSwitchGestureUpdate { .. }
            | Op::WorkspaceSwitchGestureEnd { .. }
            // These change the Viewpoint of a position, and the view cuts to it.
            | Op::SetSceneViewpoints { .. }
            | Op::SetWorkspaceViewpoints { .. }
            | Op::SetWorkspaceName { .. }
            | Op::UnsetWorkspaceName { .. }
            | Op::UnnameWorkspace { .. }
    )
}

proptest! {
    #[test]
    fn no_operation_cuts_the_camera(
        ops: Vec<Op>,
        own in prop::collection::vec(1..=5usize, 0..=3),
    ) {
        let viewpoints = list_and_all_own_viewpoints();
        let options = options_with_own_viewpoints(3, &own);
        let mut layout = Layout::with_options(Clock::with_time(Duration::ZERO), options);

        for op in ops {
            let before = cameras(&layout, &viewpoints);
            // The end of a gesture starts its animation without the offset that the gesture had
            // from a switch during drag-and-drop scrolling, which cuts the windows too. Many
            // operations end a gesture.
            let in_gesture = layout
                .monitors()
                .any(|mon| matches!(mon.workspace_switch, Some(WorkspaceSwitch::Gesture(_))));
            let may_move = may_move_the_camera(&op) || in_gesture;
            let shown = format!("{op:?}");
            op.apply(&mut layout);
            if may_move {
                continue;
            }

            let after = cameras(&layout, &viewpoints);
            for (name, camera) in after {
                let Some((_, was)) = before.iter().find(|(n, _)| *n == name) else {
                    continue;
                };
                prop_assert!(
                    camera.position.distance(was.position) < 1e-3
                        && camera.direction.distance(was.direction) < 1e-3,
                    "{shown} cut the camera of {name} from {was:?} to {camera:?}",
                );
            }
        }
    }
}

#[test]
fn the_camera_travels_when_the_active_workspace_returns_to_its_own_output() {
    let ops = [
        Op::AddOutput(1),
        add_window(1),
        Op::AddOutput(2),
        Op::FocusOutput(2),
        add_window(2),
        // The workspace of output 2 goes below the one of output 1.
        Op::RemoveOutput(2),
        Op::FocusWindow(2),
        Op::CompleteAnimations,
    ];
    let mut layout = check_ops_with_options(options_with_viewpoints(3), ops);
    assert_eq!(camera_place(&layout, 1), 1.);

    // The active workspace of output 1 leaves for its own output.
    check_ops_on_layout(&mut layout, [Op::AddOutput(2)]);
    assert_eq!(
        layout
            .monitor_for_output(&output(&layout, 1))
            .unwrap()
            .active_workspace_idx(),
        0
    );

    assert_travels(&mut layout, 1, 1., 0.);
}

#[test]
fn the_camera_travels_when_the_config_adds_or_removes_the_empty_workspace_above_the_first() {
    let ops = [Op::AddOutput(1), add_window(1), Op::CompleteAnimations];
    let mut layout = check_ops_with_options(options_with_viewpoints(3), ops);
    assert_eq!(camera_place(&layout, 1), 0.);

    let mut options = options_with_viewpoints(3);
    options.layout.empty_workspace_above_first = true;
    layout.update_options(options);
    layout.verify_invariants();
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        1
    );

    assert_travels(&mut layout, 1, 0., 1.);

    layout.update_options(options_with_viewpoints(3));
    layout.verify_invariants();
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        0
    );

    assert_travels(&mut layout, 1, 1., 0.);
}

/// The Viewpoints of a Scene for `options_with_own_viewpoints(3, &[1])`: the three of the list
/// at x = 0, 10, and 20, and `own1` at x = 30.
fn list_and_own_viewpoints() -> Vec<Viewpoint> {
    viewpoints_in_a_row(&["viewpoint0", "viewpoint1", "viewpoint2", "own1"])
}

/// One output with the workspaces ws2, ws1, and the empty one, where ws1 has its own Viewpoint,
/// and with the workspace at `active_idx` active.
fn set_up_with_an_own_viewpoint(active_idx: usize) -> Layout<TestWindow> {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
        Op::FocusWorkspace(active_idx),
        Op::CompleteAnimations,
    ];
    check_ops_with_options(options_with_own_viewpoints(3, &[1]), ops)
}

/// The X coordinate of the camera of the active output.
fn active_camera_x(layout: &Layout<TestWindow>) -> f32 {
    let mon = layout.active_monitor_ref().unwrap();
    let camera = mon.scene_camera(&list_and_own_viewpoints()).unwrap();
    camera.position.x
}

#[test]
fn the_camera_stays_when_the_active_workspace_takes_its_own_viewpoint_along() {
    let mut layout = set_up_with_an_own_viewpoint(1);
    assert_eq!(active_camera_x(&layout), 30.);

    // The workspace above moves below, so the active workspace comes to position 0.
    let ops = [Op::MoveWorkspaceToIndex {
        ws_name: Some(2),
        target_idx: 1,
    }];
    check_ops_on_layout(&mut layout, ops);
    let mon = layout.active_monitor_ref().unwrap();
    assert_eq!(mon.active_workspace_idx(), 0);
    assert_eq!(active_camera_x(&layout), 30.);
    assert!(!mon.is_camera_travelling());

    // The active workspace itself moves.
    check_ops_on_layout(&mut layout, [Op::MoveWorkspaceDown]);
    let mon = layout.active_monitor_ref().unwrap();
    assert_eq!(mon.active_workspace_idx(), 1);
    assert_eq!(active_camera_x(&layout), 30.);
    assert!(!mon.is_camera_travelling());
}

#[test]
fn the_camera_does_not_cut_when_an_own_viewpoint_comes_to_its_old_place() {
    let mut layout = set_up_with_an_own_viewpoint(0);
    assert_eq!(active_camera_x(&layout), 0.);

    // The workspace with its own Viewpoint takes position 0, and the active one goes to
    // position 1. The path now has the own Viewpoint where the camera was.
    let ops = [Op::MoveWorkspaceToIndex {
        ws_name: Some(1),
        target_idx: 0,
    }];
    check_ops_on_layout(&mut layout, ops);
    assert_eq!(
        layout.active_monitor_ref().unwrap().active_workspace_idx(),
        1
    );

    // The camera goes straight from the Viewpoint that it had to the one of its new position.
    let mut xs = vec![active_camera_x(&layout)];
    assert_eq!(xs[0], 0.);
    for _ in 0..10 {
        advance(&mut layout, 100);
        xs.push(active_camera_x(&layout));
    }
    assert!(xs.is_sorted(), "{xs:?}");
    assert!(xs.windows(2).all(|pair| pair[1] - pair[0] < 3.), "{xs:?}");
    assert_eq!(active_camera_x(&layout), 10.);
    assert!(!layout.active_monitor_ref().unwrap().is_camera_travelling());
}
