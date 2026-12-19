use client::ClientId;
use insta::assert_snapshot;
use niri_config::{Action, Config, WorkspaceReference};
use smithay::backend::input::InputTime;
use smithay::utils::Point;
use wayland_client::protocol::wl_pointer;
use wayland_client::protocol::wl_surface::WlSurface;

use super::*;
use crate::niri::KeyboardFocus;

// Sets up three outputs:
//
// - output 1, 1920 × 1080 at (0, 0), with the workspace "one" and the window "first" on it;
// - output 2, 1280 × 720, to the right of output 1, with the workspace "two";
// - output 3, 1920 × 1080, below output 1, with the windows "narrow" and "wide" in two columns, of
//   which "narrow" is the active one.
//
// The window "second" is in the open Drawer and has focus, and output 1 is active. Returns the
// surface of "second".
fn set_up(extra_config: &str) -> (Fixture, ClientId, WlSurface) {
    let config = format!(
        r#"
        output "headless-1" {{
            position x=0 y=0
        }}
        output "headless-2" {{
            position x=1920 y=0
        }}
        output "headless-3" {{
            position x=0 y=1080
        }}
        workspace "one" {{
            open-on-output "headless-1"
        }}
        workspace "two" {{
            open-on-output "headless-2"
        }}
        {extra_config}
        "#
    );
    let config = Config::parse_mem(&config).unwrap();

    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    f.add_output(2, (1280, 720));
    f.add_output(3, (1920, 1080));
    let id = f.add_client();

    f.niri_focus_output(3);
    open_window(&mut f, id, "narrow", 100);
    // Each column is as wide as its window, so the second column starts at x = 148. This window
    // reaches into the right third of the output, where the Drawer is when it is on this output.
    open_window(&mut f, id, "wide", 1400);
    do_action(&mut f, Action::FocusColumnLeft);

    f.niri_focus_output(1);
    open_window(&mut f, id, "first", 100);
    let second = open_window(&mut f, id, "second", 100);

    do_action(&mut f, Action::MoveWindowToDrawer);
    do_action(&mut f, Action::FocusDrawerToggle);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    let _ = f.client(id).window(&second).recent_configures();

    assert_drawer_has_focus_on_output(&mut f, 1);

    (f, id, second)
}

fn open_window(f: &mut Fixture, id: ClientId, title: &str, width: u16) -> WlSurface {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title(title);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(width, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    surface
}

fn do_action(f: &mut Fixture, action: Action) {
    f.niri_state().do_action(action, false, InputTime::now());
}

fn focused_title(f: &mut Fixture) -> Option<String> {
    let KeyboardFocus::Layout { surface } = f.niri().keyboard_focus.clone() else {
        panic!("keyboard focus must be on the layout");
    };
    let surface = surface?;
    let (mapped, _) = f.niri().layout.find_window_and_output(&surface)?;
    crate::utils::with_toplevel_role(mapped.toplevel(), |role| role.title.clone())
}

fn active_workspace_idx(f: &mut Fixture, output: u8) -> usize {
    let output = f.niri_output(output);
    let mon = f.niri().layout.monitor_for_output(&output).unwrap();
    mon.active_workspace_idx()
}

// Checks that the given output is active, that the Drawer is open on it, and that the Drawer's
// window "second" has keyboard focus.
#[track_caller]
fn assert_drawer_has_focus_on_output(f: &mut Fixture, output: u8) {
    let name = f.niri_output(output).name();
    let layout = &f.niri().layout;
    assert_eq!(layout.active_output().map(|o| o.name()), Some(name.clone()));
    assert_eq!(layout.drawer().output().map(|o| o.name()), Some(name));
    assert!(layout.drawer().is_open());
    assert!(layout.drawer_has_focus());
    assert_eq!(focused_title(f).as_deref(), Some("second"));
}

// Runs the action and lets the compositor and the client settle.
fn act(f: &mut Fixture, id: ClientId, action: Action) {
    do_action(f, action);
    f.niri_complete_animations();
    f.double_roundtrip(id);
}

#[test]
fn focus_workspace_binds_change_the_workspace_behind_the_focused_drawer() {
    let (mut f, id, second) = set_up("");
    assert_eq!(active_workspace_idx(&mut f, 1), 0);

    // Output 1 has the workspace "one" with a window, and an empty workspace below it.
    let index = |idx| Action::FocusWorkspace(WorkspaceReference::Index(idx), false);
    let cases = [
        (Action::FocusWorkspaceDown(false), 1),
        (Action::FocusWorkspaceUp(false), 0),
        (index(2), 1),
        (Action::FocusWorkspacePrevious(false), 0),
        (index(2), 1),
        (
            Action::FocusWorkspace(WorkspaceReference::Name("one".into()), false),
            0,
        ),
        // "second" is alone in its column, so these two have no window to go to.
        (Action::FocusWindowOrWorkspaceDown, 1),
        (Action::FocusWindowOrWorkspaceUp, 0),
    ];

    for (action, expected_idx) in cases {
        let case = format!("{action:?}");
        act(&mut f, id, action);

        assert_eq!(active_workspace_idx(&mut f, 1), expected_idx, "{case}");
        assert_drawer_has_focus_on_output(&mut f, 1);
    }

    // The Drawer's window got no new configure: it stayed activated, at the same size.
    assert_snapshot!(f.client(id).window(&second).format_recent_configures(), @"");
}

#[test]
fn focus_workspace_under_mouse_binds_leave_the_drawer_where_it_is() {
    let (mut f, id, _second) = set_up("");

    // The pointer is on output 2, which is not the active output.
    f.niri_state().move_cursor(Point::from((2000., 400.)));
    assert_eq!(active_workspace_idx(&mut f, 2), 0);

    act(&mut f, id, Action::FocusWorkspaceDownUnderMouse);
    assert_eq!(active_workspace_idx(&mut f, 2), 1);
    assert_eq!(active_workspace_idx(&mut f, 1), 0);
    assert_drawer_has_focus_on_output(&mut f, 1);

    act(&mut f, id, Action::FocusWorkspaceUpUnderMouse);
    assert_eq!(active_workspace_idx(&mut f, 2), 0);
    assert_drawer_has_focus_on_output(&mut f, 1);
}

#[test]
fn focus_workspace_by_name_on_another_output_moves_the_focused_drawer_there() {
    let (mut f, id, second) = set_up("");

    act(
        &mut f,
        id,
        Action::FocusWorkspace(WorkspaceReference::Name("two".into()), false),
    );

    assert_drawer_has_focus_on_output(&mut f, 2);
    // The Drawer is a third of the 1280 px wide output: 427 px, less a 16 px gap on each side.
    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 395 × 688, bounds: 395 × 688, states: [Activated]"
    );

    act(
        &mut f,
        id,
        Action::FocusWorkspace(WorkspaceReference::Name("one".into()), false),
    );

    assert_drawer_has_focus_on_output(&mut f, 1);
    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Activated]"
    );
}

#[test]
fn focus_monitor_binds_move_the_focused_drawer_to_that_output() {
    let (mut f, id, second) = set_up("");

    // Each action starts where the one before it ended, at output 1 first.
    let cases = [
        (Action::FocusMonitorRight, 2),
        (Action::FocusMonitorLeft, 1),
        (Action::FocusMonitorDown, 3),
        (Action::FocusMonitorUp, 1),
        (Action::FocusMonitorNext, 2),
        (Action::FocusMonitorPrevious, 1),
        (Action::FocusMonitor("headless-3".into()), 3),
        (Action::FocusMonitor("headless-1".into()), 1),
        // "second" is alone in the Drawer, so these four have no window or column to go to.
        (Action::FocusColumnOrMonitorRight, 2),
        (Action::FocusColumnOrMonitorLeft, 1),
        (Action::FocusWindowOrMonitorDown, 3),
        (Action::FocusWindowOrMonitorUp, 1),
    ];

    for (action, expected_output) in cases {
        let case = format!("{action:?}");
        act(&mut f, id, action);

        let name = f.niri_output(expected_output).name();
        assert_eq!(
            f.niri().layout.active_output().map(|o| o.name()),
            Some(name),
            "{case}"
        );
        assert_drawer_has_focus_on_output(&mut f, expected_output);

        // No output changed the workspace that it shows.
        for output in 1..=3 {
            assert_eq!(active_workspace_idx(&mut f, output), 0, "{case}");
        }
    }

    // The last move was from output 3 to output 1, which have the same size.
    let _ = f.client(id).window(&second).recent_configures();
    act(&mut f, id, Action::FocusMonitorRight);
    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 395 × 688, bounds: 395 × 688, states: [Activated]"
    );
}

// The three outputs together cover 3200 × 2160.
fn move_pointer(f: &mut Fixture, id: ClientId, x: u32, y: u32) {
    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, x, y, 3200, 2160);
    pointer.frame();
    f.double_roundtrip(id);
}

fn click(f: &mut Fixture, id: ClientId, x: u32, y: u32) {
    move_pointer(f, id, x, y);
    let pointer = f.client(id).state.virtual_pointer();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Pressed);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Released);
    pointer.frame();
    f.double_roundtrip(id);
}

const FOCUS_FOLLOWS_MOUSE: &str = "input { focus-follows-mouse; }";

#[test]
fn pointer_moving_to_another_output_leaves_the_drawer_where_it_is_without_focus_follows_mouse() {
    let (mut f, id, _second) = set_up("");

    move_pointer(&mut f, id, 2500, 400);
    assert_drawer_has_focus_on_output(&mut f, 1);
}

#[test]
fn click_on_an_empty_part_of_another_output_moves_the_focused_drawer_there() {
    let (mut f, id, _second) = set_up("");

    // Output 2 has no windows.
    click(&mut f, id, 2000, 400);
    assert_drawer_has_focus_on_output(&mut f, 2);
}

#[test]
fn click_on_a_workspace_window_of_another_output_moves_the_drawer_and_focuses_the_window() {
    let (mut f, id, _second) = set_up("");

    // "narrow" is 100 × 100 at the top-left corner of the first column of output 3.
    click(&mut f, id, 60, 1080 + 60);

    let layout = &f.niri().layout;
    assert_eq!(
        layout.drawer().output().map(|o| o.name()).as_deref(),
        Some("headless-3")
    );
    assert!(layout.drawer().is_open());
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("narrow"));
}

#[test]
fn focus_follows_mouse_to_an_empty_part_of_another_output_moves_the_focused_drawer_there() {
    let (mut f, id, _second) = set_up(FOCUS_FOLLOWS_MOUSE);

    move_pointer(&mut f, id, 2000, 400);
    assert_drawer_has_focus_on_output(&mut f, 2);
}

#[test]
fn focus_follows_mouse_to_a_workspace_window_of_another_output_focuses_the_window() {
    let (mut f, id, _second) = set_up(FOCUS_FOLLOWS_MOUSE);

    move_pointer(&mut f, id, 60, 1080 + 60);

    let layout = &f.niri().layout;
    assert_eq!(
        layout.drawer().output().map(|o| o.name()).as_deref(),
        Some("headless-3")
    );
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("narrow"));
}

// On output 3, this point is on "wide" until the Drawer arrives, and on the Drawer's window
// "second" after that: the Drawer covers the output from x = 1280.
const COVERED_BY_ARRIVING_DRAWER: (u32, u32) = (1340, 1080 + 60);

#[test]
fn focus_follows_mouse_does_not_take_focus_from_the_arriving_drawer_to_a_window_that_it_covers() {
    let (mut f, id, _second) = set_up(FOCUS_FOLLOWS_MOUSE);

    let (x, y) = COVERED_BY_ARRIVING_DRAWER;
    move_pointer(&mut f, id, x, y);

    assert_drawer_has_focus_on_output(&mut f, 3);
}

#[test]
fn focus_follows_mouse_focuses_the_window_of_the_arriving_drawer_not_the_one_that_it_covers() {
    let (mut f, id, _second) = set_up(FOCUS_FOLLOWS_MOUSE);
    act(&mut f, id, Action::FocusDrawerToggle);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));

    let (x, y) = COVERED_BY_ARRIVING_DRAWER;
    move_pointer(&mut f, id, x, y);

    // The Drawer arrives under the pointer, so its window is the one that the pointer is on.
    assert_drawer_has_focus_on_output(&mut f, 3);
}

#[test]
fn focus_follows_mouse_focuses_that_window_when_the_drawer_is_closed() {
    let (mut f, id, _second) = set_up(FOCUS_FOLLOWS_MOUSE);
    act(&mut f, id, Action::CloseDrawer);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));

    // With no Drawer to cover it, "wide" is under the pointer and gets focus.
    let (x, y) = COVERED_BY_ARRIVING_DRAWER;
    move_pointer(&mut f, id, x, y);
    assert_eq!(focused_title(&mut f).as_deref(), Some("wide"));
}

// On output 1, this point is on the Drawer's window "second" while the Drawer is open there.
const ON_SECOND_ON_OUTPUT_1: (u32, u32) = (1340, 60);
// On output 1, this point is on no window and beside the Drawer.
const ON_NOTHING_ON_OUTPUT_1: (u32, u32) = (700, 500);

#[test]
fn focus_follows_mouse_focuses_a_drawer_window_under_the_pointer() {
    let (mut f, id, _second) = set_up(FOCUS_FOLLOWS_MOUSE);
    let (x, y) = ON_NOTHING_ON_OUTPUT_1;
    move_pointer(&mut f, id, x, y);
    act(&mut f, id, Action::FocusDrawerToggle);
    assert!(!f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));

    let (x, y) = ON_SECOND_ON_OUTPUT_1;
    move_pointer(&mut f, id, x, y);

    assert_drawer_has_focus_on_output(&mut f, 1);
}

#[test]
fn focus_follows_mouse_does_not_open_the_closing_drawer() {
    let (mut f, id, _second) = set_up(FOCUS_FOLLOWS_MOUSE);
    let (x, y) = ON_NOTHING_ON_OUTPUT_1;
    move_pointer(&mut f, id, x, y);

    // The Drawer has only begun to slide out, so "second" is still under the point.
    do_action(&mut f, Action::CloseDrawer);
    f.double_roundtrip(id);
    assert!(f.niri().layout.drawer().is_visible());
    let (x, y) = ON_SECOND_ON_OUTPUT_1;
    move_pointer(&mut f, id, x, y);

    let layout = &f.niri().layout;
    assert!(!layout.drawer().is_open());
    assert!(!layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
}
