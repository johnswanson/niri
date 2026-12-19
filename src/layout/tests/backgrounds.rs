use super::*;

fn options_with_images(count: usize) -> Options {
    Options {
        background_images: test_background_images(count),
        ..Default::default()
    }
}

/// Returns the file name of the background image of each workspace, in the order of
/// `Layout::workspaces()`.
fn backgrounds(layout: &Layout<TestWindow>) -> Vec<Option<String>> {
    layout
        .workspaces()
        .map(|(_, _, ws)| {
            let image = ws.background_image()?;
            Some(image.path().file_name()?.to_str()?.to_owned())
        })
        .collect()
}

fn background_of(layout: &Layout<TestWindow>, ws_name: usize) -> Option<String> {
    let name = format!("ws{ws_name}");
    let idx = layout
        .workspaces()
        .position(|(_, _, ws)| ws.name() == Some(&name))
        .unwrap();
    backgrounds(layout).swap_remove(idx)
}

fn names<const N: usize>(names: [&str; N]) -> Vec<Option<String>> {
    names.iter().map(|name| Some(name.to_string())).collect()
}

fn add_named_workspace(ws_name: usize) -> Op {
    Op::AddNamedWorkspace {
        ws_name,
        output_names: vec![],
        layout_config: None,
    }
}

#[test]
fn positions_past_the_end_of_the_list_start_again() {
    // Each named workspace is added at the top, and one empty workspace is always last.
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
        add_named_workspace(3),
        add_named_workspace(4),
    ];
    let layout = check_ops_with_options(options_with_images(3), ops);

    assert_eq!(
        backgrounds(&layout),
        names(["0.png", "1.png", "2.png", "0.png", "1.png"]),
    );
}

#[test]
fn no_images_means_no_background_image() {
    let ops = [Op::AddOutput(1), add_named_workspace(1)];
    let layout = check_ops_with_options(options_with_images(0), ops);

    assert_eq!(backgrounds(&layout), [None, None]);
}

#[test]
fn workspace_that_moves_takes_the_image_of_its_new_position() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
    ];
    let mut layout = check_ops_with_options(options_with_images(3), ops);
    // Positions: ws2, ws1, the empty workspace.
    assert_eq!(background_of(&layout, 2).as_deref(), Some("0.png"));
    assert_eq!(background_of(&layout, 1).as_deref(), Some("1.png"));

    check_ops_on_layout(
        &mut layout,
        [Op::MoveWorkspaceToIndex {
            ws_name: Some(2),
            target_idx: 1,
        }],
    );
    assert_eq!(background_of(&layout, 1).as_deref(), Some("0.png"));
    assert_eq!(background_of(&layout, 2).as_deref(), Some("1.png"));
}

#[test]
fn removed_workspace_moves_the_ones_below_it_up_a_position() {
    let ops = [
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams::new(1),
        },
        Op::FocusWorkspaceDown,
        Op::AddWindow {
            params: TestWindowParams::new(2),
        },
        Op::CompleteAnimations,
    ];
    let mut layout = check_ops_with_options(options_with_images(3), ops);
    // Window 1, window 2, the empty workspace.
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png", "2.png"]));
    let ws_of_window_2 = layout.active_workspace().unwrap().id();

    // Closing window 1 removes its workspace, which is not the active one.
    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png"]));
    assert_eq!(layout.active_workspace().unwrap().id(), ws_of_window_2);
}

#[test]
fn every_output_starts_from_the_first_image() {
    let ops = [
        Op::AddOutput(1),
        Op::AddOutput(2),
        Op::AddNamedWorkspace {
            ws_name: 1,
            output_names: vec![2],
            layout_config: None,
        },
    ];
    let mut layout = check_ops_with_options(options_with_images(2), ops);
    // Output 1 has the empty workspace. Output 2 has ws1 and the empty workspace.
    assert_eq!(backgrounds(&layout), names(["0.png", "0.png", "1.png"]));

    // Moved to output 1, ws1 goes above the empty workspace there.
    check_ops_on_layout(
        &mut layout,
        [Op::MoveWorkspaceToMonitor {
            ws_name: Some(1),
            output_id: 1,
        }],
    );
    assert_eq!(workspace_output_name(&layout, 1), "output1");
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png", "0.png"]));
}

#[test]
fn workspace_without_an_output_has_no_image() {
    let ops = [Op::AddOutput(1), add_named_workspace(1)];
    let mut layout = check_ops_with_options(options_with_images(2), ops);
    assert_eq!(background_of(&layout, 1).as_deref(), Some("0.png"));

    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1)]);
    assert_eq!(background_of(&layout, 1), None);

    check_ops_on_layout(&mut layout, [Op::AddOutput(2)]);
    assert_eq!(background_of(&layout, 1).as_deref(), Some("0.png"));
}

#[test]
fn changed_list_applies_to_existing_workspaces() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
    ];
    let mut layout = check_ops_with_options(options_with_images(3), ops);
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png", "2.png"]));

    check_ops_on_layout(&mut layout, [Op::SetBackgroundImages { count: 1 }]);
    assert_eq!(backgrounds(&layout), names(["0.png", "0.png", "0.png"]));

    check_ops_on_layout(&mut layout, [Op::SetBackgroundImages { count: 0 }]);
    assert_eq!(backgrounds(&layout), [None, None, None]);

    check_ops_on_layout(&mut layout, [Op::SetBackgroundImages { count: 2 }]);
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png", "0.png"]));
}

#[test]
fn layout_config_update_keeps_the_images() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        Op::UpdateConfig {
            layout_config: Box::new(niri_config::LayoutPart {
                gaps: Some(FloatOrInt(100.)),
                ..Default::default()
            }),
        },
    ];
    let layout = check_ops_with_options(options_with_images(2), ops);

    assert_eq!(backgrounds(&layout), names(["0.png", "1.png"]));
}

fn set_own_images<const N: usize>(ws_names: [usize; N]) -> Op {
    Op::SetWorkspaceBackgroundImages {
        ws_names: ws_names.to_vec(),
    }
}

#[test]
fn named_workspace_shows_its_own_image_at_every_position() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
        set_own_images([1]),
    ];
    let mut layout = check_ops_with_options(options_with_images(3), ops);
    // Positions: ws2, ws1, the empty workspace.
    assert_eq!(backgrounds(&layout), names(["0.png", "ws1.png", "2.png"]));

    check_ops_on_layout(
        &mut layout,
        [Op::MoveWorkspaceToIndex {
            ws_name: Some(1),
            target_idx: 0,
        }],
    );
    // Positions: ws1, ws2, the empty workspace.
    assert_eq!(backgrounds(&layout), names(["ws1.png", "1.png", "2.png"]));
}

#[test]
fn named_workspace_shows_its_own_image_without_positional_images() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
        set_own_images([2]),
    ];
    let layout = check_ops_with_options(options_with_images(0), ops);

    assert_eq!(
        backgrounds(&layout),
        [Some("ws2.png".to_owned()), None, None]
    );
}

#[test]
fn named_workspace_keeps_its_own_image_on_another_output() {
    let ops = [
        Op::AddOutput(1),
        Op::AddOutput(2),
        Op::AddNamedWorkspace {
            ws_name: 1,
            output_names: vec![2],
            layout_config: None,
        },
        set_own_images([1]),
    ];
    let mut layout = check_ops_with_options(options_with_images(2), ops);
    assert_eq!(backgrounds(&layout), names(["0.png", "ws1.png", "1.png"]));

    check_ops_on_layout(
        &mut layout,
        [Op::MoveWorkspaceToMonitor {
            ws_name: Some(1),
            output_id: 1,
        }],
    );
    assert_eq!(workspace_output_name(&layout, 1), "output1");
    assert_eq!(backgrounds(&layout), names(["ws1.png", "1.png", "0.png"]));

    // The output goes away, and the workspace moves to the one that is left.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1)]);
    assert_eq!(background_of(&layout, 1).as_deref(), Some("ws1.png"));
}

#[test]
fn named_workspace_without_an_output_has_no_image() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        set_own_images([1]),
    ];
    let mut layout = check_ops_with_options(options_with_images(2), ops);

    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1)]);
    assert_eq!(background_of(&layout, 1), None);

    check_ops_on_layout(&mut layout, [Op::AddOutput(2)]);
    assert_eq!(background_of(&layout, 1).as_deref(), Some("ws1.png"));
}

#[test]
fn workspace_named_at_runtime_takes_the_image_set_for_its_name() {
    let ops = [
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams::new(1),
        },
        set_own_images([5]),
    ];
    let mut layout = check_ops_with_options(options_with_images(2), ops);
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png"]));

    check_ops_on_layout(
        &mut layout,
        [Op::SetWorkspaceName {
            new_ws_name: 5,
            ws_name: None,
        }],
    );
    assert_eq!(backgrounds(&layout), names(["ws5.png", "1.png"]));

    // Without its name, the workspace takes the image for its position again.
    check_ops_on_layout(&mut layout, [Op::UnsetWorkspaceName { ws_name: Some(5) }]);
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png"]));
}

#[test]
fn workspace_unnamed_during_a_switch_takes_the_image_for_its_position() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        set_own_images([1]),
        Op::FocusWorkspaceUp,
        Op::UnnameWorkspace { ws_name: 1 },
    ];
    let layout = check_ops_with_options(options_with_images(2), ops);

    // The workspace is not removed while the switch is in progress.
    assert_eq!(backgrounds(&layout), names(["0.png", "1.png"]));
}

#[test]
fn changed_own_images_apply_to_existing_workspaces() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        add_named_workspace(2),
        set_own_images([1, 2]),
    ];
    let mut layout = check_ops_with_options(options_with_images(1), ops);
    assert_eq!(backgrounds(&layout), names(["ws2.png", "ws1.png", "0.png"]));

    check_ops_on_layout(&mut layout, [set_own_images([2])]);
    assert_eq!(backgrounds(&layout), names(["ws2.png", "0.png", "0.png"]));

    check_ops_on_layout(&mut layout, [set_own_images([])]);
    assert_eq!(backgrounds(&layout), names(["0.png", "0.png", "0.png"]));
}

#[test]
fn layout_config_update_keeps_the_own_images() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        set_own_images([1]),
        Op::UpdateConfig {
            layout_config: Box::new(niri_config::LayoutPart {
                gaps: Some(FloatOrInt(100.)),
                ..Default::default()
            }),
        },
    ];
    let layout = check_ops_with_options(options_with_images(2), ops);

    assert_eq!(backgrounds(&layout), names(["ws1.png", "1.png"]));
}

#[test]
fn removing_the_output_ends_a_crossfade_to_no_image() {
    let ops = [
        Op::AddOutput(1),
        add_named_workspace(1),
        Op::AdvanceAnimations { msec_delta: 10 },
        // The image of the named workspace starts to fade out.
        Op::SetBackgroundImages { count: 0 },
        // The named workspace stays in the layout, on no output.
        Op::RemoveOutput(1),
    ];

    let layout = check_ops_with_options(options_with_images(1), ops);
    assert_eq!(background_of(&layout, 1), None);
}
