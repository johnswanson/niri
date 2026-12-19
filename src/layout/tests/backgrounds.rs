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
