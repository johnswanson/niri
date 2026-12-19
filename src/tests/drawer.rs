use client::ClientId;
use insta::assert_snapshot;
use niri_config::Action;
use smithay::backend::input::InputTime;
use wayland_client::protocol::wl_pointer;
use wayland_client::protocol::wl_surface::WlSurface;

use super::*;
use crate::niri::KeyboardFocus;

// Sets up a fixture with a 1920×1080 output and two windows: `first`, then the focused `second`.
fn set_up() -> (Fixture, ClientId, WlSurface, WlSurface) {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));

    let id = f.add_client();
    let mut surfaces = vec![];
    for title in ["first", "second"] {
        let window = f.client(id).create_window();
        let surface = window.surface.clone();
        window.set_title(title);
        window.commit();
        f.roundtrip(id);

        let window = f.client(id).window(&surface);
        window.attach_new_buffer();
        window.set_size(100, 100);
        window.ack_last_and_commit();
        f.double_roundtrip(id);

        surfaces.push(surface);
    }

    let _ = f.client(id).window(&surfaces[0]).recent_configures();
    let _ = f.client(id).window(&surfaces[1]).recent_configures();

    let second = surfaces.pop().unwrap();
    let first = surfaces.pop().unwrap();
    (f, id, first, second)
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

#[test]
fn move_window_to_drawer_resizes_it_and_gives_focus_to_the_workspace() {
    let (mut f, id, first, second) = set_up();
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));

    do_action(&mut f, Action::MoveWindowToDrawer);
    f.double_roundtrip(id);

    // The Drawer is a third of the 1920 px wide output: 640 px, less a 16 px gap on each side.
    // The window is no longer activated, and its bounds are those of the Drawer.
    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: []"
    );
    assert_snapshot!(
        f.client(id).window(&first).format_recent_configures(),
        @"size: 936 × 1048, bounds: 1888 × 1048, states: [Activated]"
    );
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
}

#[test]
fn drawer_window_is_on_the_output_only_while_the_drawer_is_open() {
    let (mut f, id, _first, _second) = set_up();
    let output = f.niri_output(1);

    do_action(&mut f, Action::MoveWindowToDrawer);
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.windows_for_output(&output).count(), 1);

    do_action(&mut f, Action::ToggleDrawer);
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.windows_for_output(&output).count(), 2);
    // Opening the Drawer does not move keyboard focus into it.
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));

    do_action(&mut f, Action::CloseDrawer);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.windows_for_output(&output).count(), 1);
}

#[test]
fn move_window_out_of_drawer_focuses_it_on_the_workspace() {
    let (mut f, id, _first, second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    f.double_roundtrip(id);
    let _ = f.client(id).window(&second).recent_configures();

    do_action(&mut f, Action::MoveWindowOutOfDrawer);
    f.double_roundtrip(id);

    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 936 × 1048, bounds: 1888 × 1048, states: [Activated]"
    );
}

#[test]
fn closing_a_drawer_window_removes_it_from_the_drawer() {
    let (mut f, id, _first, second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.drawer().windows().count(), 1);

    let window = f.client(id).window(&second);
    window.attach_null();
    window.commit();
    f.double_roundtrip(id);

    assert_eq!(f.niri().layout.drawer().windows().count(), 0);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
}

#[test]
fn focus_drawer_toggle_moves_keyboard_focus_and_the_activated_state() {
    let (mut f, id, first, second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    f.double_roundtrip(id);
    let _ = f.client(id).window(&first).recent_configures();
    let _ = f.client(id).window(&second).recent_configures();

    do_action(&mut f, Action::FocusDrawerToggle);
    f.double_roundtrip(id);

    assert!(f.niri().layout.drawer().is_open());
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Activated]"
    );
    assert_snapshot!(
        f.client(id).window(&first).format_recent_configures(),
        @"size: 936 × 1048, bounds: 1888 × 1048, states: []"
    );

    do_action(&mut f, Action::FocusDrawerToggle);
    f.double_roundtrip(id);

    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: []"
    );
    assert_snapshot!(
        f.client(id).window(&first).format_recent_configures(),
        @"size: 936 × 1048, bounds: 1888 × 1048, states: [Activated]"
    );
}

#[test]
fn closing_the_focused_drawer_returns_keyboard_focus_to_the_workspace() {
    let (mut f, id, _first, _second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    do_action(&mut f, Action::FocusDrawerToggle);
    f.double_roundtrip(id);
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));

    do_action(&mut f, Action::CloseDrawer);
    f.double_roundtrip(id);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
}

fn click(f: &mut Fixture, id: ClientId, x: u32, y: u32) {
    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, x, y, 1920, 1080);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Pressed);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Released);
    pointer.frame();
    f.double_roundtrip(id);
}

#[test]
fn click_focuses_the_focus_target_of_the_clicked_window() {
    let (mut f, id, _first, _second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    do_action(&mut f, Action::OpenDrawer);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));

    // The open Drawer covers the right third of the output, from x = 1280. Each window is
    // 100 × 100 at the top-left corner of its column, 16 px inside it.
    click(&mut f, id, 1340, 60);
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
    assert!(f.niri().layout.drawer_has_focus());

    click(&mut f, id, 60, 60);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    assert!(!f.niri().layout.drawer_has_focus());
}
