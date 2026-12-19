use client::ClientId;
use niri_config::Action;
use smithay::backend::input::InputTime;
use smithay::input::pointer::{Focus, GrabStartData as PointerGrabStartData};
use smithay::utils::SERIAL_COUNTER;
use wayland_client::protocol::wl_pointer;

use super::*;
use crate::input::move_grab::MoveGrab;
use crate::input::AnyStartData;

// Sets up a fixture with a 1920×1080 output, the window `on-workspace` on the workspace, the
// window `in-drawer` in the open Drawer, and the overview open.
//
// Each window is 100 × 100. The Drawer covers the right third of the output, from x = 1280, and
// its window is 16 px inside it, from (1296, 16). The overview draws the workspace at half size
// from (480, 270), so its window is 50 × 50 from (488, 278).
fn set_up() -> (Fixture, ClientId) {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));

    let id = f.add_client();
    for title in ["on-workspace", "in-drawer"] {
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
    }

    do_action(&mut f, Action::MoveWindowToDrawer);
    do_action(&mut f, Action::OpenDrawer);
    do_action(&mut f, Action::OpenOverview);
    f.niri_complete_animations();
    f.double_roundtrip(id);

    assert_eq!(drawer_titles(&mut f), ["in-drawer"]);
    assert_eq!(workspace_titles(&mut f), ["on-workspace"]);

    (f, id)
}

fn do_action(f: &mut Fixture, action: Action) {
    f.niri_state().do_action(action, false, InputTime::now());
}

fn titles<'a>(windows: impl Iterator<Item = &'a crate::window::Mapped>) -> Vec<String> {
    windows
        .map(|mapped| {
            crate::utils::with_toplevel_role(mapped.toplevel(), |role| role.title.clone()).unwrap()
        })
        .collect()
}

fn drawer_titles(f: &mut Fixture) -> Vec<String> {
    titles(f.niri().layout.drawer().windows())
}

fn workspace_titles(f: &mut Fixture) -> Vec<String> {
    let ws = f.niri().layout.active_workspace().unwrap();
    titles(ws.windows())
}

// Title of the window that has focus in the layout. In the overview the keyboard focus is on the
// overview itself.
fn focused_title(f: &mut Fixture) -> Option<String> {
    let mapped = f.niri().layout.focus()?;
    crate::utils::with_toplevel_role(mapped.toplevel(), |role| role.title.clone())
}

// Presses the left pointer button at `from`, moves the pointer to `to`, and releases the button.
//
// With `start_move`, the press starts a move of the window under the pointer, as a press with
// Mod held does: the fixture has no keyboard to hold Mod with.
fn pointer_drag(f: &mut Fixture, id: ClientId, from: (u32, u32), to: (u32, u32), start_move: bool) {
    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, from.0, from.1, 1920, 1080);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Pressed);
    pointer.frame();
    f.double_roundtrip(id);

    if start_move {
        let state = f.niri_state();
        let window = state.niri.window_under_cursor().unwrap().window.clone();
        let pointer = state.niri.seat.get_pointer().unwrap();
        let start_data = PointerGrabStartData {
            focus: None,
            button: 0x110,
            location: pointer.current_location(),
        };
        let start_data = AnyStartData::Pointer(start_data);
        let grab = MoveGrab::new(state, start_data, window, false, None).unwrap();
        pointer.set_grab(state, grab, SERIAL_COUNTER.next_serial(), Focus::Clear);
    }

    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, to.0, to.1, 1920, 1080);
    pointer.frame();
    f.double_roundtrip(id);
    assert!(f.niri().layout.interactive_move_is_moving());

    let pointer = f.client(id).state.virtual_pointer();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Released);
    pointer.frame();
    f.double_roundtrip(id);
    assert!(!f.niri().layout.interactive_move_is_moving());
}

#[test]
fn pointer_drags_a_workspace_window_into_the_drawer_in_the_overview() {
    let (mut f, id) = set_up();

    // In the overview, a press on a workspace window starts a move.
    pointer_drag(&mut f, id, (500, 300), (1800, 500), false);

    assert_eq!(drawer_titles(&mut f), ["in-drawer", "on-workspace"]);
    assert_eq!(workspace_titles(&mut f), [] as [&str; 0]);
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("on-workspace"));
}

#[test]
fn pointer_drags_a_drawer_window_onto_the_workspace_in_the_overview() {
    let (mut f, id) = set_up();

    // A press on a Drawer window goes to the window, in the overview as in the normal view.
    pointer_drag(&mut f, id, (1340, 60), (900, 500), true);

    assert_eq!(drawer_titles(&mut f), [] as [&str; 0]);
    assert_eq!(workspace_titles(&mut f), ["on-workspace", "in-drawer"]);
    assert!(!f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("in-drawer"));
}

// Presses the left pointer button on the workspace window, which starts a move in the overview,
// and holds the window at the right edge of the output, where the closed Drawer is, for the
// delay of the edge hold.
fn drag_to_the_closed_drawer_edge_and_hold(f: &mut Fixture, id: ClientId) {
    do_action(f, Action::CloseDrawer);
    f.niri_complete_animations();
    f.double_roundtrip(id);

    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, 500, 300, 1920, 1080);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Pressed);
    pointer.frame();
    f.double_roundtrip(id);

    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, 1915, 500, 1920, 1080);
    pointer.frame();
    f.double_roundtrip(id);
    assert!(f.niri().layout.interactive_move_is_moving());
    assert!(!f.niri().layout.drawer().is_open());

    let niri = f.niri();
    niri.advance_animations();
    assert!(!niri.layout.drawer().is_open());
    let now = niri.clock.now_unadjusted();
    niri.clock
        .set_unadjusted(now + std::time::Duration::from_millis(100));
    niri.advance_animations();
    assert!(niri.layout.drawer().is_open());

    f.niri_complete_animations();
}

fn release(f: &mut Fixture, id: ClientId) {
    let pointer = f.client(id).state.virtual_pointer();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Released);
    pointer.frame();
    f.double_roundtrip(id);
    assert!(!f.niri().layout.interactive_move_is_moving());
}

#[test]
fn pointer_drag_held_at_the_closed_drawer_edge_opens_it_for_a_drop_in_the_overview() {
    let (mut f, id) = set_up();
    drag_to_the_closed_drawer_edge_and_hold(&mut f, id);

    release(&mut f, id);

    assert!(f.niri().layout.drawer().is_open());
    assert_eq!(drawer_titles(&mut f), ["in-drawer", "on-workspace"]);
    assert_eq!(workspace_titles(&mut f), [] as [&str; 0]);
}

#[test]
fn drawer_opened_by_pointer_drag_closes_on_a_drop_on_the_workspace_in_the_overview() {
    let (mut f, id) = set_up();
    drag_to_the_closed_drawer_edge_and_hold(&mut f, id);

    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, 900, 500, 1920, 1080);
    pointer.frame();
    f.double_roundtrip(id);
    release(&mut f, id);

    assert!(!f.niri().layout.drawer().is_open());
    assert_eq!(drawer_titles(&mut f), ["in-drawer"]);
    assert_eq!(workspace_titles(&mut f), ["on-workspace"]);
}
