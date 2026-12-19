//! Helpers shared by the tests that use the fixture.

use niri_config::Action;
use smithay::backend::input::InputTime;
use wayland_client::protocol::wl_pointer;
use wayland_client::protocol::wl_surface::WlSurface;

use super::client::{ClientId, Window};
use super::Fixture;
use crate::niri::KeyboardFocus;
use crate::window::Mapped;

/// Does the action as a bind does it.
pub fn do_action(f: &mut Fixture, action: Action) {
    f.niri_state().do_action(action, false, InputTime::now());
}

pub fn window_title(mapped: &Mapped) -> String {
    crate::utils::with_toplevel_role(mapped.toplevel(), |role| role.title.clone()).unwrap()
}

pub fn titles<'a>(windows: impl Iterator<Item = &'a Mapped>) -> Vec<String> {
    windows.map(window_title).collect()
}

/// Title of the window that has keyboard focus.
///
/// Panics when the keyboard focus is not on the layout.
pub fn focused_title(f: &mut Fixture) -> Option<String> {
    let KeyboardFocus::Layout { surface } = f.niri().keyboard_focus.clone() else {
        panic!("keyboard focus must be on the layout");
    };
    let (mapped, _) = f.niri().layout.find_window_and_output(&surface?)?;
    Some(window_title(mapped))
}

/// Opens a window with this title and size.
///
/// `before_initial_commit` can send more requests before the initial commit.
pub fn open_window(
    f: &mut Fixture,
    id: ClientId,
    title: &str,
    (width, height): (u16, u16),
    before_initial_commit: impl FnOnce(&mut Window),
) -> WlSurface {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title(title);
    before_initial_commit(window);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(width, height);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    surface
}

/// Moves the pointer to the position and clicks the left button.
///
/// The position is in the global space, whose size is `extent`.
pub fn click(f: &mut Fixture, id: ClientId, (x, y): (u32, u32), extent: (u32, u32)) {
    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, x, y, extent.0, extent.1);
    pointer.frame();
    // BTN_LEFT.
    pointer.button(0, 0x110, wl_pointer::ButtonState::Pressed);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Released);
    pointer.frame();
    f.double_roundtrip(id);
}
