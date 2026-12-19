use client::ClientId;
use niri_config::Action;
use smithay::backend::input::InputTime;

use super::*;
use crate::niri::KeyboardFocus;

// Sets up a fixture with a 1920×1080 output and three windows on one workspace: `first`,
// `second`, then the focused `third`.
fn set_up() -> (Fixture, ClientId) {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));

    let id = f.add_client();
    for title in ["first", "second", "third"] {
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

    (f, id)
}

fn do_action(f: &mut Fixture, id: ClientId, action: Action) {
    f.niri_state().do_action(action, false, InputTime::now());
    f.double_roundtrip(id);
}

fn title(mapped: &crate::window::Mapped) -> String {
    crate::utils::with_toplevel_role(mapped.toplevel(), |role| role.title.clone()).unwrap()
}

fn window_id(f: &mut Fixture, wanted: &str) -> u64 {
    let mut windows = f.niri().layout.windows();
    let (_, mapped) = windows.find(|(_, mapped)| title(mapped) == wanted).unwrap();
    mapped.id().get()
}

fn focused_title(f: &mut Fixture) -> Option<String> {
    let KeyboardFocus::Layout { surface } = f.niri().keyboard_focus.clone() else {
        panic!("keyboard focus must be on the layout");
    };
    let (mapped, _) = f.niri().layout.find_window_and_output(&surface?)?;
    Some(title(mapped))
}

fn urgent_titles(f: &mut Fixture) -> Vec<String> {
    let windows = f.niri().layout.windows();
    let mut titles: Vec<_> = windows
        .filter(|(_, mapped)| mapped.is_urgent())
        .map(|(_, mapped)| title(mapped))
        .collect();
    titles.sort();
    titles
}

fn mark_urgent(f: &mut Fixture, id: ClientId, title: &str) {
    let window = window_id(f, title);
    do_action(f, id, Action::SetWindowUrgent(window));
}

#[test]
fn focus_urgent_window_goes_through_urgent_windows_from_the_newest_mark_to_the_oldest() {
    let (mut f, id) = set_up();
    mark_urgent(&mut f, id, "second");
    mark_urgent(&mut f, id, "first");
    assert_eq!(focused_title(&mut f).as_deref(), Some("third"));
    assert_eq!(urgent_titles(&mut f), ["first", "second"]);

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    assert_eq!(urgent_titles(&mut f), ["second"]);

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
    assert!(urgent_titles(&mut f).is_empty());

    // No urgent window is left.
    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
}

#[test]
fn focus_urgent_window_reaches_a_window_on_another_workspace() {
    let (mut f, id) = set_up();
    do_action(&mut f, id, Action::MoveWindowToWorkspaceDown(false));
    assert_ne!(focused_title(&mut f).as_deref(), Some("third"));
    mark_urgent(&mut f, id, "third");

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(focused_title(&mut f).as_deref(), Some("third"));
}

#[test]
fn focus_urgent_window_opens_the_closed_drawer_and_focuses_the_window() {
    let (mut f, id) = set_up();
    do_action(&mut f, id, Action::MoveWindowToDrawer);
    assert!(!f.niri().layout.drawer().is_open());
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
    mark_urgent(&mut f, id, "third");

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert!(f.niri().layout.drawer().is_open());
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("third"));
    assert!(urgent_titles(&mut f).is_empty());
}

#[test]
fn any_change_of_keyboard_focus_takes_the_window_out_of_the_order() {
    let (mut f, id) = set_up();
    mark_urgent(&mut f, id, "first");
    mark_urgent(&mut f, id, "second");

    // Focusing the newest urgent window by other means removes its mark.
    let second = window_id(&mut f, "second");
    do_action(&mut f, id, Action::FocusWindow(second));
    assert_eq!(urgent_titles(&mut f), ["first"]);

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
}

fn layout_focus_title(f: &mut Fixture) -> Option<String> {
    f.niri().layout.focus().map(title)
}

#[test]
fn focus_urgent_window_goes_through_urgent_windows_in_the_overview() {
    let (mut f, id) = set_up();
    mark_urgent(&mut f, id, "second");
    mark_urgent(&mut f, id, "first");
    do_action(&mut f, id, Action::OpenOverview);
    assert!(matches!(f.niri().keyboard_focus, KeyboardFocus::Overview));

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(layout_focus_title(&mut f).as_deref(), Some("first"));
    assert_eq!(urgent_titles(&mut f), ["second"]);

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(layout_focus_title(&mut f).as_deref(), Some("second"));
    assert!(urgent_titles(&mut f).is_empty());
}

#[test]
fn focus_urgent_window_goes_through_urgent_windows_under_an_exclusive_layer_surface() {
    use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
    use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity;

    use crate::tests::client::LayerConfigureProps;

    let (mut f, id) = set_up();
    mark_urgent(&mut f, id, "second");
    mark_urgent(&mut f, id, "first");

    let layer = f.client(id).create_layer(None, Layer::Overlay, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        size: Some((100, 100)),
        kb_interactivity: Some(KeyboardInteractivity::Exclusive),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);
    assert!(matches!(
        f.niri().keyboard_focus,
        KeyboardFocus::LayerShell { .. }
    ));

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(layout_focus_title(&mut f).as_deref(), Some("first"));
    assert_eq!(urgent_titles(&mut f), ["second"]);

    do_action(&mut f, id, Action::FocusUrgentWindow);
    assert_eq!(layout_focus_title(&mut f).as_deref(), Some("second"));
    assert!(urgent_titles(&mut f).is_empty());
}
