use super::*;

fn add_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn set_urgent(id: usize, urgent: bool) -> Op {
    Op::SetWindowUrgent { id, urgent }
}

fn focused_id(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| *win.id())
}

fn is_urgent(layout: &Layout<TestWindow>, id: usize) -> bool {
    let (_, win) = layout.windows().find(|(_, win)| *win.id() == id).unwrap();
    win.is_urgent()
}

#[test]
fn focus_urgent_window_focuses_the_most_recently_marked_window() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        add_window(4),
        set_urgent(2, true),
        set_urgent(1, true),
        set_urgent(3, true),
    ]);
    assert_eq!(focused_id(&layout), Some(4));

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert_eq!(focused_id(&layout), Some(3));
}

#[test]
fn repeated_focus_urgent_window_steps_back_through_older_marks() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        add_window(4),
        set_urgent(2, true),
        set_urgent(1, true),
        set_urgent(3, true),
    ]);

    let mut visited = Vec::new();
    for _ in 0..4 {
        check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
        visited.push(focused_id(&layout));
    }

    // The fourth press finds no urgent window and leaves the focus where it is.
    assert_eq!(visited, [Some(3), Some(1), Some(2), Some(2)]);
    for id in 1..=4 {
        assert!(!is_urgent(&layout, id));
    }
}

#[test]
fn marking_an_urgent_window_again_makes_it_the_most_recent() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        set_urgent(1, true),
        set_urgent(2, true),
        set_urgent(1, true),
    ]);

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn window_whose_mark_was_removed_is_skipped() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        set_urgent(1, true),
        set_urgent(2, true),
        set_urgent(2, false),
    ]);

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn urgent_window_that_closed_is_skipped() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        set_urgent(1, true),
        set_urgent(2, true),
        Op::CloseWindow(2),
    ]);
    assert_eq!(focused_id(&layout), Some(3));

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert_eq!(focused_id(&layout), Some(1));
}

#[test]
fn focus_urgent_window_does_nothing_without_an_urgent_window() {
    let layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::FocusUrgentWindow,
    ]);
    assert_eq!(focused_id(&layout), Some(2));
    assert!(!layout.drawer().is_open());

    // Nor with no window at all, nor with no output.
    check_ops([Op::FocusUrgentWindow]);
    check_ops([Op::AddOutput(1), Op::FocusUrgentWindow]);
}

#[test]
fn focus_urgent_window_switches_to_the_workspace_of_the_window() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::FocusWorkspaceDown,
        add_window(2),
        set_urgent(1, true),
    ]);
    assert_eq!(layout.active_workspace().unwrap().windows().count(), 1);
    assert_eq!(focused_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert_eq!(focused_id(&layout), Some(1));
    assert!(layout.active_workspace().unwrap().has_window(&1));
}

#[test]
fn focus_urgent_window_switches_to_the_output_of_the_window() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        Op::AddOutput(2),
        Op::FocusOutput(2),
        add_window(2),
        set_urgent(1, true),
    ]);
    assert_eq!(layout.active_output().unwrap().name(), "output2");
    assert_eq!(focused_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert_eq!(focused_id(&layout), Some(1));
    assert_eq!(layout.active_output().unwrap().name(), "output1");
}

#[test]
fn focus_urgent_window_opens_the_closed_drawer_and_focuses_the_window() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        add_window(3),
        add_window(4),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::MoveWindowToDrawer { id: Some(2) },
        set_urgent(1, true),
    ]);
    // Window 2 is the Drawer's active window, so opening the Drawer alone would not focus 1.
    assert!(!layout.drawer().is_open());
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(4));

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert!(layout.drawer().is_open());
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(1));
    assert!(!is_urgent(&layout, 1));
}

#[test]
fn focus_urgent_window_focuses_a_drawer_window_whatever_focus_on_open_says() {
    for focus_on_open in [false, true] {
        let mut layout = check_ops([
            Op::AddOutput(1),
            Op::UpdateDrawerConfig {
                left: false,
                width: 0.5,
                default_column_width: None,
                focus_on_open,
            },
            add_window(1),
            add_window(2),
            Op::MoveWindowToDrawer { id: Some(1) },
            // The control: opening the Drawer follows the flag.
            Op::OpenDrawer,
        ]);
        assert_eq!(layout.drawer_has_focus(), focus_on_open);
        check_ops_on_layout(
            &mut layout,
            [Op::CloseDrawer, Op::FocusWindow(2), set_urgent(1, true)],
        );
        assert!(!layout.drawer_has_focus());

        check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
        assert!(layout.drawer().is_open());
        assert!(layout.drawer_has_focus());
        assert_eq!(focused_id(&layout), Some(1));
    }
}

#[test]
fn focus_urgent_window_goes_from_the_drawer_to_a_workspace_window() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_window(1),
        add_window(2),
        Op::MoveWindowToDrawer { id: Some(1) },
        Op::FocusDrawerToggle,
        set_urgent(2, true),
    ]);
    assert_eq!(focused_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [Op::FocusUrgentWindow]);
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_id(&layout), Some(2));
}
